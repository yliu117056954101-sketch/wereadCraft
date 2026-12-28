//! weread-rs：纯原生 Rust 的微信读书 Windows 桌面客户端（egui/eframe）。
//!
//! - M1：扫码登录（本地生成二维码 → 轮询 → 换令牌并保存会话）
//! - M2：书架列表（`/shelf/sync`）

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod login;
mod session;
mod web;

use api::{BookItem, Chapter, Shelf};
use eframe::egui;
use login::{QrStatus, QrStart};
use session::Session;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

fn main() -> eframe::Result<()> {
    // 会话存取自检：`weread-rs.exe --selftest-session`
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

    // 只读协议探针：`weread-rs.exe --probe`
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

    // 书架探针：`weread-rs.exe --shelf-probe`（只读，打印书架摘要）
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


    // 章节探针：`weread-rs.exe --chapter-probe <bookId> <chapterUid>`
    if let Some(pos) = std::env::args().position(|a| a == "--chapter-probe") {
        let args: Vec<String> = std::env::args().collect();
        let Some(book_id) = args.get(pos + 1).cloned() else {
            eprintln!("用法: weread-rs.exe --chapter-probe <bookId> <chapterUid>");
            std::process::exit(2);
        };
        let Some(chapter_uid) = args.get(pos + 2).and_then(|s| s.parse::<i64>().ok()) else {
            eprintln!("用法: weread-rs.exe --chapter-probe <bookId> <chapterUid>");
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
            let text = web::html_to_text(&html);
            println!(
                "[chapter-probe] html {} 字节 / 正文 {} 字，前 300 字：\n{}",
                html.len(),
                text.chars().count(),
                text.chars().take(300).collect::<String>()
            );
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

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([460.0, 680.0])
            .with_min_inner_size([380.0, 560.0])
            .with_title("weread-rs · 微信读书"),
        ..Default::default()
    };
    eframe::run_native(
        "weread-rs",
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
    scroll_reset: bool,
    sync_msg: String,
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
    },
}

enum ReaderAction {
    None,
    Back,
    Goto(usize),
    Retry,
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
    selected: Option<BookItem>,
    // 阅读器
    reader_tx: Sender<(u64, ReaderEvent)>,
    reader_rx: Receiver<(u64, ReaderEvent)>,
    reader_gen: u64,
    reader: Option<ReaderState>,
    // 会话
    session: Option<Session>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_cjk_fonts(&cc.egui_ctx);
        let (login_tx, login_rx) = channel();
        let (shelf_tx, shelf_rx) = channel();
        let (reader_tx, reader_rx) = channel();
        let rt = tokio::runtime::Runtime::new().expect("创建 tokio 运行时失败");
        let session = session::load();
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
            selected: None,
            reader_tx,
            reader_rx,
            reader_gen: 0,
            reader: None,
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


    fn open_book(&mut self, ctx: &egui::Context, book: BookItem) {
        let Some(sess) = self.session.clone() else {
            return;
        };
        self.reader_gen += 1;
        let gen = self.reader_gen;
        let tx = self.reader_tx.clone();
        let ctx2 = ctx.clone();
        let book_id = book.book_id.clone();
        self.reader = Some(ReaderState {
            book,
            toc: Vec::new(),
            current: None,
            content: String::new(),
            status: ReaderStatus::LoadingToc,
            scroll_reset: false,
            sync_msg: String::new(),
        });
        ctx.request_repaint();
        self.rt.spawn(async move {
            let result = api::fetch_toc(&sess, &book_id).await;
            let _ = tx.send((gen, ReaderEvent::Toc { book_id, result }));
            ctx2.request_repaint();
        });
    }

    fn load_chapter(&mut self, ctx: &egui::Context, idx: usize) {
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
        let percent = r.book.progress;
        r.current = Some(idx);
        r.content.clear();
        r.status = ReaderStatus::LoadingChapter;
        r.scroll_reset = true;
        r.sync_msg = String::new();
        self.reader_gen += 1;
        let gen = self.reader_gen;
        let tx = self.reader_tx.clone();
        let ctx2 = ctx.clone();
        ctx.request_repaint();
        self.rt.spawn(async move {
            let ws_res = web::WebSession::init(&sess).await;
            let (result, synced): (Result<String, String>, Result<(), String>) = match ws_res {
                Ok(ws) => {
                    let text = match ws.fetch_chapter_html(&book_id, ch.uid).await {
                        Ok(html) => Ok(web::html_to_text(&html)),
                        Err(e) => Err(e),
                    };
                    // 正文取成功后上报进度（章节起点，进度沿用书架值）
                    let synced = if text.is_ok() {
                        ws.report_read(&book_id, ch.uid, ch.idx, 0, percent, 1).await
                    } else {
                        Ok(())
                    };
                    (text, synced)
                }
                Err(e) => (Err(e), Ok(())),
            };
            let _ = tx.send((
                gen,
                ReaderEvent::Chapter {
                    book_id,
                    uid: ch.uid,
                    result,
                    synced,
                },
            ));
            ctx2.request_repaint();
        });
    }

    fn reload_shelf(&mut self, ctx: &egui::Context) {
        let Some(sess) = self.session.clone() else {
            return;
        };
        self.shelf_gen += 1;
        let gen = self.shelf_gen;
        let tx = self.shelf_tx.clone();
        let ctx2 = ctx.clone();
        self.shelf = ShelfState::Loading;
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
        self.selected = None;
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
                    self.shelf = ShelfState::Error(e);
                }
            }
        }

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
                                    let want = r.book.last_chapter_uid;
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
                        self.load_chapter(ctx, idx);
                    }
                }
                ReaderEvent::Chapter {
                    book_id,
                    uid,
                    result,
                    synced,
                } => {
                    if let Some(r) = &mut self.reader {
                        if r.book.book_id != book_id {
                            continue;
                        }
                        let cur_uid = r.current.and_then(|i| r.toc.get(i)).map(|c| c.uid);
                        if cur_uid != Some(uid) {
                            continue;
                        }
                        match result {
                            Ok(text) => {
                                r.content = text;
                                r.status = ReaderStatus::Ready;
                                r.scroll_reset = true;
                                r.sync_msg = match &synced {
                                    Ok(()) => "进度已同步".to_string(),
                                    Err(e) => {
                                        eprintln!("[progress] 上报失败: {}", e);
                                        format!("进度同步失败：{}", e)
                                    }
                                };
                            }
                            Err(e) => {
                                eprintln!("[chapter] 失败: {}", e);
                                r.status = ReaderStatus::Error(e);
                            }
                        }
                    }
                }
            }
        }
    }

    fn ui_shelf(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.heading(egui::RichText::new("我的书架").size(22.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("退出登录").clicked() {
                    self.logout();
                }
                if ui.button("刷新").clicked() {
                    self.reload_shelf(ctx);
                }
            });
        });
        if let Some(sess) = &self.session {
            ui.label(
                egui::RichText::new(format!("账号 vid：{}", sess.vid))
                    .size(12.0)
                    .weak(),
            );
        }
        ui.separator();

        match &self.shelf {
            ShelfState::None | ShelfState::Loading => {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.label("正在加载书架…");
                });
            }
            ShelfState::Error(e) => {
                ui.add_space(20.0);
                ui.colored_label(egui::Color32::from_rgb(214, 72, 72), e.clone());
                ui.add_space(8.0);
                if ui.button("重试").clicked() {
                    self.reload_shelf(ctx);
                }
            }
            ShelfState::Ready(shelf) => {
                ui.label(
                    egui::RichText::new(format!(
                        "共 {} 本（接口 bookCount={}）",
                        shelf.books.len(),
                        shelf.book_count
                    ))
                    .size(12.0)
                    .weak(),
                );
                ui.add_space(4.0);
                let mut clicked: Option<BookItem> = None;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for b in &shelf.books {
                            let is_sel = self
                                .selected
                                .as_ref()
                                .is_some_and(|s| s.book_id == b.book_id);
                            let text = format!(
                                "{}　·　{}　·　{}",
                                b.title,
                                if b.author.is_empty() { "佚名" } else { &b.author },
                                if b.finished {
                                    "已读完".to_string()
                                } else if b.progress > 0 {
                                    format!("已读 {}%", b.progress)
                                } else {
                                    "未读".to_string()
                                }
                            );
                            if ui.selectable_label(is_sel, text).clicked() {
                                clicked = Some(b.clone());
                            }
                        }
                    });
                if let Some(b) = clicked {
                    self.selected = Some(b);
                }
                if let Some(s) = self.selected.clone() {
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!(
                            "已选：《{}》 {}｜进度 {}%｜bookId {}",
                            s.title,
                            if s.author.is_empty() { "佚名" } else { &s.author },
                            s.progress,
                            s.book_id
                        ))
                        .size(13.0),
                    );
                    ui.add_space(4.0);
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("开始阅读 / 继续阅读").size(15.0))
                                .min_size(egui::vec2(200.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.open_book(ctx, s);
                    }
                }
            }
        }
    }


    fn ui_reader(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut action = ReaderAction::None;
        if let Some(r) = &self.reader {
            ui.horizontal(|ui| {
                if ui.button("← 书架").clicked() {
                    action = ReaderAction::Back;
                }
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(&r.book.title).strong().size(16.0))
                        .truncate(),
                );
            });
            ui.separator();
            ui.horizontal(|ui| {
                let cur_title = r
                    .current
                    .and_then(|i| r.toc.get(i))
                    .map(|c| c.title.clone())
                    .unwrap_or_else(|| "（加载中）".to_string());
                egui::ComboBox::from_id_salt("toc_combo")
                    .width(230.0)
                    .selected_text(format!("目录：{}", cur_title))
                    .show_ui(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                if r.toc.is_empty() {
                                    ui.label("目录为空或加载中…");
                                }
                                for (i, c) in r.toc.iter().enumerate() {
                                    let indent = "  ".repeat((c.level.saturating_sub(1)).clamp(0, 3) as usize);
                                    let label = format!("{}{}", indent, c.title);
                                    if ui
                                        .selectable_label(Some(i) == r.current, label)
                                        .clicked()
                                    {
                                        action = ReaderAction::Goto(i);
                                    }
                                }
                            });
                    });
                if let Some(cur) = r.current {
                    ui.label(
                        egui::RichText::new(format!("{}/{}", cur + 1, r.toc.len()))
                            .size(12.0)
                            .weak(),
                    );
                }
                if !r.sync_msg.is_empty() {
                    let color = if r.sync_msg.starts_with("进度已同步") {
                        egui::Color32::from_rgb(46, 160, 67)
                    } else {
                        egui::Color32::from_rgb(214, 72, 72)
                    };
                    ui.label(egui::RichText::new(&r.sync_msg).size(11.0).color(color));
                }
            });
            ui.horizontal(|ui| {
                let can_prev = r.current.is_some_and(|i| i > 0);
                let can_next = r
                    .current
                    .is_some_and(|i| i + 1 < r.toc.len());
                if ui.add_enabled(can_prev, egui::Button::new("上一章")).clicked() {
                    if let Some(i) = r.current {
                        action = ReaderAction::Goto(i - 1);
                    }
                }
                if ui.add_enabled(can_next, egui::Button::new("下一章")).clicked() {
                    if let Some(i) = r.current {
                        action = ReaderAction::Goto(i + 1);
                    }
                }
                if matches!(r.status, ReaderStatus::Error(_)) && ui.button("重试").clicked() {
                    action = ReaderAction::Retry;
                }
            });
            ui.separator();
            let mut sa = egui::ScrollArea::vertical()
                .id_salt("reader_scroll")
                .auto_shrink([false, false]);
            if r.scroll_reset {
                sa = sa.vertical_scroll_offset(0.0);
            }
            sa.show(ui, |ui| match &r.status {
                ReaderStatus::LoadingToc => {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.spinner();
                        ui.label("正在加载目录…");
                    });
                }
                ReaderStatus::LoadingChapter => {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.spinner();
                        ui.label("正在加载正文…");
                    });
                }
                ReaderStatus::Error(e) => {
                    ui.add_space(16.0);
                    ui.colored_label(egui::Color32::from_rgb(214, 72, 72), e.clone());
                }
                ReaderStatus::Ready => {
                    if let Some(i) = r.current {
                        if let Some(c) = r.toc.get(i) {
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(&c.title)
                                    .size(20.0)
                                    .strong(),
                            );
                            ui.add_space(10.0);
                        }
                    }
                    for line in r.content.lines() {
                        if line.trim().is_empty() {
                            continue;
                        }
                        ui.add(egui::Label::new(egui::RichText::new(line).size(16.0)));
                        ui.add_space(6.0);
                    }
                    ui.add_space(30.0);
                }
            });
        }
        if let Some(r) = &mut self.reader {
            if r.scroll_reset && matches!(r.status, ReaderStatus::Ready) {
                r.scroll_reset = false;
            }
        }
        match action {
            ReaderAction::None => {}
            ReaderAction::Back => {
                self.reader = None;
                self.reader_gen += 1;
                self.reload_shelf(ctx);
            }
            ReaderAction::Goto(i) => self.load_chapter(ctx, i),
            ReaderAction::Retry => {
                let retry: Option<(bool, usize, BookItem)> = self.reader.as_ref().map(|r| {
                    (r.toc.is_empty(), r.current.unwrap_or(0), r.book.clone())
                });
                match retry {
                    Some((true, _, book)) => self.open_book(ctx, book),
                    Some((false, i, _)) => self.load_chapter(ctx, i),
                    None => {}
                }
            }
        }
    }

    fn ui_login(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.vertical_centered(|ui| {
            ui.add_space(20.0);
            ui.heading(egui::RichText::new("weread-rs").size(30.0).strong());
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
                    ui.label("使用微信扫码登录，令牌只保存在本机。");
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
        self.poll_events(&ctx);

        egui::CentralPanel::default().show(ui, |ui| {
            if self.session.is_some() && self.reader.is_some() {
                self.ui_reader(ui, &ctx);
            } else if self.session.is_some() {
                self.ui_shelf(ui, &ctx);
            } else {
                self.ui_login(ui, &ctx);
            }
        });
    }
}

/// 加载 Windows 自带中文字体（egui 默认字体不含 CJK）。
fn setup_cjk_fonts(ctx: &egui::Context) {
    let candidates = [
        r"C:/Windows/Fonts/msyh.ttc",
        r"C:/Windows/Fonts/simhei.ttf",
        r"C:/Windows/Fonts/Deng.ttf",
        r"C:/Windows/Fonts/simsun.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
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
            ctx.set_fonts(fonts);
            return;
        }
    }
    eprintln!("[font] 未找到 Windows 中文字体，界面中文可能显示为方块");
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
