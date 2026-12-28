//! 本地会话存取：`%APPDATA%\weread-rs\session.json`（含令牌，不入 git）。

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub vid: String,
    pub access_token: String,
    pub refresh_token: String,
    pub device_id: String,
}

fn session_dir() -> PathBuf {
    // 测试/自检可用 WEREAD_RS_DATA_DIR 覆盖（不改变默认落点）
    if let Ok(dir) = std::env::var("WEREAD_RS_DATA_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("weread-rs")
}

/// 自检：保存 → 回读 → 清除（`weread-rs.exe --selftest-session`）。
pub fn selftest() -> Result<(), String> {
    let s = Session {
        vid: "selftest".into(),
        access_token: "dummy-token".into(),
        refresh_token: "dummy-refresh".into(),
        device_id: "dummy-device".into(),
    };
    save(&s)?;
    let loaded = load().ok_or("回读会话失败")?;
    if loaded != s {
        return Err("回读会话与写入不一致".into());
    }
    clear()?;
    Ok(())
}

pub fn session_path() -> PathBuf {
    session_dir().join("session.json")
}

/// 启动时加载已保存的会话；文件缺失或损坏都视为未登录。
pub fn load() -> Option<Session> {
    let path = session_path();
    let text = fs::read_to_string(&path).ok()?;
    match serde_json::from_str::<Session>(&text) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("[session] 会话文件损坏，已忽略: {}", e);
            None
        }
    }
}

pub fn save(session: &Session) -> Result<(), String> {
    let dir = session_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建会话目录失败: {}", e))?;
    let path = dir.join("session.json");
    let json = serde_json::to_string_pretty(session).map_err(|e| format!("序列化会话失败: {}", e))?;
    fs::write(&path, json).map_err(|e| format!("写入会话失败: {}", e))?;
    Ok(())
}

pub fn clear() -> Result<(), String> {
    let path = session_path();
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("删除会话失败: {}", e)),
    }
}

/// 日志里只显示令牌前 6 位 + 长度。
pub fn mask_token(token: &str) -> String {
    let prefix: String = token.chars().take(6).collect();
    format!("{}…（{} 字符）", prefix, token.chars().count())
}
