//! 微信读书网页端（weread.qq.com）阅读接口：章节正文抓取与解码。
//!
//! 链路（2026-12-28 实测）：
//! 1. `POST /web/login/session/init` 用移动端令牌（vid/skey/rt）换网页 Cookie；
//! 2. `GET /web/reader/{enc(bookId)}k{enc(chapterUid)}` 取 `psvts`；
//! 3. `POST /web/book/chapter/e_0` `/e_1` `/e_3` 取正文分片（参数带 s 签名）；
//! 4. 每片「32 位大写 MD5 + 密文」，校验后拼接 → 去干扰 → 字节对换 → Base64 → UTF-8 XHTML。
//!
//! 算法事实参考 MIT 许可项目 `adv2disc/weread-omni`（src/api/web-reader.ts）与
//! `Loongphy/wereadx`（src/apis/web/book.ts、src/utils/decrypt.ts），本文件为独立 Rust 重写。

use crate::login::http;
use crate::session::Session;
use base64::Engine as _;
use md5::{Digest as _, Md5};
use rand::Rng;
use serde_json::{json, Map, Value};
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

pub const WEB_ORIGIN: &str = "https://weread.qq.com";
pub const WEB_UA: &str = "Mozilla/5.0";
const X_WRPA: &str = "2097d7b063d6f8b5";

fn md5_hex(text: &str) -> String {
    let mut h = Md5::new();
    h.update(text.as_bytes());
    let out = h.finalize();
    out.iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}


fn sha256_hex(text: &str) -> String {
    let mut h = Sha256::new();
    h.update(text.as_bytes());
    let out = h.finalize();
    out.iter().map(|b| format!("{:02x}", b)).collect()
}

/// 网页端 UA（用于生成 appId；与进度上报载荷绑定，固定即可）。
const UA_FOR_WEB: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/117.0.0.0 Safari/537.36";

/// 由 UA 推导网页端 `appId`（`wb` + 各段长度尾数 + `h` + 多项式哈希前 16 位）。
pub fn web_app_id() -> &'static str {
    static APP_ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    APP_ID.get_or_init(|| {
        let parts: Vec<&str> = UA_FOR_WEB.split(' ').collect();
        let rnd1: String = parts
            .iter()
            .take(12)
            .map(|p| char::from(b'0' + (p.chars().count() % 10) as u8))
            .collect();
        let mut num: u32 = 0;
        for ch in UA_FOR_WEB.encode_utf16() {
            num = 131u32
                .wrapping_mul(num)
                .wrapping_add(ch as u32)
                & 0x7fff_ffff;
        }
        let mut rnd2 = num.to_string();
        if rnd2.len() > 16 {
            rnd2.truncate(16);
        }
        format!("wb{}h{}", rnd1, rnd2)
    })
}

/// 网页 ID 编码（bookId / chapterUid / 时间戳 → 协议 ID）。
pub fn encode_reader_id(input: &str) -> String {
    let value = input;
    let hash = md5_hex(value);
    let numeric = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit());
    let parts: Vec<String> = if numeric {
        let chars: Vec<char> = value.chars().collect();
        chars
            .chunks(9)
            .map(|chunk| {
                let s: String = chunk.iter().collect();
                let n: u128 = s.parse().unwrap_or(0);
                format!("{:x}", n)
            })
            .collect()
    } else {
        vec![value
            .chars()
            .map(|c| format!("{:x}", c as u32))
            .collect::<Vec<_>>()
            .concat()]
    };
    let mut result = format!(
        "{}{}2{}",
        &hash[..3.min(hash.len())],
        if numeric { "3" } else { "4" },
        &hash[hash.len().saturating_sub(2)..]
    );
    let joined = parts
        .iter()
        .map(|p| format!("{:02x}{}", p.len(), p))
        .collect::<Vec<_>>()
        .join("g");
    result.push_str(&joined);
    if result.len() < 20 {
        let need = 20 - result.len();
        result.push_str(&hash[..need.min(hash.len())]);
    }
    let tail = md5_hex(&result);
    result.push_str(&tail[..3.min(tail.len())]);
    result
}

/// JS `encodeURIComponent` 等价实现。
fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// 网页接口签名：键排序、值 encodeURIComponent 后以 & 连接，再做 `0x15051505` 异或混合。
pub fn reader_checksum(payload: &BTreeMap<String, Value>) -> String {
    let mut parts: Vec<String> = payload
        .iter()
        .map(|(k, v)| {
            let text = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => String::new(),
            };
            format!("{}={}", k, encode_uri_component(&text))
        })
        .collect();
    parts.sort(); // 键排序（BTreeMap 已保证，但拼接后再排一次无妨）
    let text = parts.join("&");
    let units: Vec<u16> = text.encode_utf16().collect();
    let n = units.len();
    let mut left: u32 = 0x1505_1505;
    let mut right: u32 = left;
    if n >= 2 {
        let mut i = n as i64 - 1;
        while i > 0 {
            let iu = i as usize;
            left = 0x7fff_ffff
                & (left ^ ((units[iu] as u32) << ((n - iu) % 30)));
            right = 0x7fff_ffff
                & (right ^ ((units[iu - 1] as u32) << (iu % 30)));
            i -= 2;
        }
    }
    format!("{:x}", left.wrapping_add(right) & 0xffff_ffff)
}

/// 解析 `Number.parseInt(binary_string, 4)` 的等价结果（二进制串按四进制读）。
fn parse_bin_digits_as_base4(bits: &str) -> u128 {
    bits.chars().fold(0u128, |acc, c| {
        let d = if c == '1' { 1u128 } else { 0u128 };
        acc.saturating_mul(4).saturating_add(d)
    })
}

/// 校验并解码正文分片（e_0/e_1/e_3 或 t_0/t_1），返回 XHTML 文本。
pub fn decode_chapter_parts(parts: &[String]) -> Result<String, String> {
    let mut joined = String::new();
    for (n, part) in parts.iter().enumerate() {
        if part.len() <= 32 {
            return Err(format!("分片 {} 长度不足", n));
        }
        let (head, body) = part.split_at(32);
        let expect = md5_hex(body).to_uppercase();
        if head != expect {
            return Err(format!("分片 {} MD5 校验失败", n));
        }
        joined.push_str(body);
    }
    let chars_joined: Vec<char> = joined.chars().collect();
    if chars_joined.len() < 2 {
        return Err("正文数据为空".into());
    }
    let value: String = chars_joined[1..].iter().collect();
    let length = value.chars().count();
    let mut swaps: Vec<usize> = Vec::new();
    if (4..11).contains(&length) {
        swaps.push(0);
        swaps.push(2);
    } else if length >= 11 {
        let count = 4usize.min((length as f64 / 10.0).ceil() as usize);
        let mut seed = String::new();
        for idx in (length - count..length).rev() {
            let ch = value.chars().nth(idx).unwrap_or('\0');
            let bits = format!("{:b}", ch as u32);
            seed.push_str(&parse_bin_digits_as_base4(&bits).to_string());
        }
        let modulus = length - count - 2;
        let width = modulus.to_string().len();
        let seed_chars: Vec<char> = seed.chars().collect();
        let mut idx = 0usize;
        while swaps.len() < 10 && idx + width < seed_chars.len() {
            let first: String = seed_chars[idx..idx + width].iter().collect();
            swaps.push(first.parse::<usize>().unwrap_or(0) % modulus);
            let second: String = seed_chars[idx + 1..idx + 1 + width].iter().collect();
            swaps.push(second.parse::<usize>().unwrap_or(0) % modulus);
            idx += width;
        }
    }
    let mut chars: Vec<char> = value.chars().collect();
    if swaps.len() >= 2 {
        let mut idx = swaps.len() - 1;
        loop {
            for shift in [1usize, 0usize] {
                let a = swaps[idx] + shift;
                let b = swaps[idx - 1] + shift;
                if a < chars.len() && b < chars.len() {
                    chars.swap(a, b);
                }
            }
            if idx < 2 {
                break;
            }
            idx -= 2;
        }
    }
    let encoded: String = chars.iter().collect();
    if !encoded.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=') {
        return Err("解码结果不是合法 Base64".into());
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(encoded.as_bytes())
        .map_err(|e| format!("Base64 解码失败: {}", e))?;
    let html = String::from_utf8(raw).map_err(|e| format!("正文非合法 UTF-8: {}", e))?;
    if !html.contains("<body") && !html.contains("<BODY") {
        return Err("正文缺少 <body> 标签".into());
    }
    Ok(html)
}

/// 网页会话（Cookie 串，只保存在内存中，不落盘、不打印）。
#[derive(Clone)]
pub struct WebSession {
    pub cookie: String,
}

impl WebSession {
    /// 用移动端令牌换网页会话 Cookie。
    pub async fn init(sess: &Session) -> Result<WebSession, String> {
        let body = json!({
            "vid": sess.vid,
            "skey": sess.access_token,
            "rt": sess.refresh_token,
            "pf": 2,
            "ql": false,
        });
        let resp = http()
            .post(format!("{}/web/login/session/init", WEB_ORIGIN))
            .header("user-agent", WEB_UA)
            .header("origin", WEB_ORIGIN)
            .header("referer", format!("{}/", WEB_ORIGIN))
            .header("accept", "application/json")
            .header("content-type", "application/json")
            .header("x-wrpa-0", X_WRPA)
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| format!("网页会话初始化请求失败: {}", e))?;
        let status = resp.status().as_u16();
        let cookies: Vec<String> = resp
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .filter_map(|s| s.split(';').next())
            .map(|s| s.trim().to_string())
            .filter(|kv| {
                let name = kv.split('=').next().unwrap_or("");
                matches!(name, "wr_vid" | "wr_skey" | "wr_rt" | "wr_pf" | "wr_ql")
            })
            .collect();
        let text = resp.text().await.unwrap_or_default();
        if status != 200 {
            return Err(format!("网页会话初始化 HTTP {}", status));
        }
        let map: Map<String, Value> = serde_json::from_str(&text).unwrap_or_default();
        if map.get("success").and_then(Value::as_i64) != Some(1) {
            return Err("网页会话初始化失败（success != 1）".into());
        }
        let cookie = cookies.join("; ");
        if !cookie.contains("wr_skey=") {
            return Err("网页会话 Cookie 缺少 wr_skey".into());
        }
        Ok(WebSession { cookie })
    }


    /// 阅读器 token（进度上报签名用）：`GET /web/getConfig`。
    pub async fn fetch_reader_token(&self) -> Result<String, String> {
        let resp = http()
            .get(format!("{}/web/getConfig", WEB_ORIGIN))
            .header("user-agent", WEB_UA)
            .header("cookie", &self.cookie)
            .header("referer", format!("{}/", WEB_ORIGIN))
            .send()
            .await
            .map_err(|e| format!("获取阅读器 token 失败: {}", e))?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if status != 200 {
            return Err(format!("获取阅读器 token HTTP {}", status));
        }
        let map: Map<String, Value> = serde_json::from_str(&text).unwrap_or_default();
        map.get("token")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .ok_or_else(|| "getConfig 未返回 token".to_string())
    }

    /// 缓存版阅读器 token（同一进程内只取一次）。
    pub async fn fetch_reader_token_cached(&self) -> Result<String, String> {
        if let Some(t) = cache().lock().await.reader_token.clone() {
            return Ok(t);
        }
        let t = self.fetch_reader_token().await?;
        cache().lock().await.reader_token = Some(t.clone());
        Ok(t)
    }

    /// 上报阅读进度：`POST /web/book/read`。
    ///
    /// - `chapter_idx`：目录序号（chapterInfos 的 chapterIdx，从 1 开始；服务端据 ci 更新 chapterIdx）
    /// - `chapter_offset`：章节内偏移（字符位置；打开新章节传 0）
    /// - `percent`：全书进度 0-100（沿用书架进度）
    /// - `read_time_secs`：本次阅读秒数（上限 60）
    pub async fn report_read(
        &self,
        book_id: &str,
        chapter_uid: i64,
        chapter_idx: i64,
        chapter_offset: i64,
        percent: i64,
        read_time_secs: i64,
    ) -> Result<(), String> {
        let token = self.fetch_reader_token_cached().await?;
        let pc = now_secs();
        let ps = pc - rand::thread_rng().gen_range(2..=10);
        let ts = now_millis();
        let rnd: i64 = rand::thread_rng().gen_range(0..1000);
        let mut payload: BTreeMap<String, Value> = BTreeMap::new();
        payload.insert("appId".into(), json!(web_app_id()));
        payload.insert("b".into(), json!(encode_reader_id(book_id)));
        payload.insert("c".into(), json!(encode_reader_id(&chapter_uid.to_string())));
        payload.insert("ci".into(), json!(chapter_idx));
        payload.insert("co".into(), json!(chapter_offset));
        payload.insert("ct".into(), json!(now_secs()));
        payload.insert("dy".into(), json!(0));
        payload.insert("fm".into(), json!("epub"));
        payload.insert("pc".into(), json!(encode_reader_id(&pc.to_string())));
        payload.insert("pr".into(), json!(percent.clamp(0, 100)));
        payload.insert("ps".into(), json!(encode_reader_id(&ps.to_string())));
        payload.insert("sm".into(), json!(""));
        payload.insert("rt".into(), json!(read_time_secs.clamp(0, 60)));
        payload.insert("ts".into(), json!(ts));
        payload.insert("rn".into(), json!(rnd));
        payload.insert("sg".into(), json!(sha256_hex(&format!("{}{}{}", ts, rnd, token))));
        let s = reader_checksum(&payload);
        payload.insert("s".into(), json!(s));
        let resp = http()
            .post(format!("{}/web/book/read", WEB_ORIGIN))
            .header("user-agent", WEB_UA)
            .header("origin", WEB_ORIGIN)
            .header("referer", format!("{}/", WEB_ORIGIN))
            .header("accept", "application/json")
            .header("content-type", "application/json")
            .header("x-wrpa-0", X_WRPA)
            .header("cookie", &self.cookie)
            .body(serde_json::to_string(&payload).unwrap_or_default())
            .send()
            .await
            .map_err(|e| format!("上报阅读进度请求失败: {}", e))?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if status != 200 {
            return Err(format!("上报阅读进度 HTTP {}", status));
        }
        let map: Map<String, Value> = serde_json::from_str(&text).unwrap_or_default();
        if map.get("succ").and_then(Value::as_i64) == Some(1) {
            Ok(())
        } else {
            let code = map
                .get("errCode")
                .or_else(|| map.get("errcode"))
                .map(|v| v.to_string())
                .unwrap_or_else(|| "无".into());
            Err(format!("上报阅读进度失败（code {}）", code))
        }
    }

    /// 读取指定书/章节的 `psvts`（从阅读页 HTML/JS 中提取）。
    pub async fn fetch_psvts(&self, book_id: &str, chapter_uid: i64) -> Result<String, String> {
        let enc_book = encode_reader_id(book_id);
        let enc_chapter = encode_reader_id(&chapter_uid.to_string());
        let url = format!("{}/web/reader/{}k{}", WEB_ORIGIN, enc_book, enc_chapter);
        let resp = http()
            .get(&url)
            .header("user-agent", WEB_UA)
            .header("cookie", &self.cookie)
            .header("referer", format!("{}/", WEB_ORIGIN))
            .send()
            .await
            .map_err(|e| format!("读取阅读页失败: {}", e))?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if status != 200 {
            return Err(format!("读取阅读页 HTTP {}", status));
        }
        let key = "\"psvts\":";
        let idx = text.find(key).ok_or("阅读页缺少 psvts")?;
        let rest = text[idx + key.len()..].trim_start();
        if let Some(stripped) = rest.strip_prefix('"') {
            let end = stripped.find('"').ok_or("psvts 字符串未闭合")?;
            let ps = stripped[..end].to_string();
            if ps.is_empty() {
                return Err("psvts 为空".into());
            }
            Ok(ps)
        } else {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                return Err("psvts 数值缺失".into());
            }
            Ok(digits)
        }
    }

    /// 取一章正文（XHTML）。`format` 参数当前仅支持 EPUB 路径 e_0/e_1/e_3。
    pub async fn fetch_chapter_html(
        &self,
        book_id: &str,
        chapter_uid: i64,
    ) -> Result<String, String> {
        let ps = self.fetch_psvts(book_id, chapter_uid).await?;
        self.fetch_chapter_html_with_ps(book_id, chapter_uid, &ps).await
    }

    /// 用已知 `psvts` 取正文（缓存命中时跳过 600KB 阅读页请求）。
    pub async fn fetch_chapter_html_with_ps(
        &self,
        book_id: &str,
        chapter_uid: i64,
        ps: &str,
    ) -> Result<String, String> {
        let enc_book = encode_reader_id(book_id);
        let enc_chapter = encode_reader_id(&chapter_uid.to_string());
        let pc = encode_reader_id(&now_secs().to_string());
        let mut parts: Vec<String> = Vec::new();
        for index in [0usize, 1, 3] {
            let r: i64 = {
                let n: i64 = rand::thread_rng().gen_range(10_000..100_000);
                n * n
            };
            let mut payload: BTreeMap<String, Value> = BTreeMap::new();
            payload.insert("b".into(), json!(enc_book));
            payload.insert("c".into(), json!(enc_chapter));
            payload.insert("r".into(), json!(r));
            payload.insert("st".into(), json!(0));
            payload.insert("ct".into(), json!(now_secs()));
            payload.insert("ps".into(), json!(ps));
            payload.insert("pc".into(), json!(pc));
            payload.insert("sc".into(), json!(0));
            let s = reader_checksum(&payload);
            payload.insert("s".into(), json!(s));
            let resp = http()
                .post(format!("{}/web/book/chapter/e_{}", WEB_ORIGIN, index))
                .header("user-agent", WEB_UA)
                .header("origin", WEB_ORIGIN)
                .header("referer", format!("{}/", WEB_ORIGIN))
                .header("accept", "application/json")
                .header("content-type", "application/json")
                .header("x-wrpa-0", X_WRPA)
                .header("cookie", &self.cookie)
                .body(serde_json::to_string(&payload).unwrap_or_default())
                .send()
                .await
                .map_err(|e| format!("请求正文分片 e_{} 失败: {}", index, e))?;
            let status = resp.status().as_u16();
            let text = resp.text().await.unwrap_or_default();
            if status != 200 {
                return Err(format!("正文分片 e_{} HTTP {}", index, status));
            }
            if text.starts_with('{') {
                let msg: Map<String, Value> = serde_json::from_str(&text).unwrap_or_default();
                let code = msg
                    .get("errCode")
                    .or_else(|| msg.get("errcode"))
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "无".into());
                let emsg = msg
                    .get("errMsg")
                    .or_else(|| msg.get("errmsg"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                return Err(format!(
                    "正文分片 e_{} 不可用（code {}）{}",
                    index, code, emsg
                ));
            }
            let part = if text.starts_with('"') {
                serde_json::from_str::<String>(&text).unwrap_or(text)
            } else {
                text
            };
            parts.push(part);
        }
        decode_chapter_parts(&parts)
    }
}

/// 把章节 XHTML 粗加工为可读纯文本（按段落换行，实体解码）。
pub fn html_to_text(html: &str) -> String {
    html_to_text_ex(html, false)
}

/// 生成带插图占位标记的正文：图片位置输出一行 `\u{FFFC}<url>`（供分页器插入图片块）。
pub fn html_to_content(html: &str) -> String {
    html_to_text_ex(html, true)
}

fn html_to_text_ex(html: &str, include_images: bool) -> String {
    let lower = html.to_ascii_lowercase();
    let start = lower
        .find("<body")
        .and_then(|i| lower[i..].find('>').map(|j| i + j + 1))
        .unwrap_or(0);
    let end = lower.rfind("</body>").unwrap_or(html.len());
    let body = if start < end { &html[start..end] } else { html };
    let mut out = String::new();
    let mut chars = body.char_indices().peekable();
    let mut skip_depth: usize = 0;
    while let Some((i, c)) = chars.next() {
        if c == '<' {
            // 找标签结束
            let mut j = i + 1;
            let bytes: Vec<(usize, char)> = body[i + 1..].char_indices().take(200).collect();
            let mut end_rel = None;
            for (k, ch) in bytes {
                if ch == '>' {
                    end_rel = Some(k);
                    break;
                }
            }
            let Some(rel_end) = end_rel else { break };
            let tag = &body[i + 1..i + 1 + rel_end];
            j = i + 1 + rel_end + 1;
            let tag_trim = tag.trim();
            let closing = tag_trim.starts_with('/');
            let name_part = tag_trim.trim_start_matches('/').trim_start();
            let name: String = name_part
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_lowercase();
            if include_images && name == "img" && !closing && skip_depth == 0 {
                if let Some(src) = extract_attr(tag_trim, "src") {
                    if src.starts_with("https://") || src.starts_with("http://") {
                        out.push('\n');
                        out.push('\u{FFFC}');
                        out.push_str(&src);
                        out.push('\n');
                    }
                }
            } else if name == "script" || name == "style" {
                if closing {
                    skip_depth = skip_depth.saturating_sub(1);
                } else if !tag_trim.ends_with('/') {
                    skip_depth += 1;
                }
            } else if skip_depth == 0 {
                let block = matches!(
                    name.as_str(),
                    "p" | "div"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "li"
                        | "tr"
                        | "blockquote"
                        | "section"
                        | "article"
                );
                let single = matches!(name.as_str(), "br" | "hr");
                if block {
                    out.push('\n');
                    if closing || name.starts_with('h') {
                        out.push('\n');
                    }
                } else if single {
                    out.push('\n');
                }
            }
            // 跳过已处理的标签
            while let Some(&(k, _)) = chars.peek() {
                if k < j {
                    chars.next();
                } else {
                    break;
                }
            }
            continue;
        }
        if skip_depth == 0 {
            if c == '&' {
                if let Some(semi) = body[i..].find(';').filter(|&s| s <= 10) {
                    let entity = &body[i + 1..i + semi];
                    if let Some(decoded) = decode_entity(entity) {
                        out.push_str(&decoded);
                        let target = i + semi + 1;
                        while let Some(&(k, _)) = chars.peek() {
                            if k < target {
                                chars.next();
                            } else {
                                break;
                            }
                        }
                        continue;
                    }
                }
                out.push('&');
            } else {
                out.push(c);
            }
        }
    }
    normalize_text(&out)
}

/// 从标签文本中提取属性值（支持双引号/单引号/裸值）。
fn extract_attr(tag: &str, attr: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{}=", attr.to_ascii_lowercase());
    let idx = lower.find(&needle)?;
    if idx > 0 {
        let prev = lower.as_bytes()[idx - 1];
        if !(prev == b' ' || prev == b'\t' || prev == b'\n' || prev == b'\r') {
            return None;
        }
    }
    let rest = tag[idx + needle.len()..].trim_start();
    let mut chars = rest.chars();
    let first = chars.next()?;
    if first == '"' || first == '\'' {
        let quote = first;
        let end = rest[1..].find(quote)?;
        Some(rest[1..1 + end].to_string())
    } else {
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        if end == 0 {
            None
        } else {
            Some(rest[..end].to_string())
        }
    }
}

fn decode_entity(entity: &str) -> Option<String> {
    let named = match entity.to_ascii_lowercase().as_str() {
        "nbsp" => " ",
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "ldquo" => "\u{201C}",
        "rdquo" => "\u{201D}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "mdash" => "\u{2014}",
        "ndash" => "\u{2013}",
        "hellip" => "\u{2026}",
        "middot" => "\u{00B7}",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_string());
    }
    if let Some(rest) = entity.strip_prefix('#') {
        let code = if let Some(hex) = rest.strip_prefix('x').or_else(|| rest.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            rest.parse::<u32>().ok()?
        };
        return char::from_u32(code).map(|c| c.to_string());
    }
    None
}

fn normalize_text(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.split('\n') {
        let trimmed = line.trim();
        let collapsed: String = {
            let mut s = String::new();
            let mut prev_space = false;
            for ch in trimmed.chars() {
                if ch.is_whitespace() {
                    if !prev_space {
                        s.push(' ');
                    }
                    prev_space = true;
                } else {
                    s.push(ch);
                    prev_space = false;
                }
            }
            s
        };
        lines.push(collapsed);
    }
    let mut result = String::new();
    let mut blank_run = 0usize;
    for l in lines {
        if l.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !result.is_empty() {
                result.push('\n');
            }
        } else {
            blank_run = 0;
            if !result.is_empty() && !result.ends_with('\n') {
                result.push('\n');
            }
            result.push_str(&l);
        }
    }
    result.trim().to_string()
}


// ============================= 进程内缓存 =============================
// 目的：阅读时避免每章重复「初始化网页会话 + 拉 600KB 阅读页取 psvts」；
// 并缓存章节 HTML（LRU 12 章）与阅读器 token。只存在内存，不落盘、不打印。

use std::collections::{HashMap, VecDeque};
use std::sync::OnceLock;
use tokio::sync::Mutex;

struct WebCache {
    session: Option<(WebSession, std::time::Instant)>,
    reader_token: Option<String>,
    psvts: HashMap<(String, i64), String>,
    chapters: HashMap<(String, i64), String>,
    order: VecDeque<(String, i64)>,
}

const MAX_CACHED_CHAPTERS: usize = 12;
const SESSION_TTL_SECS: u64 = 1800; // wr_skey 5400s，提前一半刷新

fn cache() -> &'static Mutex<WebCache> {
    static C: OnceLock<Mutex<WebCache>> = OnceLock::new();
    C.get_or_init(|| {
        Mutex::new(WebCache {
            session: None,
            reader_token: None,
            psvts: HashMap::new(),
            chapters: HashMap::new(),
            order: VecDeque::new(),
        })
    })
}

/// 进程内缓存的网页会话；超过 TTL 自动重建。
pub async fn cached_web_session(sess: &Session) -> Result<WebSession, String> {
    {
        let c = cache().lock().await;
        if let Some((ws, t)) = &c.session {
            if t.elapsed().as_secs() < SESSION_TTL_SECS {
                return Ok(ws.clone());
            }
        }
    }
    let ws = WebSession::init(sess).await?;
    {
        let mut c = cache().lock().await;
        c.session = Some((ws.clone(), std::time::Instant::now()));
        c.reader_token = None;
    }
    Ok(ws)
}

/// 清掉会话与 token（Cookie 失效时重试用）。
pub async fn invalidate_web_session() {
    let mut c = cache().lock().await;
    c.session = None;
    c.reader_token = None;
}

/// 取一章正文 HTML（带会话/psvts/章节三级缓存 + 首次失败自动换会话重试一次）。
pub async fn chapter_html_cached(
    sess: &Session,
    book_id: &str,
    chapter_uid: i64,
) -> Result<String, String> {
    let key = (book_id.to_string(), chapter_uid);
    {
        let c = cache().lock().await;
        if let Some(html) = c.chapters.get(&key) {
            return Ok(html.clone());
        }
    }
    let ws = cached_web_session(sess).await?;
    let psvts_cached = { cache().lock().await.psvts.get(&key).cloned() };
    let ps = match psvts_cached {
        Some(p) => p,
        None => {
            let p = ws.fetch_psvts(book_id, chapter_uid).await?;
            cache().lock().await.psvts.insert(key.clone(), p.clone());
            p
        }
    };
    let html = match ws.fetch_chapter_html_with_ps(book_id, chapter_uid, &ps).await {
        Ok(h) => h,
        Err(first_err) => {
            // Cookie 过期/会话失效：清会话、重新初始化、重新取 psvts 再试一次
            invalidate_web_session().await;
            let ws2 = cached_web_session(sess).await?;
            let ps2 = ws2.fetch_psvts(book_id, chapter_uid).await?;
            cache().lock().await.psvts.insert(key.clone(), ps2.clone());
            ws2.fetch_chapter_html_with_ps(book_id, chapter_uid, &ps2)
                .await
                .map_err(|e| format!("{}（重试后仍失败: {}）", first_err, e))?
        }
    };
    {
        let mut c = cache().lock().await;
        if c.chapters.insert(key.clone(), html.clone()).is_none() {
            c.order.push_back(key);
            while c.order.len() > MAX_CACHED_CHAPTERS {
                if let Some(old) = c.order.pop_front() {
                    c.chapters.remove(&old);
                }
            }
        }
    }
    Ok(html)
}


// ============================= 插图下载 =============================

/// 解码后的插图（RGBA8，仅存在内存/纹理）。
pub struct ImageData {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// 下载并解码一张插图（`res.weread.qq.com/wrepub/...` 直链）；超大图按长边限制缩略。
pub async fn download_image(url: &str) -> Result<ImageData, String> {
    let resp = http()
        .get(url)
        .header("user-agent", WEB_UA)
        .header("referer", format!("{}/", WEB_ORIGIN))
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("下载图片失败: {}", e))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("下载图片 HTTP {}", status));
    }
    let bytes = resp.bytes().await.map_err(|e| format!("读取图片失败: {}", e))?;
    let mut img = image::load_from_memory(&bytes).map_err(|e| format!("图片解码失败: {}", e))?;
    let (w0, h0) = (img.width(), img.height());
    if w0 == 0 || h0 == 0 {
        return Err("图片尺寸为 0".into());
    }
    if w0 > 900 || h0 > 1600 {
        let scale = (900.0 / w0 as f32).min(1600.0 / h0 as f32);
        let nw = ((w0 as f32 * scale).round() as u32).max(1);
        let nh = ((h0 as f32 * scale).round() as u32).max(1);
        img = img.thumbnail(nw, nh);
    }
    let rgba = img.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    Ok(ImageData {
        url: url.to_string(),
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_reader_id_shape() {
        let e = encode_reader_id("833599");
        assert!(e.starts_with(|c: char| c.is_ascii_hexdigit()));
        assert!(e.chars().all(|c| c.is_ascii_alphanumeric()));
        assert!(e.len() >= 20);
        // 同一输入稳定
        assert_eq!(e, encode_reader_id("833599"));
        // 章节号 27 与 833599 不同
        assert_ne!(e, encode_reader_id("27"));
    }

    #[test]
    fn checksum_is_lowercase_hex() {
        let mut p: BTreeMap<String, Value> = BTreeMap::new();
        p.insert("b".into(), json!("abc"));
        p.insert("n".into(), json!(12));
        let s = reader_checksum(&p);
        assert!(!s.is_empty());
        assert!(s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }

    #[test]
    fn html_to_text_basic() {
        let html = r#"<html><body><h1>标题</h1><p>第一段&amp;内容</p><p>第二段<br/>换行</p><script>var a=1;</script></body></html>"#;
        let t = html_to_text(html);
        assert!(t.contains("标题"));
        assert!(t.contains("第一段&内容"));
        assert!(!t.contains("var a=1"));
        assert!(t.contains("换行"));
    }
}
