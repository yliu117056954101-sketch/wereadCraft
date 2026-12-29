//! 阅读页（真分页翻页，第一性原理实现）：
//! 版式 = 可用宽高 + 字体度量；整章用 egui 真实字形排版成一个 `Galley`，
//! 再按行高把行序列切成页（每页内容高度 ≤ 页面高度），一屏正好一页。
//! 翻页 = 切换页区间并在同一 Galley 上平移绘制（带 190ms 横向滑动），
//! 最后一页往后进入下一章，第一页往前回到上一章末页。

use super::*;
use eframe::egui;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReaderTheme {
    Paper,
    Warm,
    Green,
    Dark,
}

impl ReaderTheme {
    pub fn bg(self) -> egui::Color32 {
        match self {
            ReaderTheme::Paper => egui::Color32::from_rgb(250, 248, 243),
            ReaderTheme::Warm => egui::Color32::from_rgb(244, 232, 204),
            ReaderTheme::Green => egui::Color32::from_rgb(206, 232, 208),
            ReaderTheme::Dark => egui::Color32::from_rgb(24, 24, 27),
        }
    }
    pub fn fg(self) -> egui::Color32 {
        match self {
            ReaderTheme::Paper => egui::Color32::from_rgb(32, 32, 34),
            ReaderTheme::Warm => egui::Color32::from_rgb(58, 44, 28),
            ReaderTheme::Green => egui::Color32::from_rgb(32, 50, 34),
            ReaderTheme::Dark => egui::Color32::from_rgb(178, 174, 166),
        }
    }
    pub fn sub(self) -> egui::Color32 {
        match self {
            ReaderTheme::Paper => egui::Color32::from_rgb(150, 146, 138),
            ReaderTheme::Warm => egui::Color32::from_rgb(156, 130, 96),
            ReaderTheme::Green => egui::Color32::from_rgb(110, 138, 112),
            ReaderTheme::Dark => egui::Color32::from_rgb(116, 112, 106),
        }
    }
    pub fn accent(self) -> egui::Color32 {
        match self {
            ReaderTheme::Paper => egui::Color32::from_rgb(176, 166, 146),
            ReaderTheme::Warm => egui::Color32::from_rgb(196, 158, 98),
            ReaderTheme::Green => egui::Color32::from_rgb(96, 152, 106),
            ReaderTheme::Dark => egui::Color32::from_rgb(126, 122, 110),
        }
    }
    pub fn bar_bg(self) -> egui::Color32 {
        match self {
            ReaderTheme::Paper => egui::Color32::from_rgb(238, 234, 226),
            ReaderTheme::Warm => egui::Color32::from_rgb(232, 217, 186),
            ReaderTheme::Green => egui::Color32::from_rgb(188, 220, 192),
            ReaderTheme::Dark => egui::Color32::from_rgb(38, 38, 42),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            ReaderTheme::Paper => "纸张",
            ReaderTheme::Warm => "米黄",
            ReaderTheme::Green => "护眼",
            ReaderTheme::Dark => "夜间",
        }
    }
    pub fn next(self) -> Self {
        match self {
            ReaderTheme::Paper => ReaderTheme::Warm,
            ReaderTheme::Warm => ReaderTheme::Green,
            ReaderTheme::Green => ReaderTheme::Dark,
            ReaderTheme::Dark => ReaderTheme::Paper,
        }
    }
}


/// 颜色线性混合（t=0 取 a，t=1 取 b）。
pub fn mix_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let f = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    egui::Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// 把 egui 整体配色切到阅读主题，让书架/登录页的按钮、输入框、菜单也跟着换肤。
pub fn apply_visuals(ctx: &egui::Context, theme: ReaderTheme) {
    let mut v = if theme == ReaderTheme::Dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let bg = theme.bg();
    let fg = theme.fg();
    let card = theme.bar_bg();
    let accent = theme.accent();
    let faint = mix_color(bg, fg, 0.12);
    let hover_bg = mix_color(bg, accent, 0.24);
    let active_bg = mix_color(bg, accent, 0.38);

    v.panel_fill = bg;
    v.window_fill = bg;
    v.extreme_bg_color = card;
    v.faint_bg_color = card;
    v.hyperlink_color = accent;
    v.selection.bg_fill = accent.gamma_multiply(0.40);
    v.selection.stroke = egui::Stroke::new(1.0, fg);

    v.widgets.noninteractive.bg_fill = bg;
    v.widgets.noninteractive.weak_bg_fill = bg;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, faint);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, fg);
    v.widgets.noninteractive.corner_radius = egui::CornerRadius::same(6);

    for w in [&mut v.widgets.inactive, &mut v.widgets.open] {
        w.bg_fill = card;
        w.weak_bg_fill = card;
        w.bg_stroke = egui::Stroke::new(1.0, faint);
        w.fg_stroke = egui::Stroke::new(1.0, fg);
        w.corner_radius = egui::CornerRadius::same(6);
    }
    v.widgets.hovered.bg_fill = hover_bg;
    v.widgets.hovered.weak_bg_fill = hover_bg;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, accent);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, fg);
    v.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
    v.widgets.active.bg_fill = active_bg;
    v.widgets.active.weak_bg_fill = active_bg;
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0, accent);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0, fg);
    v.widgets.active.corner_radius = egui::CornerRadius::same(6);

    ctx.set_visuals(v);
}

/// 换章/重建版式后希望落到哪一页。
#[derive(Clone, Copy)]
pub enum PendingPage {
    Start,
    End,
    KeepRatio(f32),
}

/// 一章的分页结果。
pub struct PageLayout {
    pub galley: Arc<egui::Galley>,
    /// 每页对应的行区间 [start_row, end_row)
    pub pages: Vec<(usize, usize)>,
    /// 每页起始处对应的正文字符偏移（按比例估算，用于上报进度）
    pub page_offsets: Vec<usize>,
    /// 插图块：落在哪一行（占位行）、显示尺寸、url
    pub image_blocks: Vec<ImageBlock>,
    /// (chapter_uid, 宽, 高, 字号*10, 字体下标, 行距*100, 边距)
    pub key: (i64, i32, i32, i32, i32, i32, i32),
}

#[derive(Clone)]
pub struct ImageBlock {
    pub url: String,
    pub row: usize,
    pub w: f32,
    pub h: f32,
}

/// 底部阅读设置面板高度（覆盖在页面下方，面板打开时点击面板区域不触发翻页）。
pub const SETTINGS_PANEL_H: f32 = 232.0;

#[derive(Clone, Copy)]
pub struct PageAnim {
    pub dir: i8,
    pub from_page: usize,
    pub start: Instant,
}

/// 段落块类型（对应 `web::BLK_*` 行首标记；正文段无标记）。
#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Body,
    TitleNo,
    Title,
    Section,
    SubSection,
    Quote,
    QuoteRight,
}

enum ParaItem {
    Image(String),
    Text { kind: BlockKind, text: String },
}

fn parse_para_line(line: &str) -> Option<ParaItem> {
    if let Some(url) = line.strip_prefix('\u{FFFC}') {
        return Some(ParaItem::Image(url.trim().to_string()));
    }
    let first = line.chars().next()?;
    let (kind, rest) = match first {
        crate::web::BLK_TITLE => (BlockKind::Title, &line[first.len_utf8()..]),
        crate::web::BLK_TITLE_NO => (BlockKind::TitleNo, &line[first.len_utf8()..]),
        crate::web::BLK_SECTION => (BlockKind::Section, &line[first.len_utf8()..]),
        crate::web::BLK_SUBSECTION => (BlockKind::SubSection, &line[first.len_utf8()..]),
        crate::web::BLK_QUOTE => (BlockKind::Quote, &line[first.len_utf8()..]),
        crate::web::BLK_QUOTE_RIGHT => (BlockKind::QuoteRight, &line[first.len_utf8()..]),
        _ => (BlockKind::Body, line),
    };
    let text = rest.trim();
    if text.is_empty() {
        return None;
    }
    Some(ParaItem::Text {
        kind,
        text: text.to_string(),
    })
}

/// 把一段正文按行内标记（下划线/斜体）切成同样式的小段：(文本, 下划线, 斜体)。
fn parse_inline_runs(text: &str) -> Vec<(String, bool, bool)> {
    fn flush(runs: &mut Vec<(String, bool, bool)>, cur: &mut String, ul: bool, it: bool) {
        if cur.is_empty() {
            return;
        }
        if let Some(last) = runs.last_mut() {
            if last.1 == ul && last.2 == it {
                last.0.push_str(cur);
                cur.clear();
                return;
            }
        }
        runs.push((std::mem::take(cur), ul, it));
    }
    let mut runs: Vec<(String, bool, bool)> = Vec::new();
    let mut cur = String::new();
    let mut ul = false;
    let mut it = false;
    for ch in text.chars() {
        match ch {
            crate::web::INL_UNDERLINE_ON => {
                flush(&mut runs, &mut cur, ul, it);
                ul = true;
            }
            crate::web::INL_UNDERLINE_OFF => {
                flush(&mut runs, &mut cur, ul, it);
                ul = false;
            }
            crate::web::INL_ITALIC_ON => {
                flush(&mut runs, &mut cur, ul, it);
                it = true;
            }
            crate::web::INL_ITALIC_OFF => {
                flush(&mut runs, &mut cur, ul, it);
                it = false;
            }
            c if crate::web::is_content_marker(c) => {}
            c => cur.push(c),
        }
    }
    flush(&mut runs, &mut cur, ul, it);
    runs
}

/// 各类块的排版参数：字号、行高、对齐、首行缩进（px）。
/// 第一性原理：标题靠字号阶梯 + 居中建立层级，引文靠缩进/右对齐区分，正文才用 2 字首行缩进。
fn block_metrics(kind: BlockKind, fs: f32, ls: f32, body_lh: f32) -> (f32, f32, egui::Align, f32) {
    let lh_for = |size: f32, k: f32| (size * ls * k).round().max(size + 1.0);
    match kind {
        BlockKind::Body => (fs, body_lh, egui::Align::LEFT, fs * 2.0),
        BlockKind::TitleNo => {
            let s = fs * 1.02;
            (s, lh_for(s, 0.85), egui::Align::Center, 0.0)
        }
        BlockKind::Title => {
            let s = fs * 1.55;
            (s, lh_for(s, 1.0), egui::Align::Center, 0.0)
        }
        BlockKind::Section => {
            let s = fs * 1.30;
            (s, lh_for(s, 0.95), egui::Align::LEFT, 0.0)
        }
        BlockKind::SubSection => {
            let s = fs * 1.14;
            (s, lh_for(s, 0.95), egui::Align::LEFT, 0.0)
        }
        BlockKind::Quote => {
            let s = fs * 0.94;
            (s, lh_for(s, 1.0), egui::Align::LEFT, fs * 1.6)
        }
        BlockKind::QuoteRight => {
            let s = fs * 0.94;
            (s, lh_for(s, 1.0), egui::Align::RIGHT, 0.0)
        }
    }
}

/// 用 egui 真实字体度量把整章排成一个 Galley，再按可用高度切页。
pub fn build_page_layout(
    ctx: &egui::Context,
    title: &str,
    content: &str,
    width: f32,
    height: f32,
    font_size: f32,
    chapter_uid: i64,
    image_dims: &std::collections::HashMap<String, (u32, u32)>,
    font_key: i32,
    line_spacing: f32,
    margin: f32,
) -> PageLayout {
    use egui::text::{LayoutJob, TextFormat};
    use egui::{FontFamily, FontId};
    let reading_family = FontFamily::Name(Arc::from("reading"));
    // 第一性原理：行高 = 字号 × 行距倍数；段间距随行高按比例走，保证节奏一致
    let line_h_body = (font_size * line_spacing).round().max(font_size + 1.0);
    let mkfmt = |size: f32, lh: f32| TextFormat {
        font_id: FontId::new(size, reading_family.clone()),
        color: egui::Color32::BLACK,
        line_height: Some(lh.max(size + 1.0).round()),
        ..Default::default()
    };

    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let _ = title; // 章节正文自带标题块，不再重复拼接
    let paras: Vec<ParaItem> = content
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(parse_para_line)
        .collect();
    // 插图：每张图占一个「零宽字符空行」，行高=显示高度+20，渲染时把图贴在该行上
    let mut image_specs: Vec<(String, f32, f32)> = Vec::new();
    for (idx, p) in paras.iter().enumerate() {
        match p {
            ParaItem::Image(url) => {
                let (iw, ih) = image_dims.get(url).copied().unwrap_or((1000, 700));
                let max_h = (height * 0.80).max(120.0);
                let scale = (width / iw as f32).min(max_h / ih as f32).min(1.0);
                let scale = if scale > 0.0 { scale } else { 1.0 };
                let (dw, dh) = (iw as f32 * scale, ih as f32 * scale);
                let ph = TextFormat {
                    font_id: FontId::new(8.0, FontFamily::Proportional),
                    color: egui::Color32::BLACK,
                    line_height: Some((dh + 20.0).round()),
                    ..Default::default()
                };
                job.append("\u{200B}\n", 0.0, ph);
                image_specs.push((url.clone(), dw, dh));
            }
            ParaItem::Text { kind, text } => {
                let (fs, lh, align, first_indent) =
                    block_metrics(*kind, font_size, line_spacing, line_h_body);
                let runs = parse_inline_runs(text);
                // 居中/右对齐需要先量出本段总宽，再用 leading_space 精确摆位
                let total_w: f32 = if align != egui::Align::LEFT {
                    runs.iter()
                        .map(|(t, ul, it)| {
                            let mut f = mkfmt(fs, lh);
                            f.italics = *it;
                            if *ul {
                                f.underline = egui::Stroke::new(1.0, egui::Color32::BLACK);
                            }
                            ctx.fonts_mut(|fo| {
                                fo.layout_no_wrap(t.clone(), f.font_id.clone(), egui::Color32::BLACK)
                            })
                            .size()
                            .x
                        })
                        .sum()
                } else {
                    0.0
                };
                let lead = match align {
                    egui::Align::Center => ((width - total_w) * 0.5).max(0.0),
                    egui::Align::RIGHT => (width - total_w).max(0.0),
                    _ => first_indent,
                };
                let mut first = true;
                for (t, ul, it) in runs {
                    let mut f = mkfmt(fs, lh);
                    f.italics = it;
                    if ul {
                        f.underline = egui::Stroke::new(1.0, egui::Color32::BLACK);
                    }
                    let lead_now = if first { lead } else { 0.0 };
                    job.append(&t, lead_now, f);
                    first = false;
                }
                job.append("\n", 0.0, mkfmt(fs, lh));
            }
        }
        // 段间距：下一段是文字才插（图块自带上下留白）；标题/小标题前后留白更大
        let next_kind = match paras.get(idx + 1) {
            Some(ParaItem::Text { kind, .. }) => Some(*kind),
            _ => None,
        };
        if let Some(nk) = next_kind {
            let gap_h = match nk {
                BlockKind::Title | BlockKind::TitleNo | BlockKind::Section | BlockKind::SubSection => {
                    line_h_body * 0.55
                }
                _ => match p {
                    ParaItem::Text { kind: BlockKind::Title, .. } => line_h_body * 0.60,
                    ParaItem::Text { kind: BlockKind::TitleNo, .. } => line_h_body * 0.10,
                    _ => line_h_body * 0.30,
                },
            };
            let gfmt = TextFormat {
                font_id: FontId::new((font_size * 0.35).max(4.0), reading_family.clone()),
                color: egui::Color32::BLACK,
                line_height: Some(gap_h.round().max(2.0)),
                ..Default::default()
            };
            job.append("\u{00A0}\n", 0.0, gfmt);
        }
    }
    // 去掉末尾换行：Galley 对结尾 \n 会多排一个空行，导致最后一页多出空白页
    if job.text.ends_with('\n') {
        job.text.pop();
        if let Some(sec) = job.sections.last_mut() {
            sec.byte_range.end = sec.byte_range.end.saturating_sub(1).max(sec.byte_range.start);
        }
        if let Some(sec) = job.sections.last() {
            if sec.byte_range.is_empty() {
                job.sections.pop();
            }
        }
    }
    let galley = ctx.fonts_mut(|f| f.layout_job(job));

    let rows = &galley.rows;
    // 占位行识别：含零宽空格 U+200B 的行
    let placeholder_rows: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.row.glyphs.iter().any(|g| g.chr == '\u{200B}'))
        .map(|(i, _)| i)
        .collect();
    let mut image_blocks: Vec<ImageBlock> = Vec::new();
    for (k, (url, w, h)) in image_specs.into_iter().enumerate() {
        if let Some(&row) = placeholder_rows.get(k) {
            image_blocks.push(ImageBlock { url, row, w, h });
        }
    }
    let total_chars = galley.job.text.chars().count().max(1);
    let content_chars = content
        .chars()
        .filter(|c| !crate::web::is_content_marker(*c))
        .count()
        .max(1);
    let mut pages: Vec<(usize, usize)> = Vec::new();
    let mut page_offsets: Vec<usize> = Vec::new();
    let mut chars_before = 0usize;
    let mut i = 0usize;
    while i < rows.len() {
        let top = rows[i].pos.y;
        let mut j = i;
        while j < rows.len() {
            let bottom = rows[j].pos.y + rows[j].row.size.y;
            if j > i && bottom - top > height {
                break;
            }
            j += 1;
        }
        if j == i {
            j = i + 1;
        }
        let off =
            (content_chars as f64 * (chars_before as f64 / total_chars as f64)).round() as usize;
        page_offsets.push(off.min(content_chars));
        pages.push((i, j));
        for k in i..j {
            chars_before +=
                rows[k].row.glyphs.len() + if rows[k].ends_with_newline { 1 } else { 0 };
        }
        i = j;
    }
    if pages.is_empty() {
        pages.push((0, 0));
        page_offsets.push(0);
    }
    PageLayout {
        galley,
        pages,
        page_offsets,
        image_blocks,
        key: (
            chapter_uid,
            width.round() as i32,
            height.round() as i32,
            (font_size * 10.0).round() as i32,
            font_key,
            (line_spacing * 100.0).round() as i32,
            margin.round() as i32,
        ),
    }
}

impl App {
    /// 翻页防抖后上报进度（章节内偏移）。
    pub fn maybe_report_progress(&mut self, ctx: &egui::Context) {
        let prepared = {
            let Some(r) = &mut self.reader else {
                return;
            };
            let Some(off) = r.pending_report else {
                return;
            };
            if !matches!(r.status, ReaderStatus::Ready) || r.anim.is_some() {
                return;
            }
            if r.last_turn.elapsed() < Duration::from_millis(900) {
                ctx.request_repaint_after(Duration::from_millis(250));
                return;
            }
            r.pending_report = None;
            let Some(ch) = r.current.and_then(|i| r.toc.get(i)).cloned() else {
                return;
            };
            Some((
                off,
                self.session.clone(),
                r.book.book_id.clone(),
                r.book.progress,
                ch,
                r.chapter_started.elapsed().as_secs().clamp(1, 60) as i64,
                self.reader_gen,
            ))
        };
        let Some((off, sess, book_id, percent, ch, rt_secs, gen)) = prepared else {
            return;
        };
        let Some(sess) = sess else {
            return;
        };
        let tx = self.reader_tx.clone();
        let ctx2 = ctx.clone();
        self.rt.spawn(async move {
            let res: Result<(), String> = async {
                let ws = web::cached_web_session(&sess).await?;
                ws.report_read(&book_id, ch.uid, ch.idx, off, percent, rt_secs)
                    .await
            }
            .await;
            let _ = tx.send((gen, ReaderEvent::Progress(res)));
            ctx2.request_repaint();
        });
    }

    pub fn ui_reader(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        enum Action {
            None,
            Back,
            Goto(usize, PendingPage),
            SetFont(usize),
            SetTheme(ReaderTheme),
            ToggleControls,
            Retry,
        }
        let theme = self.theme;
        let font_size = self.font_size;
        let font_idx = self.font;
        let line_spacing = self.line_spacing;
        let margin_x = self.margin;

        let avail = ui.available_rect_before_wrap();
        let (full_rect, page_resp) = ui.allocate_exact_size(avail.size(), egui::Sense::click());
        ui.painter().rect_filled(full_rect, 0.0, theme.bg());

        let top_h = 40.0;
        let bottom_h = 36.0;
        let content_rect = egui::Rect::from_min_max(
            egui::pos2(full_rect.left() + margin_x, full_rect.top() + top_h),
            egui::pos2(full_rect.right() - margin_x, full_rect.bottom() - bottom_h),
        );
        let w = content_rect.width().max(80.0);
        let h = content_rect.height().max(80.0);

        // ---- 键盘 ----
        let (mut key_prev, mut key_next, mut key_zoom_in, mut key_zoom_out) =
            (false, false, false, false);
        ctx.input(|i| {
            use egui::Key;
            if i.key_pressed(Key::ArrowRight)
                || i.key_pressed(Key::PageDown)
                || i.key_pressed(Key::Space)
                || i.key_pressed(Key::ArrowDown)
            {
                key_next = true;
            }
            if i.key_pressed(Key::ArrowLeft)
                || i.key_pressed(Key::PageUp)
                || i.key_pressed(Key::ArrowUp)
            {
                key_prev = true;
            }
            if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                key_zoom_in = true;
            }
            if i.key_pressed(Key::Minus) {
                key_zoom_out = true;
            }
        });
        let mut prefs_dirty = false;
        if key_zoom_in {
            let nf = (self.font_size + 1.0).min(30.0);
            if nf != self.font_size {
                self.font_size = nf;
                prefs_dirty = true;
            }
        }
        if key_zoom_out {
            let nf = (self.font_size - 1.0).max(14.0);
            if nf != self.font_size {
                self.font_size = nf;
                prefs_dirty = true;
            }
        }

        let mut action = Action::None;
        let mut nav_req: i8 = 0;

        // ---- 主体绘制（借用 reader） ----
        if let Some(r) = &mut self.reader {
            // 点击页面：左 30% 上一页 / 右 30% 下一页 / 中间呼出菜单
            if page_resp.clicked() {
                if let Some(pos) = page_resp.interact_pointer_pos() {
                    if pos.y > full_rect.top() + top_h && pos.y < full_rect.bottom() - bottom_h {
                        // 设置面板打开时，落在面板上的点击不当作翻页/呼出菜单
                        let in_panel = r.controls && pos.y > full_rect.bottom() - SETTINGS_PANEL_H;
                        if !in_panel {
                            let rel = (pos.x - full_rect.left()) / full_rect.width();
                            if rel < 0.30 {
                                nav_req = -1;
                            } else if rel > 0.70 {
                                nav_req = 1;
                            } else {
                                r.controls = !r.controls;
                            }
                        }
                    }
                }
            }
            if key_prev {
                nav_req = -1;
            }
            if key_next {
                nav_req = 1;
            }

            // 1) 版式/尺寸/字号变化或刚加载完 → 重建分页
            if matches!(r.status, ReaderStatus::Ready) && !r.content.is_empty() {
                let uid = r
                    .current
                    .and_then(|i| r.toc.get(i))
                    .map(|c| c.uid)
                    .unwrap_or(0);
                let title = r
                    .current
                    .and_then(|i| r.toc.get(i))
                    .map(|c| c.title.clone())
                    .unwrap_or_default();
                let key = (
                    uid,
                    w.round() as i32,
                    h.round() as i32,
                    (font_size * 10.0).round() as i32,
                    font_idx as i32,
                    (line_spacing * 100.0).round() as i32,
                    margin_x.round() as i32,
                );
                let need_build = r.layout.as_ref().map(|l| l.key != key).unwrap_or(true);
                if need_build {
                    let old_ratio = r.layout.as_ref().and_then(|l| {
                        if l.pages.is_empty() || l.galley.rows.is_empty() {
                            None
                        } else {
                            let (s, _) = l.pages[r.page.min(l.pages.len() - 1)];
                            Some(s as f32 / l.galley.rows.len() as f32)
                        }
                    });
                    let new_layout = build_page_layout(ctx, &title, &r.content, w, h, font_size, uid, &r.image_dims, font_idx as i32, line_spacing, margin_x);
                    let n = new_layout.pages.len().max(1);
                    let ratio = match r.pending_page {
                        PendingPage::KeepRatio(x) => x,
                        _ => old_ratio.unwrap_or(0.0),
                    };
                    let target = match r.pending_page {
                        PendingPage::Start => 0,
                        PendingPage::End => new_layout.pages.len().saturating_sub(1),
                        PendingPage::KeepRatio(_) => {
                            if new_layout.galley.rows.is_empty() {
                                0
                            } else {
                                let want = (ratio * new_layout.galley.rows.len() as f32) as usize;
                                new_layout
                                    .pages
                                    .iter()
                                    .rposition(|(s, _)| *s <= want)
                                    .unwrap_or(0)
                            }
                        }
                    };
                    r.page = target.min(n - 1);
                    r.anim = None;
                    let new_ratio =
                        if new_layout.pages.is_empty() || new_layout.galley.rows.is_empty() {
                            0.0
                        } else {
                            let (s, _) = new_layout.pages[r.page];
                            s as f32 / new_layout.galley.rows.len() as f32
                        };
                    r.pending_page = PendingPage::KeepRatio(new_ratio);
                    r.layout = Some(new_layout);
                    if r.report_after_load {
                        r.report_after_load = false;
                        if let Some(l) = &r.layout {
                            if let Some(&off) = l.page_offsets.get(r.page) {
                                r.pending_report = Some(off as i64);
                            }
                        }
                        r.last_turn = Instant::now();
                    }
                }
            }

            // 2) 翻页 / 跨章
            if matches!(r.status, ReaderStatus::Ready) {
                if let Some(layout) = &r.layout {
                    let n = layout.pages.len();
                    if n > 0 {
                        if nav_req == 1 {
                            if r.page + 1 < n {
                                let from = r.page;
                                r.page += 1;
                                r.anim = Some(PageAnim {
                                    dir: 1,
                                    from_page: from,
                                    start: Instant::now(),
                                });
                                r.last_turn = Instant::now();
                                if let Some(&off) = layout.page_offsets.get(r.page) {
                                    r.pending_report = Some(off as i64);
                                }
                            } else if let Some(cur) = r.current {
                                if cur + 1 < r.toc.len() {
                                    action = Action::Goto(cur + 1, PendingPage::Start);
                                }
                            }
                        } else if nav_req == -1 {
                            if r.page > 0 {
                                let from = r.page;
                                r.page -= 1;
                                r.anim = Some(PageAnim {
                                    dir: -1,
                                    from_page: from,
                                    start: Instant::now(),
                                });
                                r.last_turn = Instant::now();
                                if let Some(&off) = layout.page_offsets.get(r.page) {
                                    r.pending_report = Some(off as i64);
                                }
                            } else if let Some(cur) = r.current {
                                if cur > 0 {
                                    action = Action::Goto(cur - 1, PendingPage::End);
                                }
                            }
                        }
                    }
                }
            }

            // 3) 动画计时
            if let Some(a) = r.anim {
                if a.start.elapsed() >= Duration::from_millis(190) {
                    r.anim = None;
                } else {
                    ctx.request_repaint();
                }
            }

            // 4) 绘制当前页（或滑动过渡的两页；含插图块）
            if matches!(r.status, ReaderStatus::Ready) {
                if let Some(layout) = &r.layout {
                    let images = &r.images;
                    let failed = &r.image_failed;
                    let galley_arc = layout.galley.clone();
                    let draw_page = |page_idx: usize, dx: f32| {
                        let Some(&(s, e)) = layout.pages.get(page_idx) else {
                            return;
                        };
                        // 按本页行区间裁剪：整章 Galley 一次平移绘制，若不按页底裁剪，
                        // 下一页首行顶部会从本页底部剩余空隙里露出来（被裁掉半行字）。
                        let rows_n = layout.galley.rows.len();
                        let page_bottom = if e < rows_n && s < rows_n {
                            let b = content_rect.top()
                                + (layout.galley.rows[e].pos.y - layout.galley.rows[s].pos.y);
                            b.min(content_rect.bottom())
                        } else {
                            content_rect.bottom()
                        };
                        let page_clip = egui::Rect::from_min_max(
                            content_rect.min,
                            egui::pos2(content_rect.right(), page_bottom),
                        );
                        let p = ui.painter().with_clip_rect(page_clip);
                        let origin_y = content_rect.top() - layout.galley.rows[s].pos.y;
                        p.galley_with_override_text_color(
                            egui::pos2(content_rect.left() + dx, origin_y),
                            galley_arc.clone(),
                            theme.fg(),
                        );
                        for ib in &layout.image_blocks {
                            if ib.row >= s && ib.row < e {
                                let row_top = content_rect.top()
                                    + (layout.galley.rows[ib.row].pos.y
                                        - layout.galley.rows[s].pos.y);
                                let rx = content_rect.left()
                                    + dx
                                    + (content_rect.width() - ib.w) / 2.0;
                                let rect = egui::Rect::from_min_size(
                                    egui::pos2(rx, row_top + 10.0),
                                    egui::vec2(ib.w, ib.h),
                                );
                                if let Some(tex) = images.get(&ib.url) {
                                    p.image(
                                        tex.id(),
                                        rect,
                                        egui::Rect::from_min_max(
                                            egui::pos2(0.0, 0.0),
                                            egui::pos2(1.0, 1.0),
                                        ),
                                        egui::Color32::WHITE,
                                    );
                                } else {
                                    p.rect_filled(rect, 6.0, theme.bar_bg());
                                    let msg = if failed.contains(&ib.url) {
                                        "图片加载失败"
                                    } else {
                                        "图片"
                                    };
                                    p.text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        msg,
                                        egui::FontId::proportional(13.0),
                                        theme.sub(),
                                    );
                                }
                            }
                        }
                    };
                    if let Some(a) = r.anim {
                        let t = (a.start.elapsed().as_secs_f32() / 0.19).clamp(0.0, 1.0);
                        let ease = 1.0 - (1.0 - t) * (1.0 - t);
                        let dir = a.dir as f32;
                        let wp = content_rect.width();
                        draw_page(a.from_page, -dir * ease * wp);
                        draw_page(r.page.min(layout.pages.len().saturating_sub(1)), dir * (1.0 - ease) * wp);
                    } else {
                        draw_page(r.page.min(layout.pages.len().saturating_sub(1)), 0.0);
                    }
                }
            } else {
                let pt = ui.painter();
                let msg = match &r.status {
                    ReaderStatus::LoadingToc => "正在加载目录…",
                    ReaderStatus::LoadingChapter => "正在加载正文…",
                    ReaderStatus::Error(_) => "加载失败",
                    ReaderStatus::Ready => "",
                };
                pt.text(
                    full_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    msg,
                    egui::FontId::proportional(16.0),
                    theme.fg(),
                );
                if let ReaderStatus::Error(e) = &r.status {
                    pt.text(
                        egui::pos2(full_rect.center().x, full_rect.center().y + 26.0),
                        egui::Align2::CENTER_CENTER,
                        e,
                        egui::FontId::proportional(13.0),
                        egui::Color32::from_rgb(200, 80, 80),
                    );
                }
                ctx.request_repaint_after(Duration::from_millis(120));
            }

            // 5) 页眉 / 页脚
            let pt = ui.painter();
            let chap_title = r
                .current
                .and_then(|i| r.toc.get(i))
                .map(|c| c.title.clone())
                .unwrap_or_default();
            if !r.controls {
                pt.text(
                    egui::pos2(full_rect.left() + margin_x, full_rect.top() + 18.0),
                    egui::Align2::LEFT_CENTER,
                    chap_title,
                    egui::FontId::proportional(12.0),
                    theme.sub(),
                );
                pt.text(
                    egui::pos2(full_rect.right() - margin_x, full_rect.top() + 18.0),
                    egui::Align2::RIGHT_CENTER,
                    format!("{}%", r.book.progress),
                    egui::FontId::proportional(12.0),
                    theme.sub(),
                );
            }
            if let Some(layout) = &r.layout {
                let total = layout.pages.len().max(1);
                let frac = (r.page + 1) as f32 / total as f32;
                pt.text(
                    egui::pos2(full_rect.center().x, full_rect.bottom() - 18.0),
                    egui::Align2::CENTER_CENTER,
                    format!("{} / {}", r.page + 1, total),
                    egui::FontId::proportional(12.0),
                    theme.sub(),
                );
                let bar = egui::Rect::from_min_size(
                    egui::pos2(content_rect.left(), full_rect.bottom() - 7.0),
                    egui::vec2(content_rect.width() * frac, 2.0),
                );
                pt.rect_filled(bar, 1.0, theme.accent());
            }
            if !r.sync_msg.is_empty() {
                let color = if r.sync_msg.starts_with("进度已同步") {
                    theme.sub()
                } else {
                    egui::Color32::from_rgb(200, 90, 80)
                };
                pt.text(
                    egui::pos2(full_rect.left() + margin_x, full_rect.bottom() - 18.0),
                    egui::Align2::LEFT_CENTER,
                    &r.sync_msg,
                    egui::FontId::proportional(11.0),
                    color,
                );
            }
        }

        // ---- 菜单浮层：顶部操作条（返回 / 目录 / 收起）+ 底部阅读设置面板 ----
        let ctrl_snapshot = self.reader.as_ref().filter(|r| r.controls).map(|r| {
            (
                r.current,
                r.toc
                    .iter()
                    .map(|c| (c.title.clone(), c.level))
                    .collect::<Vec<_>>(),
            )
        });
        // 设置面板的编辑缓冲：面板关闭时保持原值（不变即不落盘）
        let mut set_font_size = font_size;
        let mut set_line_spacing = line_spacing;
        let mut set_margin = margin_x;
        if let Some((cur_idx, toc_snap)) = ctrl_snapshot {
            let bar_rect = egui::Rect::from_min_size(
                full_rect.left_top() + egui::vec2(8.0, 5.0),
                egui::vec2(full_rect.width() - 16.0, 34.0),
            );
            ui.painter().rect_filled(
                egui::Rect::from_min_size(
                    full_rect.left_top(),
                    egui::vec2(full_rect.width(), 44.0),
                ),
                0.0,
                theme.bar_bg(),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(bar_rect), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.horizontal_centered(|ui| {
                    if ui.button("← 书架").clicked() {
                        action = Action::Back;
                    }
                    let cur_title = cur_idx
                        .and_then(|i| toc_snap.get(i))
                        .map(|(t, _)| truncate_title(t, if full_rect.width() < 470.0 { 6 } else { 8 }))
                        .unwrap_or_else(|| "目录".to_string());
                    let compact = full_rect.width() < 470.0;
                    egui::ComboBox::from_id_salt("toc_combo")
                        .width(if compact { 96.0 } else { 160.0 })
                        .selected_text(if compact {
                            cur_title.clone()
                        } else {
                            format!("目录：{}", cur_title)
                        })
                        .show_ui(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                                if toc_snap.is_empty() {
                                    ui.label("目录为空或加载中…");
                                }
                                for (i, (t, l)) in toc_snap.iter().enumerate() {
                                    let indent = "  ".repeat((*l - 1).clamp(0, 3) as usize);
                                    if ui
                                        .selectable_label(
                                            Some(i) == cur_idx,
                                            format!("{}{}", indent, t),
                                        )
                                        .clicked()
                                    {
                                        action = Action::Goto(i, PendingPage::Start);
                                    }
                                }
                            });
                        });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("收起").clicked() {
                            action = Action::ToggleControls;
                        }
                    });
                });
            });

            // ---- 底部设置面板（主题 / 字体 / 字号 / 行距 / 边距）----
            let panel_rect = egui::Rect::from_min_max(
                egui::pos2(full_rect.left(), full_rect.bottom() - SETTINGS_PANEL_H),
                full_rect.max,
            );
            ui.painter().rect_filled(
                panel_rect,
                egui::CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 },
                theme.bar_bg(),
            );
            let inner = panel_rect.shrink2(egui::vec2(16.0, 12.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 9.0);
                ui.spacing_mut().slider_width = 178.0;
                // 滑块取色改造：默认主题下 inactive.bg_fill 等于面板底色（轨道/手柄看不见），
                // 这里按「面板底 → 前景色」混出对比轨道，选中/已填充段用主题主色。
                ui.visuals_mut().widgets.inactive.bg_fill = mix_color(theme.bar_bg(), theme.fg(), 0.18);
                ui.visuals_mut().widgets.inactive.weak_bg_fill = mix_color(theme.bar_bg(), theme.fg(), 0.18);
                ui.visuals_mut().widgets.hovered.bg_fill = mix_color(theme.bar_bg(), theme.fg(), 0.30);
                ui.visuals_mut().widgets.active.bg_fill = mix_color(theme.bar_bg(), theme.fg(), 0.36);
                ui.visuals_mut().selection.bg_fill = mix_color(theme.bar_bg(), theme.accent(), 0.85);
                ui.visuals_mut().slider_trailing_fill = true;

                // 主题
                ui.horizontal(|ui| {
                    ui.add_sized([42.0, 20.0], egui::Label::new("主题"));
                    for t in [ReaderTheme::Paper, ReaderTheme::Warm, ReaderTheme::Green, ReaderTheme::Dark] {
                        if ui.selectable_label(theme == t, t.name()).clicked() {
                            action = Action::SetTheme(t);
                        }
                    }
                });
                // 字体
                ui.horizontal(|ui| {
                    ui.add_sized([42.0, 20.0], egui::Label::new("字体"));
                    ui.horizontal_wrapped(|ui| {
                        for &fi in crate::fonts::available() {
                            if ui
                                .selectable_label(fi == font_idx, crate::fonts::name(fi))
                                .clicked()
                            {
                                action = Action::SetFont(fi);
                            }
                        }
                    });
                });
                // 字号
                ui.horizontal(|ui| {
                    ui.add_sized([42.0, 20.0], egui::Label::new("字号"));
                    if ui.button("A-").clicked() {
                        set_font_size = (set_font_size - 1.0).max(14.0);
                    }
                    ui.add(
                        egui::Slider::new(&mut set_font_size, 14.0..=30.0)
                            .step_by(1.0)
                            .show_value(false),
                    );
                    if ui.button("A+").clicked() {
                        set_font_size = (set_font_size + 1.0).min(30.0);
                    }
                    ui.add_sized([34.0, 20.0], egui::Label::new(format!("{:.0}", set_font_size)));
                });
                // 行距
                ui.horizontal(|ui| {
                    ui.add_sized([42.0, 20.0], egui::Label::new("行距"));
                    ui.add(
                        egui::Slider::new(
                            &mut set_line_spacing,
                            session::LINE_SPACING_MIN..=session::LINE_SPACING_MAX,
                        )
                        .step_by(0.05)
                        .show_value(false),
                    );
                    ui.label(format!("{:.2}", set_line_spacing));
                });
                // 边距
                ui.horizontal(|ui| {
                    ui.add_sized([42.0, 20.0], egui::Label::new("边距"));
                    ui.add(
                        egui::Slider::new(&mut set_margin, session::MARGIN_MIN..=session::MARGIN_MAX)
                            .step_by(2.0)
                            .show_value(false),
                    );
                    ui.label(format!("{:.0}", set_margin));
                });
            });
        }
        if set_font_size != self.font_size {
            self.font_size = set_font_size;
            prefs_dirty = true;
        }
        if set_line_spacing != self.line_spacing {
            self.line_spacing = set_line_spacing;
            prefs_dirty = true;
        }
        if set_margin != self.margin {
            self.margin = set_margin;
            prefs_dirty = true;
        }

        // 错误状态：居中「重试」按钮
        let is_error = self
            .reader
            .as_ref()
            .is_some_and(|r| matches!(r.status, ReaderStatus::Error(_)));
        if is_error {
            let btn_rect = egui::Rect::from_center_size(
                full_rect.center() + egui::vec2(0.0, 64.0),
                egui::vec2(96.0, 32.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(btn_rect), |ui| {
                if ui.button("重试").clicked() {
                    action = Action::Retry;
                }
            });
        }

        // ---- 应用动作 ----
        match action {
            Action::None => {}
            Action::Back => {
                self.reader = None;
                self.reader_gen += 1;
                self.reload_shelf(ctx);
            }
            Action::Goto(i, target) => {
                if let Some(r) = &mut self.reader {
                    r.report_after_load = true;
                }
                self.load_chapter(ctx, i, target);
            }
            Action::SetFont(idx) => {
                if idx != self.font && crate::fonts::available().contains(&idx) {
                    self.font = idx;
                    crate::fonts::apply(ctx, idx);
                    prefs_dirty = true;
                }
            }
            Action::SetTheme(t) => {
                if self.theme != t {
                    self.theme = t;
                    prefs_dirty = true;
                }
            }
            Action::ToggleControls => {
                if let Some(r) = &mut self.reader {
                    r.controls = !r.controls;
                }
            }
            Action::Retry => {
                let retry: Option<(bool, usize, BookItem)> = self.reader.as_ref().map(|r| {
                    (r.toc.is_empty(), r.current.unwrap_or(0), r.book.clone())
                });
                match retry {
                    Some((true, _, book)) => self.open_book(ctx, book),
                    Some((false, i, _)) => {
                        let ratio = self
                            .reader
                            .as_ref()
                            .and_then(|r| {
                                r.layout.as_ref().and_then(|l| {
                                    if l.pages.is_empty() || l.galley.rows.is_empty() {
                                        None
                                    } else {
                                        let (s, _) = l.pages[r.page.min(l.pages.len() - 1)];
                                        Some(s as f32 / l.galley.rows.len() as f32)
                                    }
                                })
                            })
                            .unwrap_or(0.0);
                        self.load_chapter(ctx, i, PendingPage::KeepRatio(ratio));
                    }
                    None => {}
                }
            }
        }
        if prefs_dirty {
            self.persist_prefs();
        }
    }
}
