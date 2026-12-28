//! 微信扫码登录协议（移动端 E-Ink 2.1.2 客户端同款口径）。
//!
//! 流程：`/wxticket` 取票据 → 微信 `qrconnect` 取 uuid → 本地生成二维码 →
//! 长轮询 `long.open.weixin.qq.com/connect/l/qrconnect` → 确认后 `/login` 换令牌。
//!
//! 协议事实参考 `shiyi-0x7f/OlibTauri`（GPL-3.0）的公开文档与实现，本文件为独立重写，
//! 未复制其源码。

use crate::session::{self, Session};
use rand::Rng;
use reqwest::Client;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;
use std::time::Duration;

pub const BASE_URL: &str = "https://i.weread.qq.com";
pub const USER_AGENT: &str =
    "WeRead/2.1.2 WRBrand/Onyx wr_eink Dalvik/2.1.0 (Linux; U; Android 11; BOOX Build/onyx)";

/// 附带的客户端版本头（与 E-Ink 2.1.2 客户端一致）。
pub const VERSION_HEADERS: [(&str, &str); 5] = [
    ("baseapi", "30"),
    ("appver", "2.1.2.10245900"),
    ("basever", "2.1.2.10245900"),
    ("osver", "11"),
    ("channelId", "900"),
];

const WEREAD_APP_ID: &str = "wxab9b71ad2b90ff34";
const QR_SCOPE: &str = "snsapi_userinfo,snsapi_timeline,snsapi_friend";

static HTTP: OnceLock<Client> = OnceLock::new();

pub fn http() -> &'static Client {
    HTTP.get_or_init(|| {
        Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(80))
            .build()
            .expect("构建 HTTP 客户端失败")
    })
}

/// 解析 JSON 对象响应。
pub fn parse_object(text: &str, op: &str) -> Result<Map<String, Value>, String> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err(format!("{}：返回了非对象 JSON", op)),
        Err(_) => Err(format!("{}：返回了非 JSON 内容（{} 字节）", op, text.len())),
    }
}

/// 读取 `errCode` / `errcode`（数字或数字字符串）。
pub fn error_code(map: &Map<String, Value>) -> Option<i64> {
    let raw = map.get("errCode").or_else(|| map.get("errcode"))?;
    match raw {
        Value::Null => None,
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn error_message(map: &Map<String, Value>, op: &str) -> String {
    let msg = map
        .get("errMsg")
        .or_else(|| map.get("errmsg"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let code = error_code(map)
        .map(|c| c.to_string())
        .unwrap_or_else(|| "无".into());
    if msg.is_empty() {
        format!("{}失败（code {}）", op, code)
    } else {
        format!("{}失败（code {}）：{}", op, code, msg)
    }
}

/// 登录签名：`sha256_hex("{timestamp_ms}{device_id}{random}")`。
pub fn sign(timestamp_ms: i64, device_id: &str, random: u32) -> String {
    let digest = Sha256::digest(format!("{}{}{}", timestamp_ms, device_id, random).as_bytes());
    digest.iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn random_digits(count: usize) -> String {
    let mut rng = rand::thread_rng();
    (0..count)
        .map(|_| char::from(b'0' + rng.gen_range(0..10u8)))
        .collect()
}

#[derive(Debug, Clone)]
pub struct QrStart {
    pub uuid: String,
    /// 二维码内容（`https://open.weixin.qq.com/connect/confirm?uuid=…`）。
    pub qr_content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrStatus {
    Waiting,
    Scanned,
    Confirmed,
    Expired,
    Declined,
}

#[derive(Debug, Clone)]
pub struct QrPoll {
    pub status: QrStatus,
    /// 下一次轮询回传的 `last`。
    pub last: Option<i64>,
    /// 已确认时微信返回的授权码。
    pub wx_code: Option<String>,
}

fn options_http() -> &'static Client {
    static OPT: OnceLock<Client> = OnceLock::new();
    OPT.get_or_init(|| {
        Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("构建 HTTP 客户端失败")
    })
}

/// 第一步 + 第二步：取票据并换到二维码 uuid。
pub async fn start() -> Result<QrStart, String> {
    let resp = http()
        .get(format!("{}/wxticket", BASE_URL))
        .query(&[("nonceStr", "weread")])
        .header("User-Agent", USER_AGENT)
        .pipe_version_headers()
        .send()
        .await
        .map_err(|e| format!("获取扫码票据请求失败: {}", e))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("获取扫码票据 HTTP {}（{} 字节）", status.as_u16(), text.len()));
    }
    let ticket = parse_object(&text, "获取扫码票据")?;
    let signature = ticket
        .get("signature")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("扫码票据缺少 signature")?
        .to_string();
    let timestamp = match ticket.get("timeStamp") {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => return Err("扫码票据缺少 timeStamp".into()),
    };

    let resp = options_http()
        .get("https://open.weixin.qq.com/connect/sdk/qrconnect")
        .header("User-Agent", USER_AGENT)
        .query(&[
            ("appid", WEREAD_APP_ID),
            ("noncestr", "weread"),
            ("timestamp", timestamp.as_str()),
            ("scope", QR_SCOPE),
            ("signature", signature.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("获取微信二维码请求失败: {}", e))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("获取微信二维码 HTTP {}", status.as_u16()));
    }
    let body = parse_object(&text, "获取微信二维码")?;
    if error_code(&body).unwrap_or(0) != 0 {
        return Err(error_message(&body, "获取微信二维码"));
    }
    let uuid = body
        .get("uuid")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("微信二维码响应缺少 uuid")?
        .to_string();
    Ok(QrStart {
        qr_content: format!("https://open.weixin.qq.com/connect/confirm?uuid={}", uuid),
        uuid,
    })
}

trait VersionHeaders {
    fn pipe_version_headers(self) -> Self;
}

impl VersionHeaders for reqwest::RequestBuilder {
    fn pipe_version_headers(self) -> Self {
        VERSION_HEADERS
            .iter()
            .fold(self, |b, (k, v)| b.header(*k, *v))
    }
}

/// 第四步：单次长轮询。
pub async fn poll(uuid: &str, last: Option<i64>) -> Result<QrPoll, String> {
    let mut query = vec![("f", "json".to_string()), ("uuid", uuid.to_string())];
    if let Some(last) = last {
        query.push(("last", last.to_string()));
    }
    let resp = options_http()
        .get("https://long.open.weixin.qq.com/connect/l/qrconnect")
        .header("User-Agent", "Mozilla/5.0")
        .query(&query)
        .send()
        .await
        .map_err(|e| format!("扫码状态轮询失败: {}", e))?;
    let text = resp.text().await.unwrap_or_default();
    let data = parse_object(&text, "扫码状态")?;
    let code = match data.get("wx_errcode") {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.parse::<i64>().ok(),
        _ => None,
    };
    let wx_code = data
        .get("wx_code")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    match code {
        Some(408) => Ok(QrPoll { status: QrStatus::Waiting, last: code, wx_code: None }),
        Some(404) => Ok(QrPoll { status: QrStatus::Scanned, last: code, wx_code: None }),
        Some(405) => {
            if wx_code.is_none() {
                return Err("扫码已确认但未返回授权码".into());
            }
            Ok(QrPoll { status: QrStatus::Confirmed, last: code, wx_code })
        }
        Some(402) => Ok(QrPoll { status: QrStatus::Expired, last: code, wx_code: None }),
        Some(403) => Ok(QrPoll { status: QrStatus::Declined, last: code, wx_code: None }),
        other => Err(format!("未知扫码状态: {:?}", other)),
    }
}

/// 第五步：用授权码换令牌并落盘会话。
pub async fn exchange(wx_code: &str) -> Result<Session, String> {
    let device_id = format!("eink334691225{}", random_digits(19));
    let timestamp = now_ms();
    let random: u32 = rand::thread_rng().gen_range(0..1000);
    let install_id = format!("eink31{}", random_digits(26));
    let body = json!({
        "appFirstInstall": 1,
        "code": wx_code,
        "deviceId": device_id,
        "deviceName": "BOOX",
        "installId": install_id,
        "isAutoLogout": 0,
        "isFromQrcode": 1,
        "random": random,
        "signature": sign(timestamp, &device_id, random),
        "timestamp": timestamp,
        "trackId": "",
        "deviceType": 3,
    });
    let resp = http()
        .post(format!("{}/login", BASE_URL))
        .header("User-Agent", USER_AGENT)
        .pipe_version_headers()
        .header("Content-Type", "application/json; charset=UTF-8")
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| format!("登录换令牌请求失败: {}", e))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let map = parse_object(&text, "登录换令牌").unwrap_or_default();
    if !status.is_success() {
        return Err(error_message(&map, "登录换令牌"));
    }
    if error_code(&map).is_some_and(|c| c != 0) {
        return Err(error_message(&map, "登录换令牌"));
    }
    let vid = match map.get("vid") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => return Err("登录响应缺少 vid".into()),
    };
    let access_token = map
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("登录响应缺少 accessToken")?
        .to_string();
    let refresh_token = map
        .get("refreshToken")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("登录响应缺少 refreshToken")?
        .to_string();
    let sess = Session { vid, access_token, refresh_token, device_id };
    session::save(&sess)?;
    Ok(sess)
}

pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `--probe` 只读协议探针：不打界面，验证 wxticket / qrconnect / 一次轮询。
pub async fn probe() -> Result<(), String> {
    println!("[probe] GET /wxticket …");
    let qr = start().await?;
    println!("[probe] uuid={} ({} 位)", qr.uuid, qr.uuid.len());
    println!("[probe] qr_content={}", qr.qr_content);
    println!("[probe] 长轮询一次（最多约 30 秒）…");
    let t = std::time::Instant::now();
    let p = poll(&qr.uuid, None).await?;
    println!(
        "[probe] status={:?} last={:?} 耗时={:.1}s",
        p.status,
        p.last,
        t.elapsed().as_secs_f32()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_is_lowercase_sha256_hex() {
        let s = sign(1700000000000, "eink3346912250000000000000000000", 42);
        assert_eq!(s.len(), 64);
        assert!(s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        // 已知向量：sha256("abc")
        let digest = Sha256::digest(b"abc");
        let hex: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parse_and_error_code_variants() {
        let m = parse_object(r#"{"errcode":"0","uuid":"u1"}"#, "t").unwrap();
        assert_eq!(error_code(&m), Some(0));
        assert!(parse_object("[1]", "t").is_err());
        let m = parse_object(r#"{"wx_errcode":408,"wx_code":""}"#, "t").unwrap();
        assert_eq!(m.get("wx_errcode").and_then(Value::as_i64), Some(408));
    }

    #[test]
    fn mask_token_keeps_prefix_only() {
        let m = session::mask_token("abcdef1234567890");
        assert!(m.starts_with("abcdef"));
        assert!(!m.contains("7890"));
    }
}
