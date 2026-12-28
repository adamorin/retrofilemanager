//! Skins. All colours, fonts, metrics and hand-drawn widgets live here, so the
//! rest of the UI asks for a *role* (`pal().content`) and never for a colour.

use std::cell::Cell;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Id,
    Margin, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, pos2, vec2,
};

use crate::fsutil::{DriveKind, Entry};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Skin {
    /// Windows 3.11 File Manager.
    Classic,
    /// Flat, rounded, light.
    Modern,
}

/// The colours and metrics of one skin, named by role.
pub struct Palette {
    pub skin: Skin,
    /// Window chrome: toolbar, status bar, pane frames, dialogs.
    pub face: Color32,
    /// Area behind the panes.
    pub workspace: Color32,
    pub menu_bar: Color32,
    /// Background of the tree and the contents list.
    pub content: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    /// Outlines of panes, dialogs and lists.
    pub edge: Color32,
    /// Quiet lines: separators, tree branches.
    pub line: Color32,
    /// Outlines of icons.
    pub ink: Color32,
    pub accent: Color32,
    pub sel_bg: Color32,
    pub sel_text: Color32,
    /// Selection in a pane or list that does not have the focus.
    pub sel_idle: Color32,
    pub hover: Color32,
    pub caption_bg: Color32,
    pub caption_text: Color32,
    pub caption_idle_bg: Color32,
    pub caption_idle_text: Color32,
    pub tooltip: Color32,
    pub folder: Color32,
    pub folder_back: Color32,
    pub pin: Color32,
    pub error: Color32,
    pub cmp_only: Color32,
    pub cmp_newer: Color32,
    pub cmp_older: Color32,
    pub cmp_differs: Color32,
    pub radius: u8,
    pub row_h: f32,
    pub button_h: f32,
    pub caption_h: f32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

static CLASSIC: Palette = Palette {
    skin: Skin::Classic,
    face: rgb(0xC0C0C0),
    workspace: rgb(0x808080),
    menu_bar: rgb(0xFFFFFF),
    content: rgb(0xFFFFFF),
    text: rgb(0x000000),
    text_dim: rgb(0x808080),
    edge: rgb(0x000000),
    line: rgb(0x808080),
    ink: rgb(0x000000),
    accent: rgb(0x000080),
    sel_bg: rgb(0x000080),
    sel_text: rgb(0xFFFFFF),
    sel_idle: rgb(0xC8C8C8),
    hover: rgb(0xFFFFFF),
    caption_bg: rgb(0x000080),
    caption_text: rgb(0xFFFFFF),
    caption_idle_bg: rgb(0xFFFFFF),
    caption_idle_text: rgb(0x000000),
    tooltip: rgb(0xFFFFE1),
    folder: rgb(0xFFFF80),
    folder_back: rgb(0x808000),
    pin: rgb(0x800000),
    error: rgb(0x800000),
    cmp_only: rgb(0x0000FF),
    cmp_newer: rgb(0x008000),
    cmp_older: rgb(0x800000),
    cmp_differs: rgb(0x800080),
    radius: 0,
    row_h: 18.0,
    button_h: 22.0,
    caption_h: 20.0,
};

static MODERN: Palette = Palette {
    skin: Skin::Modern,
    face: rgb(0xF7F8FA),
    workspace: rgb(0xE9ECF0),
    menu_bar: rgb(0xF7F8FA),
    content: rgb(0xFFFFFF),
    text: rgb(0x1B1F24),
    text_dim: rgb(0x626B75),
    edge: rgb(0xCDD3DA),
    line: rgb(0xE1E5EA),
    ink: rgb(0x6B7683),
    accent: rgb(0x0F6CBD),
    sel_bg: rgb(0xCFE4F7),
    sel_text: rgb(0x1B1F24),
    sel_idle: rgb(0xE6E9ED),
    hover: rgb(0xF0F5FA),
    caption_bg: rgb(0xDCEBF9),
    caption_text: rgb(0x0B4A82),
    caption_idle_bg: rgb(0xF7F8FA),
    caption_idle_text: rgb(0x626B75),
    tooltip: rgb(0xFFFFFF),
    folder: rgb(0xFFCF57),
    folder_back: rgb(0xE5A52B),
    pin: rgb(0x0F6CBD),
    error: rgb(0xB3261E),
    cmp_only: rgb(0x0F5FB0),
    cmp_newer: rgb(0x107C10),
    cmp_older: rgb(0xB3261E),
    cmp_differs: rgb(0x7A3FA8),
    radius: 4,
    row_h: 24.0,
    button_h: 26.0,
    caption_h: 26.0,
};

thread_local! {
    // egui draws on one thread, so the current skin does not need locking.
    static CURRENT: Cell<&'static Palette> = const { Cell::new(&CLASSIC) };
}

/// The palette of the current skin.
pub fn pal() -> &'static Palette {
    CURRENT.with(|c| c.get())
}

pub fn font() -> FontId {
    FontId::proportional(13.0)
}

pub fn edge() -> Stroke {
    Stroke::new(1.0, pal().edge)
}

fn is_modern() -> bool {
    pal().skin == Skin::Modern
}

/// Switch skin. Call at the start of a frame so that no frame mixes two skins.
pub fn apply(ctx: &egui::Context, skin: Skin) {
    CURRENT.with(|c| {
        c.set(match skin {
            Skin::Classic => &CLASSIC,
            Skin::Modern => &MODERN,
        })
    });
    let c = pal();
    let modern = is_modern();

    // Classic prefers "Microsoft Sans Serif", the TrueType successor of MS Sans Serif.
    let candidates: &[&str] = if modern {
        &[r"C:\Windows\Fonts\segoeui.ttf", r"C:\Windows\Fonts\tahoma.ttf"]
    } else {
        &[r"C:\Windows\Fonts\micross.ttf", r"C:\Windows\Fonts\tahoma.ttf", r"C:\Windows\Fonts\segoeui.ttf"]
    };
    let mut fonts = FontDefinitions::default();
    if let Some(bytes) = candidates.iter().find_map(|f| std::fs::read(f).ok()) {
        let name = if modern { "modern" } else { "classic" };
        fonts.font_data.insert(name.into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        for fam in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(fam).or_default().insert(0, name.into());
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);

    ctx.global_style_mut(|style| {
        // Start from scratch: nothing of the previous skin may linger.
        *style = egui::Style { visuals: egui::Visuals::light(), ..Default::default() };
        use TextStyle::*;
        style.text_styles = [
            (Heading, FontId::proportional(15.0)),
            (Body, FontId::proportional(13.0)),
            (Monospace, FontId::monospace(13.0)),
            (Button, FontId::proportional(13.0)),
            (Small, FontId::proportional(11.0)),
        ]
        .into();
        style.spacing.item_spacing = vec2(6.0, 3.0);
        style.spacing.button_padding = if modern { vec2(8.0, 4.0) } else { vec2(6.0, 2.0) };
        style.spacing.menu_margin = Margin::same(if modern { 5 } else { 2 });
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.spacing.scroll.bar_width = if modern { 8.0 } else { 14.0 };
        style.interaction.selectable_labels = false;

        let radius = CornerRadius::same(c.radius);
        let window_radius = CornerRadius::same(c.radius * 2);
        let v = &mut style.visuals;
        v.override_text_color = Some(c.text);
        v.panel_fill = c.face;
        v.window_fill = if modern { c.content } else { c.face };
        v.window_stroke = edge();
        v.window_corner_radius = window_radius;
        v.menu_corner_radius = window_radius;
        let shadow = if modern {
            egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(36) }
        } else {
            egui::Shadow::NONE
        };
        v.window_shadow = shadow;
        v.popup_shadow = shadow;
        v.extreme_bg_color = c.content;
        v.faint_bg_color = c.sel_idle;
        v.text_edit_bg_color = Some(c.content);
        v.selection.bg_fill = c.sel_bg;
        v.selection.stroke = Stroke::new(1.0, c.sel_text);
        v.hyperlink_color = c.cmp_only;
        v.striped = false;

        let w = &mut v.widgets;
        for wv in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            wv.corner_radius = radius;
            wv.expansion = 0.0;
            wv.fg_stroke = Stroke::new(1.0, c.text);
        }
        let mut set = |i: usize, fill: Color32, stroke: Color32| {
            let wv = match i {
                0 => &mut w.noninteractive,
                1 => &mut w.inactive,
                2 => &mut w.hovered,
                3 => &mut w.active,
                _ => &mut w.open,
            };
            wv.bg_fill = fill;
            wv.weak_bg_fill = fill;
            wv.bg_stroke = Stroke::new(1.0, stroke);
        };
        if modern {
            set(0, c.face, c.line);
            set(1, rgb(0xC4CBD3), c.edge);
            set(2, rgb(0xDCEBF9), rgb(0xA9C8E6));
            set(3, c.sel_bg, c.accent);
            set(4, c.sel_bg, c.edge);
        } else {
            set(0, c.face, c.line);
            set(1, c.face, c.line);
            set(2, rgb(0xD0D0D0), c.edge);
            set(3, rgb(0x808080), c.edge);
            set(4, c.accent, c.edge);
            w.open.fg_stroke = Stroke::new(1.0, rgb(0xFFFFFF));
        }
    });
}

// ---------------------------------------------------------------- frames

/// Frame around one directory pane.
pub fn pane_frame() -> Frame {
    let m = if is_modern() { 5 } else { 3 };
    Frame::new()
        .fill(pal().face)
        .stroke(edge())
        .corner_radius(CornerRadius::same(pal().radius * 2))
        .inner_margin(Margin::same(m))
}

/// Frame around the tree and the contents list.
pub fn content_frame() -> Frame {
    Frame::new()
        .fill(pal().content)
        .stroke(edge())
        .corner_radius(CornerRadius::same(pal().radius))
        .inner_margin(Margin::same(1))
}

/// Classic 3D bevel; nothing in the Modern skin. `raised = false` draws it sunken.
pub fn bevel(painter: &egui::Painter, rect: Rect, raised: bool) {
    if is_modern() {
        return;
    }
    let (light, dark) = (rgb(0xFFFFFF), rgb(0x808080));
    let (tl, br) = if raised { (light, dark) } else { (dark, light) };
    let r = rect.shrink(0.5);
    painter.line_segment([r.left_bottom(), r.left_top()], Stroke::new(1.0, tl));
    painter.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, tl));
    painter.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, br));
    painter.line_segment([r.right_bottom(), r.left_bottom()], Stroke::new(1.0, br));
}

/// Outline shown on whatever a drag would drop onto.
pub fn drop_outline(p: &egui::Painter, r: Rect) {
    let color = if is_modern() { pal().accent } else { pal().edge };
    p.rect_stroke(r, pal().radius as f32, Stroke::new(2.0, color), StrokeKind::Inside);
}

/// Marks the drive the pane is showing.
pub fn drive_highlight(p: &egui::Painter, rect: Rect) {
    if is_modern() {
        p.rect_filled(rect, pal().radius as f32, pal().sel_bg);
    } else {
        p.rect_stroke(rect, 0.0, edge(), StrokeKind::Inside);
        bevel(p, rect.shrink(1.0), false);
    }
}

/// Background of one column header.
pub fn header_cell(p: &egui::Painter, rect: Rect, resp: &Response) {
    let c = pal();
    if is_modern() {
        p.rect_filled(rect, 0.0, if resp.hovered() { c.hover } else { c.content });
        p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, c.line));
        p.line_segment([rect.right_top() + vec2(0.0, 5.0), rect.right_bottom() - vec2(0.0, 5.0)], Stroke::new(1.0, c.line));
    } else {
        p.rect_filled(rect, 0.0, c.face);
        bevel(p, rect, !resp.is_pointer_button_down_on());
        p.line_segment([rect.right_top(), rect.right_bottom()], Stroke::new(1.0, c.line));
    }
}

/// Background of a list or tree row.
pub fn row_background(p: &egui::Painter, rect: Rect, selected: bool, active: bool, hovered: bool) {
    let c = pal();
    let fill = match (selected, active) {
        (true, true) => c.sel_bg,
        (true, false) => c.sel_idle,
        _ if hovered && is_modern() => c.hover,
        _ => return,
    };
    let r = if is_modern() { rect.shrink2(vec2(2.0, 1.0)) } else { rect };
    p.rect_filled(r, c.radius as f32, fill);
}

// ---------------------------------------------------------------- widgets

pub fn button(ui: &mut Ui, text: &str) -> Response {
    button_sized(ui, text, None, false)
}

/// A push button. `pressed` draws it latched down, for toggles.
pub fn button_sized(ui: &mut Ui, text: &str, min_width: Option<f32>, pressed: bool) -> Response {
    let c = pal();
    let galley = ui.painter().layout_no_wrap(text.to_string(), font(), c.text);
    let w = (galley.size().x + 16.0).max(min_width.unwrap_or(0.0));
    let (rect, resp) = ui.allocate_exact_size(vec2(w, c.button_h), Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = ui.painter();
    let down = pressed || resp.is_pointer_button_down_on();
    if is_modern() {
        let (fill, stroke) = if down {
            (c.sel_bg, c.accent)
        } else if resp.hovered() {
            (c.hover, rgb(0xA9C8E6))
        } else {
            (c.content, c.edge)
        };
        p.rect(rect, c.radius as f32, fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
        p.galley(rect.center() - galley.size() / 2.0, galley, c.text);
        return resp;
    }
    p.rect_filled(rect, 0.0, if pressed { rgb(0xD8D8D8) } else { c.face });
    p.rect_stroke(rect, 0.0, edge(), StrokeKind::Inside);
    let inner = rect.shrink(1.0);
    bevel(p, inner, !down);
    if !down {
        // the thicker bottom-right shadow of 3.1 buttons
        let r = inner.shrink(1.0);
        p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, c.line));
        p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, c.line));
    }
    let off = if down { vec2(1.0, 1.0) } else { Vec2::ZERO };
    p.galley(rect.center() - galley.size() / 2.0 + off, galley, c.text);
    if resp.has_focus() {
        p.rect_stroke(rect.shrink(4.0), 0.0, Stroke::new(1.0, c.line), StrokeKind::Inside);
    }
    resp
}

/// How a pane's caption names its folder.
pub fn folder_title(path: &str) -> String {
    if is_modern() { path.to_string() } else { format!("{}\\*.*", path.trim_end_matches('\\').to_uppercase()) }
}

/// Caption bar of a pane or dialog.
pub fn caption(ui: &mut Ui, text: &str, active: bool) -> Rect {
    let c = pal();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), c.caption_h), Sense::hover());
    let p = ui.painter();
    let (bg, fg) = if active { (c.caption_bg, c.caption_text) } else { (c.caption_idle_bg, c.caption_idle_text) };
    p.rect_filled(rect, c.radius as f32, bg);
    if !is_modern() {
        p.line_segment([rect.left_bottom(), rect.right_bottom()], edge());
    }
    // Long paths are shortened from the left ("...\folder\*.*") so the end stays visible.
    let room = (rect.width() - 52.0).max(10.0);
    let mut galley = p.layout_no_wrap(text.to_string(), font(), fg);
    let chars: Vec<char> = text.chars().collect();
    let mut cut = 0;
    while galley.size().x > room && cut < chars.len() {
        cut += 1;
        galley = p.layout_no_wrap(format!("...{}", chars[cut..].iter().collect::<String>()), font(), fg);
    }
    if is_modern() {
        p.galley(pos2(rect.min.x + 10.0, rect.center().y - galley.size().y / 2.0), galley, fg);
        return rect;
    }
    p.galley(rect.center() - galley.size() / 2.0, galley, fg);
    // The system-menu box on the left.
    let sys = Rect::from_min_size(rect.min + vec2(2.0, 2.0), vec2(18.0, 15.0));
    p.rect(sys, 0.0, c.face, edge(), StrokeKind::Inside);
    let bar = Rect::from_center_size(sys.center(), vec2(10.0, 3.0));
    p.rect(bar, 0.0, rgb(0xFFFFFF), edge(), StrokeKind::Outside);
    rect
}

/// The close box at the right end of a caption.
pub fn close_box(ui: &mut Ui, caption: Rect, id: Id) -> Response {
    let c = pal();
    let size = if is_modern() { vec2(22.0, 20.0) } else { vec2(18.0, 15.0) };
    let r = if is_modern() {
        Rect::from_center_size(pos2(caption.max.x - 14.0, caption.center().y), size)
    } else {
        Rect::from_min_size(pos2(caption.max.x - 20.0, caption.min.y + 2.0), size)
    };
    let resp = ui.interact(r, id, Sense::click());
    let p = ui.painter();
    let mut cross = Stroke::new(1.5, c.text);
    if is_modern() {
        cross = Stroke::new(1.2, c.text_dim);
        if resp.hovered() {
            p.rect_filled(r, c.radius as f32, c.error);
            cross.color = rgb(0xFFFFFF);
        }
    } else {
        p.rect(r, 0.0, c.face, edge(), StrokeKind::Inside);
        bevel(p, r.shrink(1.0), !resp.is_pointer_button_down_on());
    }
    let m = r.center();
    p.line_segment([m + vec2(-3.0, -3.0), m + vec2(3.0, 3.0)], cross);
    p.line_segment([m + vec2(-3.0, 3.0), m + vec2(3.0, -3.0)], cross);
    resp
}

/// Round "?" / "i" symbol of a dialog.
pub fn dialog_symbol(ui: &mut Ui, symbol: &str) {
    let c = pal();
    let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
    let (fill, stroke) = if is_modern() { (c.caption_bg, Stroke::NONE) } else { (c.content, edge()) };
    ui.painter().circle(r.center(), 14.0, fill, stroke);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, symbol, FontId::proportional(20.0), c.accent);
}

// ---------------------------------------------------------------- icons

fn ink() -> Stroke {
    Stroke::new(1.0, pal().ink)
}

fn poly(p: &egui::Painter, pts: Vec<Pos2>, fill: Color32) {
    p.add(Shape::convex_polygon(pts, fill, ink()));
}

/// Folder icon in a 16x16 box at `r.min`. `open` draws the open folder used for the current dir.
pub fn folder_icon(p: &egui::Painter, r: Rect, open: bool) {
    let c = pal();
    let o = r.min;
    if is_modern() {
        let back = Rect::from_min_max(o + vec2(1.0, 4.0), o + vec2(15.0, 13.5));
        p.rect_filled(Rect::from_min_max(o + vec2(1.0, 2.5), o + vec2(7.5, 7.0)), 1.5, c.folder_back);
        p.rect_filled(back, 1.5, c.folder_back);
        let top = if open { 7.5 } else { 5.5 };
        p.rect_filled(Rect::from_min_max(o + vec2(1.0, top), o + vec2(15.0, 13.5)), 1.5, c.folder);
    } else if open {
        poly(p, vec![o + vec2(1.0, 3.0), o + vec2(6.0, 3.0), o + vec2(7.0, 5.0), o + vec2(13.0, 5.0), o + vec2(13.0, 13.0), o + vec2(1.0, 13.0)], c.folder_back);
        poly(p, vec![o + vec2(4.0, 7.0), o + vec2(16.0, 7.0), o + vec2(13.0, 13.0), o + vec2(1.0, 13.0)], c.folder);
    } else {
        poly(p, vec![o + vec2(1.0, 3.0), o + vec2(6.0, 3.0), o + vec2(7.0, 5.0), o + vec2(1.0, 5.0)], c.folder);
        p.rect(Rect::from_min_max(o + vec2(1.0, 5.0), o + vec2(15.0, 13.0)), 0.0, c.folder, ink(), StrokeKind::Inside);
    }
}

/// Document / program icon.
pub fn file_icon(p: &egui::Painter, r: Rect, entry: &Entry) {
    let c = pal();
    let o = r.min;
    if entry.is_program() {
        // A tiny application window
        let w = Rect::from_min_max(o + vec2(1.0, 3.0), o + vec2(15.0, 14.0));
        p.rect(w, 0.0, c.content, ink(), StrokeKind::Inside);
        p.rect_filled(Rect::from_min_max(w.min + vec2(1.0, 1.0), pos2(w.max.x - 1.0, w.min.y + 4.0)), 0.0, c.accent);
        return;
    }
    let pts = vec![o + vec2(3.0, 1.0), o + vec2(10.0, 1.0), o + vec2(13.0, 4.0), o + vec2(13.0, 15.0), o + vec2(3.0, 15.0)];
    poly(p, pts, c.content);
    p.line_segment([o + vec2(10.0, 1.0), o + vec2(10.0, 4.0)], ink());
    p.line_segment([o + vec2(10.0, 4.0), o + vec2(13.0, 4.0)], ink());
    if entry.is_document() {
        for y in [6.0, 8.0, 10.0, 12.0] {
            p.line_segment([o + vec2(5.0, y), o + vec2(11.0, y)], Stroke::new(1.0, c.line));
        }
    }
}

/// Up-arrow icon for the ".." entry.
pub fn up_icon(p: &egui::Painter, r: Rect) {
    let c = pal();
    let o = r.min;
    if is_modern() {
        let s = Stroke::new(1.5, c.ink);
        p.line_segment([o + vec2(8.0, 3.0), o + vec2(8.0, 13.0)], s);
        p.line_segment([o + vec2(8.0, 3.0), o + vec2(4.0, 7.0)], s);
        p.line_segment([o + vec2(8.0, 3.0), o + vec2(12.0, 7.0)], s);
        return;
    }
    poly(p, vec![o + vec2(8.0, 2.0), o + vec2(14.0, 8.0), o + vec2(2.0, 8.0)], c.content);
    p.rect(Rect::from_min_max(o + vec2(6.0, 8.0), o + vec2(10.0, 14.0)), 0.0, c.content, ink(), StrokeKind::Inside);
}

pub fn entry_icon(p: &egui::Painter, r: Rect, e: &Entry) {
    if e.is_parent {
        up_icon(p, r)
    } else if e.is_dir {
        folder_icon(p, r, false)
    } else {
        file_icon(p, r, e)
    }
}

/// Thumbtack in a 12x12 box.
pub fn pin_icon(p: &egui::Painter, r: Rect, color: Color32) {
    let c = r.center();
    p.line_segment([c + vec2(-0.5, 1.5), c + vec2(-4.0, 5.0)], Stroke::new(1.2, color));
    p.line_segment([c + vec2(-3.0, -1.5), c + vec2(2.0, 3.5)], Stroke::new(2.0, color));
    p.line_segment([c + vec2(-0.5, 1.0), c + vec2(2.5, -2.0)], Stroke::new(3.0, color));
    p.line_segment([c + vec2(0.5, -4.0), c + vec2(4.5, 0.0)], Stroke::new(2.0, color));
}

/// Drive icon in a 22x14 box.
pub fn drive_icon(p: &egui::Painter, r: Rect, kind: DriveKind) {
    let c = pal();
    let o = r.min;
    let body = if is_modern() { rgb(0xDDE2E8) } else { c.face };
    let radius = c.radius as f32 / 2.0;
    match kind {
        DriveKind::CdRom => {
            let m = r.center();
            p.circle(m, 6.0, rgb(0xE0E0E0), ink());
            p.circle(m, 1.5, body, ink());
        }
        DriveKind::Network => {
            let b = Rect::from_min_max(o + vec2(3.0, 1.0), o + vec2(19.0, 8.0));
            p.rect(b, radius, body, ink(), StrokeKind::Inside);
            p.rect_filled(Rect::from_min_size(o + vec2(15.0, 4.0), vec2(2.0, 2.0)), 0.0, rgb(0x008000));
            p.line_segment([o + vec2(11.0, 8.0), o + vec2(11.0, 12.0)], ink());
            p.line_segment([o + vec2(3.0, 12.0), o + vec2(19.0, 12.0)], Stroke::new(1.5, c.ink));
        }
        DriveKind::Removable => {
            let b = Rect::from_min_max(o + vec2(2.0, 3.0), o + vec2(20.0, 11.0));
            p.rect(b, radius, body, ink(), StrokeKind::Inside);
            p.line_segment([o + vec2(5.0, 7.0), o + vec2(14.0, 7.0)], Stroke::new(2.0, c.ink));
        }
        _ => {
            let b = Rect::from_min_max(o + vec2(2.0, 3.0), o + vec2(20.0, 11.0));
            p.rect(b, radius, body, ink(), StrokeKind::Inside);
            if !is_modern() {
                p.line_segment([b.left_top() + vec2(1.0, 1.0), b.right_top() + vec2(-1.0, 1.0)], Stroke::new(1.0, rgb(0xFFFFFF)));
            }
            let led = if is_modern() { rgb(0x2EA043) } else { rgb(0x00FF00) };
            p.rect_filled(Rect::from_min_size(o + vec2(15.0, 7.0), vec2(3.0, 2.0)), 0.0, led);
        }
    }
}

/// Expand/collapse marker: a +/- box (Classic) or a chevron (Modern).
pub fn expander(p: &egui::Painter, center: Pos2, expanded: bool) {
    let c = pal();
    if is_modern() {
        let s = Stroke::new(1.3, c.text_dim);
        let (a, m, b) = if expanded {
            (vec2(-3.5, -1.5), vec2(0.0, 2.0), vec2(3.5, -1.5))
        } else {
            (vec2(-1.5, -3.5), vec2(2.0, 0.0), vec2(-1.5, 3.5))
        };
        p.line_segment([center + a, center + m], s);
        p.line_segment([center + m, center + b], s);
        return;
    }
    let r = Rect::from_center_size(center, vec2(9.0, 9.0));
    p.rect(r, 0.0, c.content, Stroke::new(1.0, c.line), StrokeKind::Inside);
    p.line_segment([center - vec2(2.0, 0.0), center + vec2(3.0, 0.0)], ink());
    if !expanded {
        p.line_segment([center - vec2(0.0, 2.0), center + vec2(0.0, 3.0)], ink());
    }
}

/// Keyboard cursor: dotted (Classic) or a thin accent outline (Modern).
pub fn focus_rect(p: &egui::Painter, r: Rect, selected: bool) {
    let c = pal();
    if is_modern() {
        p.rect_stroke(r.shrink2(vec2(2.0, 1.0)), c.radius as f32, Stroke::new(1.0, c.accent), StrokeKind::Inside);
        return;
    }
    let s = Stroke::new(1.0, if selected { c.sel_text } else { c.text });
    let r = r.shrink(0.5);
    let mut x = r.min.x;
    while x < r.max.x {
        p.line_segment([pos2(x, r.min.y), pos2((x + 1.0).min(r.max.x), r.min.y)], s);
        p.line_segment([pos2(x, r.max.y), pos2((x + 1.0).min(r.max.x), r.max.y)], s);
        x += 2.0;
    }
    let mut y = r.min.y;
    while y < r.max.y {
        p.line_segment([pos2(r.min.x, y), pos2(r.min.x, (y + 1.0).min(r.max.y))], s);
        p.line_segment([pos2(r.max.x, y), pos2(r.max.x, (y + 1.0).min(r.max.y))], s);
        y += 2.0;
    }
}
