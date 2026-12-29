//! wereadCraft：纯原生 Rust 的微信读书 Windows 桌面客户端（egui/eframe）。
//!
//! - M1 扫码登录（本地二维码 → 长轮询 → 令牌落盘）
//! - M2 书架（/shelf/sync）
//! - M3 分页阅读（真分页：按版面宽高 + 真实字体度量把整章排成行→切页；点击/键盘翻页 + 滑动动画）
//! - M4 进度同步（/web/book/read，翻页防抖上报）

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod fonts;
mod login;
mod reader_ui;
mod session;
mod shelf_ui;
mod web;

use api::{BookItem, Chapter, Shelf};
use eframe::egui;
use login::{QrStatus, QrStart};
use reader_ui::{PageAnim, PageLayout, PendingPage, ReaderTheme};
use shelf_ui::ShelfSort;
use session::Session;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() -> eframe::Result<()> {
    // 会话存取自检：`wereadCraft.exe --selftest-session`
    if std::env::args().any(|a| a == "--selftest-session") {
        match session::selftest() {
            Ok(()) => {
                println!(
                    "[selftest] 会话 保存/回读/清除 OK -> {}",
                    session::session_path().display()
                );
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("[selftest] 失败: {}", e);
                std::process::exit(1);
            }
        }
    }

    // 只读协议探针：`wereadCraft.exe --probe`
    if std::env::args().any(|a| a == "--probe") {
        let rt = tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败");
        match rt.block_on(login::probe()) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("[probe] 失败: {}", e);
                std::process::exit(1);
            }
        }
    }

    // 书架探针：`wereadCraft.exe --shelf-probe`（只读，打印书架摘要）
    if std::env::args().any(|a| a == "--shelf-probe") {
        let Some(sess) = session::load() else {
            eprintln!("[shelf-probe] 没有已保存的会话，请先扫码登录");
            std::process::exit(1);
        };
        let rt = tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败");
        match rt.block_on(api::fetch_shelf(&sess)) {
            Ok(shelf) => {
                println!(
                    "[shelf-probe] bookCount={} 条目={} 前 5 本：",
                    shelf.book_count,
                    shelf.books.len()
                );
                for b in shelf.books.iter().take(5) {
                    println!("  {} | {} | {} | {}%", b.book_id, b.title, b.author, b.progress);
                }
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("[shelf-probe] 失败: {}", e);
                std::process::exit(1);
            }
        }
    }


    // 缓存探针：`wereadCraft.exe --cache-probe <bookId> <chapterUid>`（同章取两次，验证缓存命中）
    if let Some(pos) = std::env::args().position(|a| a == "--cache-probe") {
        let args: Vec<String> = std::env::args().collect();
        let book_id = args.get(pos + 1).cloned().unwrap_or_default();
        let chapter_uid = args
            .get(pos + 2)
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let Some(sess) = session::load() else {
            eprintln!("[cache-probe] 没有已保存的会话，请先扫码登录");
            std::process::exit(1);
        };
        let rt = tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败");
        rt.block_on(async {
            for round in 1..=2 {
                let t = Instant::now();
                let res = web::chapter_html_cached(&sess, &book_id, chapter_uid).await;
                match res {
                    Ok(h) => println!(
                        "[cache-probe] 第 {} 次: {} ms, html {} 字节",
                        round,
                        t.elapsed().as_millis(),
                        h.len()
                    ),
                    Err(e) => println!("[cache-probe] 第 {} 次失败: {}", round, e),
                }
            }
        });
        std::process::exit(0);
    }

    // 目录探针：`wereadCraft.exe --toc-probe <bookId>`（打印目录 uid/idx/level/字数/标题）
    if let Some(pos) = std::env::args().position(|a| a == "--toc-probe") {
        let args: Vec<String> = std::env::args().collect();
        let Some(book_id) = args.get(pos + 1).cloned() else {
            eprintln!("用法: wereadCraft.exe --toc-probe <bookId>");
            std::process::exit(2);
        };
        let Some(sess) = session::load() else {
            eprintln!("[toc-probe] 没有已保存的会话，请先扫码登录");
            std::process::exit(1);
        };
        let rt = tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败");
        match rt.block_on(api::fetch_toc(&sess, &book_id)) {
            Ok(toc) => {
                println!("[toc-probe] 共 {} 章", toc.len());
                for c in &toc {
                    println!("  uid={} idx={} level={} words={} 《{}》", c.uid, c.idx, c.level, c.word_count, c.title);
                }
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("[toc-probe] 失败: {}", e);
                std::process::exit(1);
            }
        }
    }

    // 章节探针：`wereadCraft.exe --chapter-probe <bookId> <chapterUid>`
    if let Some(pos) = std::env::args().position(|a| a == "--chapter-probe") {
        let args: Vec<String> = std::env::args().collect();
        let Some(book_id) = args.get(pos + 1).cloned() else {
            eprintln!("用法: wereadCraft.exe --chapter-probe <bookId> <chapterUid>");
            std::process::exit(2);
        };
        let Some(chapter_uid) = args.get(pos + 2).and_then(|s| s.parse::<i64>().ok()) else {
            eprintln!("用法: wereadCraft.exe --chapter-probe <bookId> <chapterUid>");
            std::process::exit(2);
        };
        let Some(sess) = session::load() else {
            eprintln!("[chapter-probe] 没有已保存的会话，请先扫码登录");
            std::process::exit(1);
        };
        let rt = tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败");
        let result: Result<(), String> = rt.block_on(async {
            let toc = api::fetch_toc(&sess, &book_id).await?;
            println!("[chapter-probe] 目录 {} 章，前 3 章：", toc.len());
            for c in toc.iter().take(3) {
                println!("  uid={} idx={} level={} words={} 《{}》", c.uid, c.idx, c.level, c.word_count, c.title);
            }
            let ws = web::WebSession::init(&sess).await?;
            let html = ws.fetch_chapter_html(&book_id, chapter_uid).await?;
            if let Ok(out) = std::env::var("WEREAD_DUMP_HTML") {
                let _ = std::fs::write(&out, &html);
                println!("[chapter-probe] HTML 已写入 {}", out);
            }
            let text = web::html_to_text(&html);
            println!(
                "[chapter-probe] html {} 字节 / 正文 {} 字，前 300 字：\n{}",
                html.len(),
                text.chars().count(),
                text.chars().take(300).collect::<String>()
            );
            if std::env::var("WEREAD_DUMP_TEXT").is_ok() {
                let out = std::env::var("WEREAD_DUMP_TEXT").unwrap_or_default();
                let _ = std::fs::write(&out, &text);
                println!("[chapter-probe] 全文已写入 {}", out);
            }
            Ok(())
        });
        match result {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("[chapter-probe] 失败: {}", e);
                std::process::exit(1);
            }
        }
    }

    // 字体探针：`wereadCraft.exe --font-probe`（离屏建 egui 上下文，逐个字体验证载入与分页）
    if std::env::args().any(|a| a == "--font-probe") {
        let ctx = egui::Context::default();
        let sel = fonts::init(&ctx, "");
        println!(
            "[font-probe] 可用正文字体 {} 个，默认 [{}] {}",
            fonts::available().len(),
            fonts::id(sel),
            fonts::name(sel)
        );
        let sample = "　　暮春者，春服既成，冠者五六人，童子六七人，浴乎沂，风乎舞雩，咏而归。\
夫天地者，万物之逆旅也；光阴者，百代之过客也。而浮生若梦，为欢几何？\
　　古人秉烛夜游，良有以也。况阳春召我以烟景，大块假我以文章。".repeat(6);
        let dims = std::collections::HashMap::new();
        for &i in fonts::available() {
            fonts::apply(&ctx, i);
            let lay = reader_ui::build_page_layout(
                &ctx, "", &sample, 400.0, 600.0, 18.0, 1, &dims, i as i32,
                session::LINE_SPACING_DEFAULT, session::MARGIN_DEFAULT,
            );
            let rows = lay.galley.rows.len();
            let chars: usize = lay.galley.job.text.chars().count();
            let glyphs: usize = lay.galley.rows.iter().map(|r| r.row.glyphs.len()).sum();
            println!(
                "  [{}] {} -> {} 页 / {} 行 / {} 字 / {} 字形（实测字形数 {}）",
                i,
                fonts::name(i),
                lay.pages.len(),
                rows,
                chars,
                glyphs,
                glyphs
            );
        }
        std::process::exit(0);
    }

    // 版式探针：`wereadCraft.exe --layout-probe`（离屏验证 字号/行距/边距 对分页的影响）
    if std::env::args().any(|a| a == "--layout-probe") {
        let ctx = egui::Context::default();
        fonts::init(&ctx, "");
        let para = "　　第一性原理要求回到版面本身：一页能放多少字、每行多少字，由屏宽、页边距、字号、行距共同决定。\
行距放大，同样高度里的行数减少；边距放大，每行字数减少；字号放大，行数与每行字数同时减少。\
因此版式参数必须进入分页缓存的键，任一参数变化都重建分页，同时按行比例保留当前阅读位置。";
        let mut sample = String::new();
        for _ in 0..8 {
            sample.push_str(para);
            sample.push('\n');
        }
        let dims = std::collections::HashMap::new();
        let win_w = 460.0f32;
        println!("[layout-probe] 窗宽 {} 文字区高 600 字号 18 字体 思源宋体", win_w);
        for &ls in &[1.50f32, session::LINE_SPACING_DEFAULT, 2.20] {
            for &mg in &[16.0f32, session::MARGIN_DEFAULT, 48.0] {
                let w = win_w - 2.0 * mg;
                let lay = reader_ui::build_page_layout(
                    &ctx, "", &sample, w, 600.0, 18.0, 1, &dims, 0, ls, mg,
                );
                println!(
                    "  行距 {:.2} 边距 {:>4.0} -> 文字宽 {:>5.1} / {} 页 / {} 行 / 当页首行 {} 字",
                    ls, mg, w, lay.pages.len(), lay.galley.rows.len(),
                    lay.galley.rows.first().map(|r| r.row.glyphs.len()).unwrap_or(0)
                );
            }
        }
        std::process::exit(0);
    }

    // 设置探针：`wereadCraft.exe --settings-probe`（打印实际读到的偏好，验证 serde 缺省与钳制）
    if std::env::args().any(|a| a == "--settings-probe") {
        let p = session::load_prefs();
        println!(
            "[settings-probe] font_size={} theme={} font={:?} line_spacing={} margin={}",
            p.font_size, p.theme, p.font, p.line_spacing, p.margin
        );
        std::process::exit(0);
    }

    // 偏好自检：`wereadCraft.exe --selftest-prefs`（写入→回读一致性；配 WEREAD_RS_DATA_DIR 用临时目录）
    if std::env::args().any(|a| a == "--selftest-prefs") {
        let p = session::Prefs {
            font_size: 20.0,
            theme: 2,
            font: "simkai".into(),
            line_spacing: 2.1,
            margin: 40.0,
        };
        if let Err(e) = session::save_prefs(&p) {
            eprintln!("[selftest-prefs] 保存失败: {}", e);
            std::process::exit(1);
        }
        let q = session::load_prefs();
        let ok = q.font_size == p.font_size
            && q.theme == p.theme
            && q.font == p.font
            && (q.line_spacing - p.line_spacing).abs() < 1e-6
            && (q.margin - p.margin).abs() < 1e-6;
        println!(
            "[selftest-prefs] 保存→回读 {} -> font_size={} theme={} font={} line_spacing={} margin={} ({})",
            if ok { "OK" } else { "不一致" },
            q.font_size, q.theme, q.font, q.line_spacing, q.margin,
            session::prefs_path().display()
        );
        std::process::exit(if ok { 0 } else { 1 });
    }

    // 窗口/任务栏图标：与 exe 内嵌图标同源（assets/icon.ico 由 scripts/gen_icon.py 生成）
    let window_icon = egui::IconData {
        rgba: include_bytes!("../assets/icon_64.rgba").to_vec(),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([460.0, 680.0])
            .with_min_inner_size([380.0, 560.0])
            .with_title("wereadCraft · 微信读书")
            .with_icon(window_icon),
        ..Default::default()
    };
    eframe::run_native(
        "wereadCraft",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

enum LoginEvent {
    QrReady(QrStart),
    Status(QrStatus),
    LoggedIn(Session),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Starting,
    Qr,
    Scanned,
    Expired,
    Declined,
    Error,
}

struct LoginUi {
    phase: Phase,
    qr_uuid: Option<String>,
    qr_tex: Option<egui::TextureHandle>,
    message: String,
}

enum ShelfState {
    None,
    Loading,
    Ready(Shelf),
    Error(String),
}

enum ReaderStatus {
    LoadingToc,
    LoadingChapter,
    Ready,
    Error(String),
}

struct ReaderState {
    book: BookItem,
    toc: Vec<Chapter>,
    current: Option<usize>,
    content: String,
    status: ReaderStatus,
    sync_msg: String,
    /// 菜单栏（目录/字号/主题/返回）是否展开
    controls: bool,
    layout: Option<PageLayout>,
    page: usize,
    pending_page: PendingPage,
    anim: Option<PageAnim>,
    /// 最近一次翻页/换章时间（进度上报防抖）
    last_turn: Instant,
    /// 待上报的章节内字符偏移
    pending_report: Option<i64>,
    /// 当前章阅读起始时间（用于上报 rt）
    chapter_started: Instant,
    /// 当前章插图纹理（url → texture）
    images: HashMap<String, egui::TextureHandle>,
    /// 当前章插图原始尺寸（url → (w,h)，分页算高用）
    image_dims: HashMap<String, (u32, u32)>,
    /// 下载/解码失败的插图 url
    image_failed: HashSet<String>,
    /// 换章完成后按当前页起始偏移上报一次（首次打开书不报，避免覆盖云端续读位置）
    report_after_load: bool,
}

enum ReaderEvent {
    Toc {
        book_id: String,
        result: Result<Vec<Chapter>, String>,
    },
    Chapter {
        book_id: String,
        uid: i64,
        result: Result<String, String>,
        synced: Result<(), String>,
        images: Vec<web::ImageData>,
        failed_images: Vec<String>,
    },
    Progress(Result<(), String>),
}

struct App {
    rt: tokio::runtime::Runtime,
    // 登录流程
    login_tx: Sender<(u64, LoginEvent)>,
    login_rx: Receiver<(u64, LoginEvent)>,
    login_gen: u64,
    login: LoginUi,
    // 书架
    shelf_tx: Sender<(u64, Result<Shelf, String>)>,
    shelf_rx: Receiver<(u64, Result<Shelf, String>)>,
    shelf_gen: u64,
    shelf: ShelfState,
    shelf_query: String,
    shelf_sort: ShelfSort,
    /// 本次书架请求是否为静默刷新（窗口重新聚焦时触发：不闪 Loading、失败保留旧列表）
    shelf_silent: bool,
    /// 上一帧窗口焦点状态（None=尚未采样，用于识别「失去焦点 → 重新聚焦」）
    last_focused: Option<bool>,
    // 书架封面（懒加载 + LRU 缓存）
    cover_tx: Sender<(String, Result<web::ImageData, String>)>,
    cover_rx: Receiver<(String, Result<web::ImageData, String>)>,
    covers: HashMap<String, egui::TextureHandle>,
    cover_order: VecDeque<String>,
    cover_pending: HashSet<String>,
    cover_failed: HashSet<String>,
    cover_sem: Arc<tokio::sync::Semaphore>,
    // 当前生效的 egui 配色对应主题（变了才 set_visuals）
    applied_theme: Option<ReaderTheme>,
    // 阅读器
    reader_tx: Sender<(u64, ReaderEvent)>,
    reader_rx: Receiver<(u64, ReaderEvent)>,
    reader_gen: u64,
    reader: Option<ReaderState>,
    font_size: f32,
    theme: ReaderTheme,
    /// 当前正文字体（`fonts::READING_FONTS` 下标）
    font: usize,
    /// 行距倍数 / 左右页边距（px）
    line_spacing: f32,
    margin: f32,
    // 会话
    session: Option<Session>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (login_tx, login_rx) = channel();
        let (shelf_tx, shelf_rx) = channel();
        let (reader_tx, reader_rx) = channel();
        let (cover_tx, cover_rx) = channel();
        let rt = tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败");
        let session = session::load();
        let prefs = session::load_prefs();
        let font = fonts::init(&cc.egui_ctx, &prefs.font);
        let line_spacing = prefs.line_spacing;
        let margin = prefs.margin;
        let mut app = App {
            rt,
            login_tx,
            login_rx,
            login_gen: 0,
            login: LoginUi {
                phase: Phase::Idle,
                qr_uuid: None,
                qr_tex: None,
                message: String::new(),
            },
            shelf_tx,
            shelf_rx,
            shelf_gen: 0,
            shelf: ShelfState::None,
            shelf_query: String::new(),
            shelf_sort: ShelfSort::Recent,
            shelf_silent: false,
            last_focused: None,
            cover_tx,
            cover_rx,
            covers: HashMap::new(),
            cover_order: VecDeque::new(),
            cover_pending: HashSet::new(),
            cover_failed: HashSet::new(),
            cover_sem: Arc::new(tokio::sync::Semaphore::new(6)),
            applied_theme: None,
            reader_tx,
            reader_rx,
            reader_gen: 0,
            reader: None,
            font_size: prefs.font_size,
            font,
            line_spacing,
            margin,
            theme: match prefs.theme {
                1 => ReaderTheme::Warm,
                2 => ReaderTheme::Green,
                3 => ReaderTheme::Dark,
                _ => ReaderTheme::Paper,
            },
            session,
        };
        if app.session.is_some() {
            let ctx = cc.egui_ctx.clone();
            app.reload_shelf(&ctx);
        }
        app
    }

    fn start_login(&mut self, ctx: &egui::Context) {
        self.login_gen += 1;
        let gen = self.login_gen;
        let tx = self.login_tx.clone();
        let ctx2 = ctx.clone();
        self.login = LoginUi {
            phase: Phase::Starting,
            qr_uuid: None,
            qr_tex: None,
            message: "正在获取二维码…".into(),
        };
        ctx.request_repaint();
        self.rt.spawn(async move {
            let send = move |ev: LoginEvent| {
                let _ = tx.send((gen, ev));
                ctx2.request_repaint();
            };
            let qr = match login::start().await {
                Ok(q) => q,
                Err(e) => {
                    send(LoginEvent::Failed(e));
                    return;
                }
            };
            send(LoginEvent::QrReady(qr.clone()));
            let mut last = None;
            loop {
                match login::poll(&qr.uuid, last).await {
                    Ok(p) => {
                        if p.last.is_some() {
                            last = p.last;
                        }
                        match p.status {
                            QrStatus::Waiting => {
                                tokio::time::sleep(Duration::from_millis(200)).await;
                            }
                            QrStatus::Scanned => {
                                send(LoginEvent::Status(QrStatus::Scanned));
                                tokio::time::sleep(Duration::from_millis(200)).await;
                            }
                            QrStatus::Confirmed => {
                                let code = p.wx_code.unwrap_or_default();
                                match login::exchange(&code).await {
                                    Ok(sess) => send(LoginEvent::LoggedIn(sess)),
                                    Err(e) => send(LoginEvent::Failed(e)),
                                }
                                return;
                            }
                            QrStatus::Expired => {
                                send(LoginEvent::Status(QrStatus::Expired));
                                return;
                            }
                            QrStatus::Declined => {
                                send(LoginEvent::Status(QrStatus::Declined));
                                return;
                            }
                        }
                    }
                    Err(e) => {
                        send(LoginEvent::Failed(e));
                        return;
                    }
                }
            }
        });
    }


    fn persist_prefs(&self) {
        let prefs = session::Prefs {
            font_size: self.font_size,
            theme: self.theme as u8,
            font: fonts::id(self.font).to_string(),
            line_spacing: self.line_spacing,
            margin: self.margin,
        };
        if let Err(e) = session::save_prefs(&prefs) {
            eprintln!("[prefs] 保存失败: {}", e);
        }
    }

    fn open_book(&mut self, ctx: &egui::Context, book: BookItem) {
        let Some(sess) = self.session.clone() else {
            return;
        };
        self.reader_gen += 1;
        let gen = self.reader_gen;
        let tx = self.reader_tx.clone();
        let ctx2 = ctx.clone();
        let book_id = book.book_id.clone();
        let now = Instant::now();
        self.reader = Some(ReaderState {
            book,
            toc: Vec::new(),
            current: None,
            content: String::new(),
            status: ReaderStatus::LoadingToc,
            sync_msg: String::new(),
            // 开发用：WEREAD_RS_AUTO_MENU=1 启动即展开阅读菜单（截图核对设置面板用）
            controls: std::env::var("WEREAD_RS_AUTO_MENU").is_ok(),
            layout: None,
            page: 0,
            pending_page: PendingPage::Start,
            anim: None,
            last_turn: now,
            pending_report: None,
            chapter_started: now,
            images: HashMap::new(),
            image_dims: HashMap::new(),
            image_failed: HashSet::new(),
            report_after_load: false,
        });
        ctx.request_repaint();
        self.rt.spawn(async move {
            let result = api::fetch_toc(&sess, &book_id).await;
            let _ = tx.send((gen, ReaderEvent::Toc { book_id, result }));
            ctx2.request_repaint();
        });
    }

    fn load_chapter(&mut self, ctx: &egui::Context, idx: usize, target: PendingPage) {
        let Some(sess) = self.session.clone() else {
            return;
        };
        let Some(r) = &mut self.reader else {
            return;
        };
        let Some(ch) = r.toc.get(idx).cloned() else {
            return;
        };
        let book_id = r.book.book_id.clone();
        r.current = Some(idx);
        r.content.clear();
        r.status = ReaderStatus::LoadingChapter;
        r.layout = None;
        r.page = 0;
        r.pending_page = target;
        r.anim = None;
        r.pending_report = None;
        r.sync_msg = String::new();
        r.chapter_started = Instant::now();
        r.last_turn = Instant::now();
        self.reader_gen += 1;
        let gen = self.reader_gen;
        let tx = self.reader_tx.clone();
        let ctx2 = ctx.clone();
        ctx.request_repaint();
        self.rt.spawn(async move {
            // 章节正文走进程内缓存（网页会话 / psvts / 章节 HTML 三级缓存，第二遍打开即时）
            let mut images: Vec<web::ImageData> = Vec::new();
            let mut failed_images: Vec<String> = Vec::new();
            let text_res = match web::chapter_html_cached(&sess, &book_id, ch.uid).await {
                Ok(html) => {
                    let content = web::html_to_content(&html);
                    // 收集插图直链（按出现顺序去重），逐张下载解码
                    let mut urls: Vec<String> = Vec::new();
                    for line in content.lines() {
                        if let Some(u) = line.strip_prefix('\u{FFFC}') {
                            let u = u.trim();
                            if !u.is_empty() && !urls.iter().any(|x| x == u) {
                                urls.push(u.to_string());
                            }
                        }
                    }
                    for u in urls {
                        match web::download_image(&u).await {
                            Ok(img) => images.push(img),
                            Err(e) => {
                                eprintln!("[image] {} 失败: {}", u, e);
                                failed_images.push(u);
                            }
                        }
                    }
                    Ok(content)
                }
                Err(e) => Err(e),
            };
            // 章节加载本身不上报进度（首次打开书不应把云端续读位置改成章起点）；
            // 仅在翻页/换章后由 pending_report 防抖上报。
            let synced: Result<(), String> = Ok(());
            let _ = tx.send((
                gen,
                ReaderEvent::Chapter {
                    book_id,
                    uid: ch.uid,
                    result: text_res,
                    synced,
                    images,
                    failed_images,
                },
            ));
            ctx2.request_repaint();
        });
    }

    fn reload_shelf(&mut self, ctx: &egui::Context) {
        self.reload_shelf_ex(ctx, false);
    }

    /// silent=true：保留当前书架画面（不切 Loading），失败不覆盖已有列表。
    fn reload_shelf_ex(&mut self, ctx: &egui::Context, silent: bool) {
        let Some(sess) = self.session.clone() else {
            return;
        };
        self.shelf_gen += 1;
        let gen = self.shelf_gen;
        let tx = self.shelf_tx.clone();
        let ctx2 = ctx.clone();
        self.shelf_silent = silent;
        if !silent {
            self.shelf = ShelfState::Loading;
        }
        ctx.request_repaint();
        self.rt.spawn(async move {
            let result = api::fetch_shelf(&sess).await;
            let _ = tx.send((gen, result));
            ctx2.request_repaint();
        });
    }

    fn logout(&mut self) {
        let _ = session::clear();
        self.session = None;
        self.shelf = ShelfState::None;
        self.shelf_gen += 1; // 让在途书架结果作废
        self.reader = None;
        self.reader_gen += 1;
        self.login = LoginUi {
            phase: Phase::Idle,
            qr_uuid: None,
            qr_tex: None,
            message: String::new(),
        };
    }

    /// 会话失效（HTTP 401 / 登录超时等）时：清空会话并回到扫码登录页，附一句提示。
    fn expire_session(&mut self, hint: &str) {
        let _ = session::clear();
        self.session = None;
        self.shelf = ShelfState::None;
        self.shelf_gen += 1;
        self.reader = None;
        self.reader_gen += 1;
        self.login = LoginUi {
            phase: Phase::Idle,
            qr_uuid: None,
            qr_tex: None,
            message: hint.to_string(),
        };
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        let mut logged_in = false;
        while let Ok((gen, ev)) = self.login_rx.try_recv() {
            if gen != self.login_gen {
                continue;
            }
            match ev {
                LoginEvent::QrReady(qr) => {
                    self.login.qr_uuid = Some(qr.uuid);
                    self.login.phase = Phase::Qr;
                    self.login.message = "请用微信「扫一扫」扫描下方二维码".into();
                    match qr_texture(ctx, &qr.qr_content) {
                        Ok(tex) => self.login.qr_tex = Some(tex),
                        Err(e) => {
                            self.login.phase = Phase::Error;
                            self.login.message = format!("生成二维码失败: {}", e);
                        }
                    }
                }
                LoginEvent::Status(QrStatus::Scanned) => {
                    self.login.phase = Phase::Scanned;
                    self.login.message = "已扫码，请在手机上点「确认登录」".into();
                }
                LoginEvent::Status(QrStatus::Expired) => {
                    self.login.phase = Phase::Expired;
                    self.login.qr_tex = None;
                    self.login.message = "二维码已过期，请重新获取".into();
                }
                LoginEvent::Status(QrStatus::Declined) => {
                    self.login.phase = Phase::Declined;
                    self.login.qr_tex = None;
                    self.login.message = "已取消授权，请重新扫码".into();
                }
                LoginEvent::LoggedIn(sess) => {
                    self.login = LoginUi {
                        phase: Phase::Idle,
                        qr_uuid: None,
                        qr_tex: None,
                        message: String::new(),
                    };
                    self.session = Some(sess);
                    logged_in = true;
                }
                LoginEvent::Failed(e) => {
                    self.login.phase = Phase::Error;
                    self.login.qr_tex = None;
                    self.login.message = e;
                    eprintln!("[login] 失败: {}", self.login.message);
                }
                LoginEvent::Status(_) => {}
            }
        }
        if logged_in {
            self.reload_shelf(ctx);
        }

        while let Ok((gen, result)) = self.shelf_rx.try_recv() {
            if gen != self.shelf_gen || self.session.is_none() {
                continue;
            }
            match result {
                Ok(shelf) => {
                    let auto = std::env::var("WEREAD_RS_AUTO_OPEN").ok();
                    let auto_book = auto.and_then(|id| {
                        shelf.books.iter().find(|b| b.book_id == id.trim()).cloned()
                    });
                    self.shelf = ShelfState::Ready(shelf);
                    if let Some(book) = auto_book {
                        if self.reader.is_none() {
                            self.open_book(ctx, book);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("[shelf] 失败: {}", e);
                    if is_auth_error(&e) {
                        self.expire_session("登录已过期，请重新扫码登录");
                    } else if !(self.shelf_silent && matches!(self.shelf, ShelfState::Ready(_))) {
                        self.shelf = ShelfState::Error(e);
                    }
                }
            }
        }

        let mut expire_after: Option<String> = None;
        while let Ok((gen, ev)) = self.reader_rx.try_recv() {
            if gen != self.reader_gen {
                continue;
            }
            match ev {
                ReaderEvent::Toc { book_id, result } => {
                    let mut to_open: Option<usize> = None;
                    if let Some(r) = &mut self.reader {
                        if r.book.book_id != book_id {
                            continue;
                        }
                        match result {
                            Ok(toc) => {
                                if toc.is_empty() {
                                    r.toc = toc;
                                    r.status = ReaderStatus::Error("目录为空".into());
                                } else {
                                    let auto_ch = std::env::var("WEREAD_RS_AUTO_CHAPTER")
                                        .ok()
                                        .and_then(|v| v.trim().parse::<i64>().ok());
                                    let want = auto_ch.or(r.book.last_chapter_uid);
                                    let idx = toc
                                        .iter()
                                        .position(|c| Some(c.uid) == want)
                                        .unwrap_or_else(|| {
                                            if toc
                                                .first()
                                                .map(|c| c.title.contains("封面"))
                                                .unwrap_or(false)
                                                && toc.len() > 1
                                            {
                                                1
                                            } else {
                                                0
                                            }
                                        });
                                    r.toc = toc;
                                    to_open = Some(idx);
                                }
                            }
                            Err(e) => {
                                eprintln!("[toc] 失败: {}", e);
                                r.status = ReaderStatus::Error(e);
                            }
                        }
                    }
                    if let Some(idx) = to_open {
                        self.load_chapter(ctx, idx, PendingPage::Start);
                    }
                }
                ReaderEvent::Chapter {
                    book_id,
                    uid,
                    result,
                    synced,
                    images,
                    failed_images,
                } => {
                    if let Some(r) = &mut self.reader {
                        if r.book.book_id != book_id {
                            continue;
                        }
                        let cur_uid = r.current.and_then(|i| i_toc_uid(&r.toc, i));
                        if cur_uid != Some(uid) {
                            continue;
                        }
                        match result {
                            Ok(text) => {
                                // 插图纹理：解码好的转 egui 纹理，失败的记入集合
                                r.images.clear();
                                r.image_dims.clear();
                                r.image_failed.clear();
                                for img in images {
                                    r.image_dims.insert(img.url.clone(), (img.width, img.height));
                                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                                        [img.width as usize, img.height as usize],
                                        &img.rgba,
                                    );
                                    let tex = ctx.load_texture(
                                        format!("img:{}", img.url),
                                        ci,
                                        egui::TextureOptions::LINEAR,
                                    );
                                    r.images.insert(img.url, tex);
                                }
                                for u in failed_images {
                                    r.image_failed.insert(u);
                                }
                                r.content = text;
                                r.status = ReaderStatus::Ready;
                                r.layout = None;
                                // 预取下一章正文入缓存（跨章翻页零等待）
                                if let Some(cur) = r.current {
                                    if let Some(next) = r.toc.get(cur + 1).cloned() {
                                        if let Some(sess) = self.session.clone() {
                                            let bid = r.book.book_id.clone();
                                            self.rt.spawn(async move {
                                                let _ = web::chapter_html_cached(&sess, &bid, next.uid).await;
                                            });
                                        }
                                    }
                                }
                                r.sync_msg = match &synced {
                                    Ok(()) => String::new(),
                                    Err(e) => {
                                        eprintln!("[progress] 上报失败: {}", e);
                                        format!("进度同步失败：{}", e)
                                    }
                                };
                            }
                            Err(e) => {
                                eprintln!("[chapter] 失败: {}", e);
                                if is_auth_error(&e) {
                                    expire_after = Some(e);
                                } else {
                                    r.status = ReaderStatus::Error(e);
                                }
                            }
                        }
                    }
                }
                ReaderEvent::Progress(res) => {
                    if let Some(r) = &mut self.reader {
                        r.sync_msg = match res {
                            Ok(()) => "进度已同步".to_string(),
                            Err(e) => {
                                eprintln!("[progress] 上报失败: {}", e);
                                format!("进度同步失败：{}", e)
                            }
                        };
                    }
                }
            }
        }

        if expire_after.is_some() {
            self.expire_session("登录已过期，请重新扫码登录");
        }

        // 书架封面下载完成 → 建纹理并入缓存（LRU 90 张）
        while let Ok((url, res)) = self.cover_rx.try_recv() {
            self.cover_pending.remove(&url);
            match res {
                Ok(img) => {
                    let ci = egui::ColorImage::from_rgba_unmultiplied(
                        [img.width as usize, img.height as usize],
                        &img.rgba,
                    );
                    let tex = ctx.load_texture(
                        format!("cover:{}", url),
                        ci,
                        egui::TextureOptions::LINEAR,
                    );
                    if self.covers.insert(url.clone(), tex).is_none() {
                        self.cover_order.push_back(url);
                        while self.cover_order.len() > 90 {
                            if let Some(old) = self.cover_order.pop_front() {
                                self.covers.remove(&old);
                            }
                        }
                    }
                }
                Err(e) => {
                    eprintln!("[cover] {} 失败: {}", url, e);
                    self.cover_failed.insert(url);
                }
            }
        }
    }

    /// 请求下载一张封面（并发 6；已在缓存/在途/失败的不重复请求）。
    fn ensure_cover(&mut self, ctx: &egui::Context, url: &str) {
        if url.is_empty()
            || self.covers.contains_key(url)
            || self.cover_failed.contains(url)
            || self.cover_pending.contains(url)
        {
            return;
        }
        self.cover_pending.insert(url.to_string());
        let tx = self.cover_tx.clone();
        let sem = self.cover_sem.clone();
        let url2 = url.to_string();
        let ctx2 = ctx.clone();
        self.rt.spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            let res = web::download_image(&url2).await;
            let _ = tx.send((url2, res));
            ctx2.request_repaint();
        });
    }

    fn ui_login(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.vertical_centered(|ui| {
            ui.add_space(20.0);
            ui.heading(egui::RichText::new("wereadCraft").size(30.0).strong());
            ui.label(
                egui::RichText::new("微信读书 · 原生 Rust 桌面端")
                    .size(14.0)
                    .weak(),
            );
            ui.add_space(16.0);
            ui.separator();
            ui.add_space(16.0);

            match self.login.phase {
                Phase::Idle => {
                    if self.login.message.is_empty() {
                        ui.label("使用微信扫码登录，令牌只保存在本机。");
                    } else {
                        ui.label(
                            egui::RichText::new(&self.login.message)
                                .size(15.0)
                                .color(egui::Color32::from_rgb(196, 120, 60)),
                        );
                    }
                    ui.add_space(16.0);
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("微信扫码登录").size(18.0),
                            )
                            .min_size(egui::vec2(200.0, 44.0)),
                        )
                        .clicked()
                    {
                        self.start_login(ctx);
                    }
                }
                Phase::Starting => {
                    ui.spinner();
                    ui.add_space(8.0);
                    ui.label("正在获取二维码…");
                }
                Phase::Qr | Phase::Scanned => {
                    ui.label(
                        egui::RichText::new(&self.login.message)
                            .size(15.0)
                            .strong(),
                    );
                    ui.add_space(12.0);
                    if let Some(tex) = &self.login.qr_tex {
                        // 白底卡片保证深色主题下也可扫
                        egui::Frame::new()
                            .fill(egui::Color32::WHITE)
                            .inner_margin(10)
                            .corner_radius(8)
                            .show(ui, |ui| {
                                let sz = tex.resolution_vec2();
                                ui.add(egui::Image::new((tex.id(), sz)));
                            });
                    }
                    ui.add_space(12.0);
                    if self.login.phase == Phase::Scanned {
                        ui.label(
                            egui::RichText::new("等待手机确认…")
                                .color(egui::Color32::from_rgb(46, 160, 67)),
                        );
                        ui.add_space(8.0);
                    }
                    if let Some(uuid) = &self.login.qr_uuid {
                        ui.label(
                            egui::RichText::new(format!("二维码 ID：{}", uuid))
                                .size(11.0)
                                .weak(),
                        );
                    }
                    ui.add_space(6.0);
                    if ui.button("刷新二维码").clicked() {
                        self.start_login(ctx);
                    }
                }
                Phase::Expired | Phase::Declined => {
                    ui.label(egui::RichText::new(&self.login.message).size(16.0));
                    ui.add_space(16.0);
                    if ui.button("重新获取二维码").clicked() {
                        self.start_login(ctx);
                    }
                }
                Phase::Error => {
                    ui.colored_label(
                        egui::Color32::from_rgb(214, 72, 72),
                        egui::RichText::new(&self.login.message).size(15.0),
                    );
                    ui.add_space(16.0);
                    if ui.button("重试").clicked() {
                        self.start_login(ctx);
                    }
                }
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.applied_theme != Some(self.theme) {
            reader_ui::apply_visuals(&ctx, self.theme);
            self.applied_theme = Some(self.theme);
        }
        self.poll_events(&ctx);
        self.maybe_report_progress(&ctx);
        // 窗口重新获得焦点（从其它应用切回来）→ 静默刷新书架，同步手机/网页端新加的书
        let focused = ctx.input(|i| i.focused);
        if let Some(prev) = self.last_focused {
            if focused && !prev && self.reader.is_none() && self.session.is_some() {
                self.reload_shelf_ex(&ctx, true);
            }
        }
        self.last_focused = Some(focused);

        if self.reader.is_some() {
            // 阅读页：无内边距，整窗自绘（页边距由阅读器自己控制）
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(self.theme.bg()))
                .show(ui, |ui| {
                    self.ui_reader(ui, &ctx);
                });
        } else {
            // 书架 / 登录页：跟随主题配色，留出统一的页边距
            let margin = if self.session.is_some() {
                egui::Margin::symmetric(18, 14)
            } else {
                egui::Margin::same(18)
            };
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(self.theme.bg()).inner_margin(margin))
                .show(ui, |ui| {
                    if self.session.is_some() {
                        self.ui_shelf(ui, &ctx);
                    } else {
                        self.ui_login(ui, &ctx);
                    }
                });
        }
    }
}

fn i_toc_uid(toc: &[Chapter], i: usize) -> Option<i64> {
    toc.get(i).map(|c| c.uid)
}

/// 判断错误文本是否属于「会话失效」类（HTTP 401 / -2012 登录超时等）。
fn is_auth_error(e: &str) -> bool {
    e.contains("401") || e.contains("会话已失效") || e.contains("登录超时") || e.contains("-2012")
}

fn truncate_title(t: &str, n: usize) -> String {
    if t.chars().count() <= n {
        t.to_string()
    } else {
        format!("{}…", t.chars().take(n).collect::<String>())
    }
}

/// 把二维码内容渲染为 egui 纹理（黑白方块图，带 2 模块静区）。
fn qr_texture(ctx: &egui::Context, content: &str) -> Result<egui::TextureHandle, String> {
    let code = qrcode::QrCode::new(content.as_bytes()).map_err(|e| e.to_string())?;
    let w = code.width();
    let colors = code.to_colors();
    let quiet = 2usize;
    let scale = (280 / (w + quiet * 2)).max(3);
    let side = (w + quiet * 2) * scale;
    let mut rgba = vec![255u8; side * side * 4];
    for y in 0..w {
        for x in 0..w {
            if colors[y * w + x] == qrcode::types::Color::Dark {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = (x + quiet) * scale + dx;
                        let py = (y + quiet) * scale + dy;
                        let i = (py * side + px) * 4;
                        rgba[i] = 0;
                        rgba[i + 1] = 0;
                        rgba[i + 2] = 0;
                        rgba[i + 3] = 255;
                    }
                }
            }
        }
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([side, side], &rgba);
    Ok(ctx.load_texture("qr", img, egui::TextureOptions::NEAREST))
}
