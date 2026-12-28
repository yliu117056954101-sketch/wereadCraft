//! 本地会话存取：`%APPDATA%\wereadCraft\session.json`（含令牌，不入 git）。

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
    base.join("wereadCraft")
}

/// 自检：保存 → 回读 → 清除（`wereadCraft.exe --selftest-session`）。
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

/// 阅读偏好（字号 / 主题），落 `settings.json`（与 session.json 同目录）。
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub font_size: f32,
    /// 0 纸张 1 米黄 2 护眼 3 夜间
    pub theme: u8,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            font_size: 18.0,
            theme: 0,
        }
    }
}

pub fn prefs_path() -> PathBuf {
    session_dir().join("settings.json")
}

pub fn load_prefs() -> Prefs {
    fs::read_to_string(prefs_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Prefs>(&t).ok())
        .map(|p| Prefs {
            font_size: p.font_size.clamp(14.0, 30.0),
            theme: p.theme.min(3),
        })
        .unwrap_or_default()
}

pub fn save_prefs(prefs: &Prefs) -> Result<(), String> {
    let dir = session_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建配置目录失败: {}", e))?;
    let json = serde_json::to_string_pretty(prefs).map_err(|e| format!("序列化配置失败: {}", e))?;
    fs::write(dir.join("settings.json"), json).map_err(|e| format!("写入配置失败: {}", e))
}
