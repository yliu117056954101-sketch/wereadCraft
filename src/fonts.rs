//! 正文字体注册与切换。
//!
//! 作用：
//! - 启动时把本机可用的候选阅读字体一次性读入 egui 字体表（键名 `rf_<id>`），
//!   界面中文兜底字体 `cjk` 沿用原逻辑（微软雅黑优先）；
//! - 按 `settings.json` 的 `font` 选一个作为正文字族 `reading` 的首选（后面挂 `cjk` 兜底）；
//! - 运行时切换字体 = 只重建 `reading` 族再 `ctx.set_fonts`，不重新读盘（FontData 共享 Arc）。
//!
//! 候选顺序即菜单顺序；默认选思源宋体（缺失时回退到按表序第一个可用字体）。
//! 霞鹜文楷只在系统/用户字体目录里装了才出现。

use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// 一个候选正文字体：`id` 是写入 settings.json 的稳定标识。
pub struct ReadingFont {
    pub id: &'static str,
    pub name: &'static str,
    /// 候选文件路径（按序取第一个存在的；用户字体目录同名文件也会尝试）
    pub files: &'static [&'static str],
}

pub const READING_FONTS: &[ReadingFont] = &[
    ReadingFont {
        id: "noto_serif",
        name: "思源宋体",
        files: &[r"C:\Windows\Fonts\NotoSerifSC-VF.ttf"],
    },
    ReadingFont {
        id: "noto_sans",
        name: "思源黑体",
        files: &[r"C:\Windows\Fonts\NotoSansSC-VF.ttf"],
    },
    ReadingFont {
        id: "wenkai",
        name: "霞鹜文楷",
        files: &[
            r"C:\Windows\Fonts\LXGWWenKai-Regular.ttf",
            r"C:\Windows\Fonts\LXGWWenKai.ttf",
        ],
    },
    ReadingFont {
        id: "stzhongsong",
        name: "华文中宋",
        files: &[r"C:\Windows\Fonts\STZHONGS.TTF"],
    },
    ReadingFont {
        id: "st_song",
        name: "华文宋体",
        files: &[r"C:\Windows\Fonts\STSONG.TTF"],
    },
    ReadingFont {
        id: "simkai",
        name: "楷体",
        files: &[r"C:\Windows\Fonts\simkai.ttf"],
    },
    ReadingFont {
        id: "simfang",
        name: "仿宋",
        files: &[r"C:\Windows\Fonts\simfang.ttf"],
    },
    ReadingFont {
        id: "simsun",
        name: "宋体",
        files: &[r"C:\Windows\Fonts\simsun.ttc"],
    },
];

struct Loaded {
    /// 界面字体 + 全部可用正文字体已装入；`reading` 族在 apply 时按所选挂上
    base: egui::FontDefinitions,
    /// 本机可用的候选（READING_FONTS 下标，升序）
    available: Vec<usize>,
}

static LOADED: OnceLock<Loaded> = OnceLock::new();

/// 读音标文件：先按表内绝对路径，再看用户字体目录（`%LOCALAPPDATA%\Microsoft\Windows\Fonts`）同名文件。
fn read_first(spec: &ReadingFont) -> Option<Vec<u8>> {
    let mut cands: Vec<PathBuf> = spec.files.iter().map(PathBuf::from).collect();
    if let Ok(lad) = std::env::var("LOCALAPPDATA") {
        for f in spec.files {
            if let Some(name) = Path::new(f).file_name() {
                cands.push(
                    PathBuf::from(&lad)
                        .join("Microsoft")
                        .join("Windows")
                        .join("Fonts")
                        .join(name),
                );
            }
        }
    }
    for p in cands {
        if let Ok(b) = std::fs::read(&p) {
            if !b.is_empty() {
                return Some(b);
            }
        }
    }
    None
}

/// 初始化：载入界面 CJK 兜底字体 + 全部可用正文字体，按 `saved_id` 选出生效字体并应用。
/// 返回值：生效字体在 `READING_FONTS` 里的下标。
pub fn init(ctx: &egui::Context, saved_id: &str) -> usize {
    let mut fonts = egui::FontDefinitions::default();

    // 1) 界面中文兜底字体（原 setup_cjk_fonts 逻辑，未变）
    for path in [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\Deng.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("cjk".to_owned(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk".to_owned());
            break;
        }
    }
    if !fonts.font_data.contains_key("cjk") {
        eprintln!("[font] 未找到 Windows 中文字体，界面中文可能显示为方块");
    }

    // 2) 候选正文字体：存在的全载入，记下可用下标
    let mut available = Vec::new();
    for (i, spec) in READING_FONTS.iter().enumerate() {
        if let Some(bytes) = read_first(spec) {
            fonts.font_data.insert(
                format!("rf_{}", spec.id),
                egui::FontData::from_owned(bytes).into(),
            );
            available.push(i);
        }
    }
    let _ = LOADED.set(Loaded {
        base: fonts,
        available,
    });

    let sel = resolve(saved_id);
    apply(ctx, sel);
    sel
}

/// 按保存的 id 解析出生效字体下标：命中可用候选就用它；否则默认思源宋体；再否则第一个可用。
pub fn resolve(saved_id: &str) -> usize {
    let Some(l) = LOADED.get() else {
        return 0;
    };
    if let Some(&i) = l.available.iter().find(|&&i| READING_FONTS[i].id == saved_id) {
        return i;
    }
    if let Some(&i) = l
        .available
        .iter()
        .find(|&&i| READING_FONTS[i].id == DEFAULT_ID)
    {
        return i;
    }
    l.available.first().copied().unwrap_or(0)
}

const DEFAULT_ID: &str = "noto_serif";

/// 把第 `idx` 个候选挂成正文字族 `reading`（首选 + cjk 兜底）并交给 egui。
pub fn apply(ctx: &egui::Context, idx: usize) {
    let Some(l) = LOADED.get() else {
        return;
    };
    let mut defs = l.base.clone();
    let mut fam: Vec<String> = Vec::new();
    if l.available.contains(&idx) {
        fam.push(format!("rf_{}", READING_FONTS[idx].id));
    } else {
        eprintln!("[font] 字体下标 {} 不可用，正文字族回退 cjk", idx);
    }
    fam.push("cjk".to_owned());
    defs.families.insert(
        egui::FontFamily::Name(Arc::from("reading")),
        fam,
    );
    ctx.set_fonts(defs);
}

/// 本机可用的候选下标列表。
pub fn available() -> &'static [usize] {
    LOADED.get().map(|l| l.available.as_slice()).unwrap_or(&[])
}

pub fn name(idx: usize) -> &'static str {
    READING_FONTS
        .get(idx)
        .map(|f| f.name)
        .unwrap_or("默认")
}

pub fn id(idx: usize) -> &'static str {
    READING_FONTS.get(idx).map(|f| f.id).unwrap_or(DEFAULT_ID)
}
