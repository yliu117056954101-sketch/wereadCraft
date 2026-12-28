//! 书架页：封面封面网格 + 「最近在读」卡片 + 搜索/排序 + 封面懒加载。
//!
//! 第一性原理：书架 = 书的集合，读者先认出「封面」，再看「书名 / 作者 / 读了多少」。
//! 所以版面以封面（2:3 比例）为视觉锚点，文字只留三行（书名、作者、进度），
//! 进度用细条 + 百分比同时表达；封面只在滚动可见时按需下载（LRU 缓存），
//! 未下载完先画带书名首字的色块，避免空白抖动。

use super::*;
use eframe::egui;

/// 书架排序方式。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShelfSort {
    Recent,
    Progress,
    Title,
}

impl ShelfSort {
    pub fn name(self) -> &'static str {
        match self {
            ShelfSort::Recent => "最近阅读",
            ShelfSort::Progress => "阅读进度",
            ShelfSort::Title => "书名",
        }
    }
}

const COVER_GAP: f32 = 14.0;
const COVER_RATIO: f32 = 1.42; // 封面高 / 宽
const CARD_TEXT_H: f32 = 58.0; // 封面下方三行文字的高度

/// 无封面纹理时的占位色板（按书名哈希取色）。
const PLACEHOLDER_PALETTE: [(u8, u8, u8); 6] = [
    (0x8a, 0x6d, 0x5c),
    (0x5f, 0x7d, 0x6c),
    (0x5c, 0x6f, 0x8a),
    (0x8a, 0x7a, 0x5c),
    (0x7a, 0x5c, 0x6d),
    (0x4f, 0x77, 0x80),
];

fn placeholder_color(title: &str, dark: bool) -> egui::Color32 {
    let mut h: u32 = 2166136261;
    for b in title.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    let (r, g, b) = PLACEHOLDER_PALETTE[h as usize % PLACEHOLDER_PALETTE.len()];
    if dark {
        egui::Color32::from_rgb(r / 3 + 30, g / 3 + 32, b / 3 + 36)
    } else {
        egui::Color32::from_rgb(r, g, b)
    }
}

/// 画一本书的封面：有纹理就贴图，否则画带书名首字的色块；并把缺图的封面登记到 `to_fetch`。
fn draw_cover(
    p: &egui::Painter,
    theme: ReaderTheme,
    book: &BookItem,
    rect: egui::Rect,
    tex: Option<&egui::TextureHandle>,
    hovered: bool,
    to_fetch: &mut Vec<String>,
) {
    // 投影
    p.rect_filled(
        rect.translate(egui::vec2(0.0, 3.0)).expand(1.0),
        6.0,
        egui::Color32::from_black_alpha(22),
    );
    match tex {
        Some(t) => {
            p.image(
                t.id(),
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        None => {
            p.rect_filled(
                rect,
                6.0,
                placeholder_color(&book.title, theme == ReaderTheme::Dark),
            );
            if let Some(ch) = book.title.chars().find(|c| !c.is_whitespace()) {
                let size = (rect.width() * 0.34).clamp(16.0, 40.0);
                p.text(
                    rect.center() - egui::vec2(0.0, 1.0),
                    egui::Align2::CENTER_CENTER,
                    ch.to_string(),
                    egui::FontId::proportional(size),
                    egui::Color32::from_white_alpha(215),
                );
            }
            if !book.cover.is_empty() && !to_fetch.iter().any(|u| u == &book.cover) {
                to_fetch.push(book.cover.clone());
            }
        }
    }
    let stroke = if hovered {
        egui::Stroke::new(1.6, theme.accent())
    } else {
        egui::Stroke::new(1.0, egui::Color32::from_black_alpha(26))
    };
    p.rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Inside);
    // 「读完」角标
    if book.finished {
        let tag = egui::Rect::from_min_size(
            egui::pos2(rect.right() - 39.0, rect.top() + 5.0),
            egui::vec2(34.0, 16.0),
        );
        p.rect_filled(tag, 8.0, theme.accent());
        p.text(
            tag.center(),
            egui::Align2::CENTER_CENTER,
            "读完",
            egui::FontId::proportional(10.0),
            theme.bg(),
        );
    }
}

impl App {
    pub(crate) fn ui_shelf(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let theme = self.theme;
        let fg = theme.fg();
        let sub = theme.sub();
        let accent = theme.accent();
        let card = theme.bar_bg();

        // ---------- 顶栏：标题 + 搜索 + 菜单 ----------
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("书架").size(26.0).strong().color(fg));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("···", |ui| {
                    ui.set_min_width(168.0);
                    if ui.button("刷新书架").clicked() {
                        self.reload_shelf(ctx);
                        ui.close();
                    }
                    if ui
                        .button(format!("主题：{}（点击切换）", theme.name()))
                        .clicked()
                    {
                        self.theme = self.theme.next();
                        self.persist_prefs();
                        ui.close();
                    }
                    if let Some(sess) = &self.session {
                        ui.label(
                            egui::RichText::new(format!("账号 vid {}", sess.vid))
                                .size(11.0)
                                .color(sub),
                        );
                    }
                    if ui.button("退出登录").clicked() {
                        self.logout();
                        ui.close();
                    }
                });
                ui.add(
                    egui::TextEdit::singleline(&mut self.shelf_query)
                        .hint_text("搜索书名 / 作者")
                        .desired_width(150.0)
                        .text_color(fg),
                );
            });
        });

        // ---------- 排序 tab ----------
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            for s in [ShelfSort::Recent, ShelfSort::Progress, ShelfSort::Title] {
                let active = self.shelf_sort == s;
                let resp = ui.add(
                    egui::Label::new(
                        egui::RichText::new(s.name())
                            .size(13.5)
                            .color(if active { fg } else { sub }),
                    )
                    .sense(egui::Sense::click()),
                );
                if resp.clicked() && !active {
                    self.shelf_sort = s;
                }
                if active {
                    let r = resp.rect;
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(
                            egui::pos2(r.left(), r.bottom() + 3.0),
                            egui::vec2(r.width(), 2.0),
                        ),
                        1.0,
                        accent,
                    );
                }
                ui.add_space(12.0);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let ShelfState::Ready(s) = &self.shelf {
                    ui.label(
                        egui::RichText::new(format!("共 {} 本", s.books.len()))
                            .size(12.0)
                            .color(sub),
                    );
                }
            });
        });

        ui.add_space(10.0);

        // ---------- 主体 ----------
        let mut to_open: Option<usize> = None;
        let mut to_fetch: Vec<String> = Vec::new();
        {
            let books_opt: Option<&Vec<BookItem>> = match &self.shelf {
                ShelfState::Ready(s) => Some(&s.books),
                _ => None,
            };
            if let Some(books) = books_opt {
                let q = self.shelf_query.trim().to_lowercase();
                let mut idxs: Vec<usize> = (0..books.len())
                    .filter(|&i| {
                        if q.is_empty() {
                            true
                        } else {
                            let b = &books[i];
                            b.title.to_lowercase().contains(&q)
                                || b.author.to_lowercase().contains(&q)
                        }
                    })
                    .collect();
                let sort = self.shelf_sort;
                match sort {
                    ShelfSort::Recent => {
                        idxs.sort_by_key(|&i| std::cmp::Reverse(books[i].read_update_time))
                    }
                    ShelfSort::Progress => idxs.sort_by(|&a, &b| {
                        books[b]
                            .progress
                            .cmp(&books[a].progress)
                            .then_with(|| books[a].title.cmp(&books[b].title))
                    }),
                    ShelfSort::Title => idxs.sort_by(|&a, &b| books[a].title.cmp(&books[b].title)),
                }

                // 「最近在读」卡片（仅在默认排序且未搜索时显示）
                if q.is_empty() && sort == ShelfSort::Recent {
                    let hero = books
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| b.progress > 0 && !b.finished && b.read_update_time > 0)
                        .max_by_key(|(_, b)| b.read_update_time)
                        .map(|(i, _)| i);
                    if let Some(hi) = hero {
                        let book = &books[hi];
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 118.0),
                            egui::Sense::click(),
                        );
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            to_open = Some(hi);
                        }
                        let p = ui.painter();
                        p.rect_filled(rect, 12.0, card);
                        if resp.hovered() {
                            p.rect_stroke(
                                rect,
                                12.0,
                                egui::Stroke::new(1.2, accent),
                                egui::StrokeKind::Inside,
                            );
                        }
                        let cr = egui::Rect::from_min_size(
                            rect.min + egui::vec2(14.0, 12.0),
                            egui::vec2(68.0, 94.0),
                        );
                        draw_cover(
                            p,
                            theme,
                            book,
                            cr,
                            self.covers.get(&book.cover),
                            resp.hovered(),
                            &mut to_fetch,
                        );
                        let tx = cr.right() + 14.0;
                        let tw = (rect.right() - 14.0 - tx).max(60.0);
                        p.text(
                            egui::pos2(tx, cr.top() + 2.0),
                            egui::Align2::LEFT_TOP,
                            "最近在读",
                            egui::FontId::proportional(11.0),
                            accent,
                        );
                        let max_title = ((tw / 16.5).floor() as usize).max(4);
                        p.text(
                            egui::pos2(tx, cr.top() + 18.0),
                            egui::Align2::LEFT_TOP,
                            truncate_title(&book.title, max_title),
                            egui::FontId::proportional(16.5),
                            fg,
                        );
                        let author = if book.author.is_empty() {
                            "佚名".to_string()
                        } else {
                            book.author.clone()
                        };
                        let max_author = ((tw / 11.5).floor() as usize).max(4);
                        p.text(
                            egui::pos2(tx, cr.top() + 44.0),
                            egui::Align2::LEFT_TOP,
                            truncate_title(&author, max_author),
                            egui::FontId::proportional(12.0),
                            sub,
                        );
                        // 进度条 + 百分比
                        let bar_w = (tw * 0.55).clamp(70.0, 150.0);
                        let track = egui::Rect::from_min_size(
                            egui::pos2(tx, cr.top() + 68.0),
                            egui::vec2(bar_w, 4.0),
                        );
                        p.rect_filled(track, 2.0, crate::reader_ui::mix_color(theme.bg(), fg, 0.10));
                        let w = bar_w * (book.progress as f32 / 100.0).clamp(0.0, 1.0);
                        p.rect_filled(
                            egui::Rect::from_min_size(track.min, egui::vec2(w.max(3.0), 4.0)),
                            2.0,
                            accent,
                        );
                        p.text(
                            egui::pos2(track.right() + 8.0, track.center().y),
                            egui::Align2::LEFT_CENTER,
                            format!("{}%", book.progress),
                            egui::FontId::proportional(11.5),
                            sub,
                        );
                        p.text(
                            egui::pos2(tx, cr.bottom() - 14.0),
                            egui::Align2::LEFT_TOP,
                            "继续阅读 ›",
                            egui::FontId::proportional(13.0),
                            accent,
                        );
                    }
                    ui.add_space(10.0);
                }

                // 封面网格
                if idxs.is_empty() {
                    ui.add_space(50.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new("没有找到匹配的书")
                                .size(14.0)
                                .color(sub),
                        );
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("shelf_scroll")
                        .auto_shrink([false, false])
                        .show_viewport(ui, |ui, viewport| {
                            let avail_w = ui.available_width();
                            let cols = (((avail_w + COVER_GAP) / (130.0 + COVER_GAP)).round()
                                as usize)
                                .clamp(2, 6);
                            let card_w = ((avail_w - COVER_GAP * (cols as f32 - 1.0))
                                / cols as f32)
                                .max(60.0);
                            let cover_h = card_w * COVER_RATIO;
                            let row_h = cover_h + CARD_TEXT_H + COVER_GAP;
                            let rows = (idxs.len() + cols - 1) / cols;
                            ui.set_min_height(rows as f32 * row_h);
                            let origin = ui.min_rect().left_top();
                            let first_row = (viewport.min.y.max(0.0) / row_h).floor() as usize;
                            let last_row = (((viewport.max.y.max(0.0) / row_h).ceil() as usize) + 1)
                                .min(rows);
                            for row in first_row..last_row {
                                for col in 0..cols {
                                    let k = row * cols + col;
                                    if k >= idxs.len() {
                                        break;
                                    }
                                    let bi = idxs[k];
                                    let book = &books[bi];
                                    let x = origin.x + col as f32 * (card_w + COVER_GAP);
                                    let y = origin.y + row as f32 * row_h;
                                    let cover_rect = egui::Rect::from_min_size(
                                        egui::pos2(x, y),
                                        egui::vec2(card_w, cover_h),
                                    );
                                    let hit = egui::Rect::from_min_size(
                                        egui::pos2(x, y),
                                        egui::vec2(card_w, row_h - COVER_GAP * 0.5),
                                    );
                                    let resp = ui
                                        .interact(
                                            hit,
                                            egui::Id::unique(("shelf_card", &book.book_id)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if resp.clicked() {
                                        to_open = Some(bi);
                                    }
                                    let p = ui.painter();
                                    draw_cover(
                                        p,
                                        theme,
                                        book,
                                        cover_rect,
                                        self.covers.get(&book.cover),
                                        resp.hovered(),
                                        &mut to_fetch,
                                    );
                                    // 书名
                                    let max_chars = ((card_w / 13.2).floor() as usize).max(3);
                                    p.text(
                                        egui::pos2(x, cover_rect.bottom() + 6.0),
                                        egui::Align2::LEFT_TOP,
                                        truncate_title(&book.title, max_chars),
                                        egui::FontId::proportional(13.0),
                                        fg,
                                    );
                                    // 作者
                                    let author = if book.author.is_empty() {
                                        "佚名".to_string()
                                    } else {
                                        book.author.clone()
                                    };
                                    let a_max = ((card_w * 0.62 / 11.0).floor() as usize).max(2);
                                    p.text(
                                        egui::pos2(x, cover_rect.bottom() + 25.0),
                                        egui::Align2::LEFT_TOP,
                                        truncate_title(&author, a_max),
                                        egui::FontId::proportional(11.0),
                                        sub,
                                    );
                                    // 进度
                                    let py = cover_rect.bottom() + 43.0;
                                    if book.finished {
                                        p.text(
                                            egui::pos2(x, py),
                                            egui::Align2::LEFT_TOP,
                                            "已读完",
                                            egui::FontId::proportional(11.0),
                                            accent,
                                        );
                                    } else if book.progress > 0 {
                                        let bar_w = (card_w - 34.0).max(20.0);
                                        let track = egui::Rect::from_min_size(
                                            egui::pos2(x, py + 5.0),
                                            egui::vec2(bar_w, 3.0),
                                        );
                                        p.rect_filled(
                                            track,
                                            1.5,
                                            crate::reader_ui::mix_color(theme.bg(), fg, 0.10),
                                        );
                                        let w = bar_w
                                            * (book.progress as f32 / 100.0).clamp(0.0, 1.0);
                                        p.rect_filled(
                                            egui::Rect::from_min_size(
                                                track.min,
                                                egui::vec2(w.max(2.0), 3.0),
                                            ),
                                            1.5,
                                            accent,
                                        );
                                        p.text(
                                            egui::pos2(x + bar_w + 5.0, py),
                                            egui::Align2::LEFT_TOP,
                                            format!("{}%", book.progress),
                                            egui::FontId::proportional(11.0),
                                            sub,
                                        );
                                    } else {
                                        p.text(
                                            egui::pos2(x, py),
                                            egui::Align2::LEFT_TOP,
                                            "未读",
                                            egui::FontId::proportional(11.0),
                                            sub,
                                        );
                                    }
                                }
                            }
                        });
                }
            } else {
                match &self.shelf {
                    ShelfState::Error(e) => {
                        let msg = e.clone();
                        ui.add_space(30.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new(msg)
                                    .size(14.0)
                                    .color(egui::Color32::from_rgb(200, 80, 80)),
                            );
                            ui.add_space(10.0);
                            if ui.button("重试").clicked() {
                                self.reload_shelf(ctx);
                            }
                        });
                    }
                    _ => {
                        ui.add_space(60.0);
                        ui.vertical_centered(|ui| {
                            ui.spinner();
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new("正在加载书架…").color(sub));
                        });
                    }
                }
            }
        }

        // 在闭包外再触发封面下载与打开书籍（此时对 self 的不可变借用已结束）
        for u in &to_fetch {
            self.ensure_cover(ctx, u);
        }
        if let Some(i) = to_open {
            if let ShelfState::Ready(s) = &self.shelf {
                let b = s.books[i].clone();
                self.open_book(ctx, b);
            }
        }
    }
}
