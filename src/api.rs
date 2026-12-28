//! 微信读书移动端资源接口（E-Ink 2.1.2 客户端口径）。
//!
//! 请求层复用 `login` 模块的常量与错误解析；会话令牌只通过请求头发送，不写日志。

use crate::login::{error_code, http, parse_object, BASE_URL, USER_AGENT, VERSION_HEADERS};
use crate::session::Session;
use serde_json::Value;
use std::collections::HashMap;

/// 带会话令牌的 GET 请求，返回 JSON 对象。
pub async fn get(
    sess: &Session,
    path: &str,
    query: &[(&str, String)],
) -> Result<serde_json::Map<String, Value>, String> {
    let mut builder = http()
        .get(format!("{}{}", BASE_URL, path))
        .header("User-Agent", USER_AGENT)
        .header("vid", &sess.vid)
        .header("accessToken", &sess.access_token);
    for (k, v) in VERSION_HEADERS {
        builder = builder.header(k, v);
    }
    if !query.is_empty() {
        builder = builder.query(query);
    }
    let resp = builder
        .send()
        .await
        .map_err(|e| format!("请求 {} 失败: {}", path, e))?;
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    if status == 401 {
        return Err("会话已失效（HTTP 401），请退出后重新扫码登录".into());
    }
    let map = parse_object(&text, path)?;
    if let Some(code) = error_code(&map) {
        if code != 0 {
            let msg = map
                .get("errMsg")
                .or_else(|| map.get("errmsg"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let hint = if code == -2012 {
                "（令牌过期，请重新扫码登录）"
            } else {
                ""
            };
            return Err(format!("接口 {} 返回错误 code {}：{}{}", path, code, msg, hint));
        }
    }
    if status >= 400 {
        return Err(format!("接口 {} HTTP {}", path, status));
    }
    Ok(map)
}

#[derive(Debug, Clone)]
pub struct BookItem {
    pub book_id: String,
    pub title: String,
    pub author: String,
    /// 0-100（1 即 1%）。
    pub progress: i64,
    pub finished: bool,
    /// 上次阅读到的章节 UID（来自书架 bookProgress，可能为 None）。
    pub last_chapter_uid: Option<i64>,
    pub read_update_time: i64,
    pub category: String,
    /// 封面直链（`https://.../t6_<bookId>.jpg`，约 250×358）。
    pub cover: String,
    /// 书籍格式：epub / txt / pdf …
    pub format: String,
    /// 累计阅读秒数（来自 bookProgress.readingTime）。
    pub reading_time: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Shelf {
    pub books: Vec<BookItem>,
    /// 接口返回的 bookCount / pureBookCount（用于核对）。
    pub book_count: usize,
}

fn as_i64(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn as_string(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// 书架同步：`GET /shelf/sync`，按最近阅读时间倒序。
pub async fn fetch_shelf(sess: &Session) -> Result<Shelf, String> {
    let map = get(sess, "/shelf/sync", &[]).await?;

    // bookProgress: 每本书的进度（可能缺失，缺失视为 0）
    let mut progress: HashMap<String, (i64, Option<i64>, i64)> = HashMap::new();
    for p in map
        .get("bookProgress")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = as_string(p.get("bookId"));
        if !id.is_empty() {
            let ch = p.get("chapterUid").and_then(Value::as_i64).filter(|v| *v > 0);
            progress.insert(
                id,
                (
                    as_i64(p.get("progress")),
                    ch,
                    as_i64(p.get("readingTime")),
                ),
            );
        }
    }

    let mut books = Vec::new();
    for b in map.get("books").and_then(Value::as_array).into_iter().flatten() {
        let book_id = as_string(b.get("bookId"));
        let title = as_string(b.get("title"));
        if book_id.is_empty() || title.is_empty() {
            continue;
        }
        let finished = as_i64(b.get("finishReading")) == 1;
        let (raw_prog, last_chapter_uid, reading_time) =
            progress.get(&book_id).copied().unwrap_or((0, None, 0));
        let prog = if finished { 100 } else { raw_prog };
        books.push(BookItem {
            book_id,
            title,
            author: as_string(b.get("author")),
            progress: prog.clamp(0, 100),
            finished,
            last_chapter_uid,
            read_update_time: as_i64(b.get("readUpdateTime")),
            category: as_string(b.get("category")),
            cover: as_string(b.get("cover")),
            format: as_string(b.get("format")),
            reading_time,
        });
    }
    books.sort_by_key(|b| std::cmp::Reverse(b.read_update_time));
    Ok(Shelf {
        book_count: map.get("bookCount").and_then(Value::as_u64).unwrap_or(books.len() as u64)
            as usize,
        books,
    })
}

/// 带会话令牌的 POST JSON 请求，返回 JSON 对象。
pub async fn post(
    sess: &Session,
    path: &str,
    body: &Value,
) -> Result<serde_json::Map<String, Value>, String> {
    let mut builder = http()
        .post(format!("{}{}", BASE_URL, path))
        .header("User-Agent", USER_AGENT)
        .header("vid", &sess.vid)
        .header("accessToken", &sess.access_token)
        .header("Content-Type", "application/json; charset=UTF-8");
    for (k, v) in VERSION_HEADERS {
        builder = builder.header(k, v);
    }
    let resp = builder
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| format!("请求 {} 失败: {}", path, e))?;
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    if status == 401 {
        return Err("会话已失效（HTTP 401），请退出后重新扫码登录".into());
    }
    let map = parse_object(&text, path)?;
    if let Some(code) = error_code(&map) {
        if code != 0 {
            let msg = map
                .get("errMsg")
                .or_else(|| map.get("errmsg"))
                .and_then(Value::as_str)
                .unwrap_or("");
            return Err(format!("接口 {} 返回错误 code {}：{}", path, code, msg));
        }
    }
    if status >= 400 {
        return Err(format!("接口 {} HTTP {}", path, status));
    }
    Ok(map)
}

#[derive(Debug, Clone)]
pub struct Chapter {
    pub uid: i64,
    pub idx: i64,
    pub title: String,
    pub level: i64,
    pub word_count: i64,
}

/// 章节目录：`POST /book/chapterInfos`。
pub async fn fetch_toc(sess: &Session, book_id: &str) -> Result<Vec<Chapter>, String> {
    let body = serde_json::json!({
        "bookIds": [book_id],
        "synckeys": [0],
        "updateTimes": [0],
        "maxfreeIdx": [0],
    });
    let map = post(sess, "/book/chapterInfos", &body).await?;
    let updated = map
        .get("data")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|entry| entry.get("updated"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut chapters: Vec<Chapter> = updated
        .iter()
        .map(|c| Chapter {
            uid: as_i64(c.get("chapterUid")),
            idx: as_i64(c.get("chapterIdx")),
            title: as_string(c.get("title")),
            level: as_i64(c.get("level")),
            word_count: as_i64(c.get("wordCount")),
        })
        .filter(|c| c.uid > 0)
        .collect();
    chapters.sort_by_key(|c| (c.idx, c.uid));
    Ok(chapters)
}
