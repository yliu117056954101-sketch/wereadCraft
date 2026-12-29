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

/// 数据目录候选列表：按优先级依次尝试。
/// 1) `WEREAD_RS_DATA_DIR`（测试/自检覆盖）；2) `%APPDATA%\wereadCraft`；
/// 3) `%LOCALAPPDATA%\wereadCraft`；4) exe 同目录的 `wereadCraft-data`（便携兜底）。
/// 某目录不可写（被安全策略/权限挡住）时自动落到下一个，避免登录成功却存不下会话。
fn candidate_dirs() -> Vec<PathBuf> {
    if let Ok(dir) = std::env::var("WEREAD_RS_DATA_DIR") {
        if !dir.trim().is_empty() {
            return vec![PathBuf::from(dir)];
        }
    }
    let mut out = Vec::new();
    if let Ok(base) = std::env::var("APPDATA") {
        out.push(PathBuf::from(base).join("wereadCraft"));
    }
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        out.push(PathBuf::from(base).join("wereadCraft"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join("wereadCraft-data"));
        }
    }
    if out.is_empty() {
        out.push(PathBuf::from("."));
    }
    out
}

/// 主数据目录（用于展示；读写会按候选列表依次尝试）。
pub fn session_dir() -> PathBuf {
    candidate_dirs()
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from("."))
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
    for dir in candidate_dirs() {
        let p = dir.join("session.json");
        if p.is_file() {
            return p;
        }
    }
    session_dir().join("session.json")
}

/// 启动时加载已保存的会话；文件缺失或损坏都视为未登录。
pub fn load() -> Option<Session> {
    // 候选目录里可能同时存在新旧会话文件（如主目录不可写时存到了兜底目录）：
    // 取修改时间最新的那一份，避免读到旧目录里的过期令牌。
    let mut best: Option<(std::time::SystemTime, Session, PathBuf)> = None;
    for dir in candidate_dirs() {
        let path = dir.join("session.json");
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        match serde_json::from_str::<Session>(&text) {
            Ok(s) => {
                let mtime = fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                if best.as_ref().map(|(t, _, _)| mtime > *t).unwrap_or(true) {
                    best = Some((mtime, s, path));
                }
            }
            Err(e) => eprintln!("[session] 会话文件损坏，已忽略 {}: {}", path.display(), e),
        }
    }
    best.map(|(_, s, _)| s)
}

pub fn save(session: &Session) -> Result<(), String> {
    let json = serde_json::to_string_pretty(session).map_err(|e| format!("序列化会话失败: {}", e))?;
    let mut first_err: Option<String> = None;
    for dir in candidate_dirs() {
        if let Err(e) = fs::create_dir_all(&dir) {
            let msg = format!("创建目录失败: {}（{}）", e, dir.display());
            eprintln!("[session] {}", msg);
            first_err.get_or_insert(msg);
            continue;
        }
        let path = dir.join("session.json");
        match fs::write(&path, &json) {
            Ok(()) => {
                // 记下实际落盘位置，便于排查
                if path.parent() != Some(session_dir().as_path()) {
                    eprintln!("[session] 主目录不可写，会话改存到 {}", path.display());
                }
                return Ok(());
            }
            Err(e) => {
                let msg = format!("写入会话失败: {}（{}）", e, path.display());
                eprintln!("[session] {}", msg);
                first_err.get_or_insert(msg);
            }
        }
    }
    Err(first_err.unwrap_or_else(|| "写入会话失败: 没有可用数据目录".into()))
}

pub fn clear() -> Result<(), String> {
    // 尽力删除所有候选目录里的会话文件；删不掉的旧文件会被 load 的「取最新」规则忽略
    for dir in candidate_dirs() {
        let path = dir.join("session.json");
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => eprintln!("[session] 删除会话文件失败（忽略）{}: {}", path.display(), e),
        }
    }
    Ok(())
}

/// 日志里只显示令牌前 6 位 + 长度。
pub fn mask_token(token: &str) -> String {
    let prefix: String = token.chars().take(6).collect();
    format!("{}…（{} 字符）", prefix, token.chars().count())
}

/// 阅读偏好（字号 / 主题 / 字体 / 行距 / 页边距），落 `settings.json`（与 session.json 同目录）。
/// 新增字段缺省时由 `#[serde(default)]` 走 `Default`，老版本 settings.json 可平滑升级。
pub const LINE_SPACING_MIN: f32 = 1.40;
pub const LINE_SPACING_MAX: f32 = 2.40;
pub const LINE_SPACING_DEFAULT: f32 = 1.82;
pub const MARGIN_MIN: f32 = 16.0;
pub const MARGIN_MAX: f32 = 64.0;
pub const MARGIN_DEFAULT: f32 = 30.0;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub font_size: f32,
    /// 0 纸张 1 米黄 2 护眼 3 夜间
    pub theme: u8,
    /// 正文字体 id（见 `fonts::READING_FONTS`）；空 = 默认（思源宋体，缺失回退）
    pub font: String,
    /// 行距倍数（行高 = 字号 × line_spacing）
    pub line_spacing: f32,
    /// 左右页边距（px）
    pub margin: f32,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            font_size: 18.0,
            theme: 0,
            font: String::new(),
            line_spacing: LINE_SPACING_DEFAULT,
            margin: MARGIN_DEFAULT,
        }
    }
}

pub fn prefs_path() -> PathBuf {
    session_dir().join("settings.json")
}

pub fn load_prefs() -> Prefs {
    for dir in candidate_dirs() {
        if let Ok(t) = fs::read_to_string(dir.join("settings.json")) {
            if let Ok(p) = serde_json::from_str::<Prefs>(&t) {
                return Prefs {
                    font_size: p.font_size.clamp(14.0, 30.0),
                    theme: p.theme.min(3),
                    font: p.font,
                    line_spacing: p.line_spacing.clamp(LINE_SPACING_MIN, LINE_SPACING_MAX),
                    margin: p.margin.clamp(MARGIN_MIN, MARGIN_MAX),
                };
            }
        }
    }
    Prefs::default()
}

pub fn save_prefs(prefs: &Prefs) -> Result<(), String> {
    let json = serde_json::to_string_pretty(prefs).map_err(|e| format!("序列化配置失败: {}", e))?;
    let mut first_err: Option<String> = None;
    for dir in candidate_dirs() {
        if fs::create_dir_all(&dir).is_err() {
            continue;
        }
        match fs::write(dir.join("settings.json"), &json) {
            Ok(()) => return Ok(()),
            Err(e) => {
                first_err.get_or_insert(format!(
                    "写入配置失败: {}（{}）",
                    e,
                    dir.join("settings.json").display()
                ));
            }
        }
    }
    Err(first_err.unwrap_or_else(|| "写入配置失败: 没有可用数据目录".into()))
}
