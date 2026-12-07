//! The Windows 3.1 look: colours, fonts, bevels and hand-drawn icons.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    Response, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, pos2, vec2,
};

use crate::fsutil::{DriveKind, Entry};

pub const GRAY: Color32 = Color32::from_rgb(0xC0, 0xC0, 0xC0);
pub const DARK: Color32 = Color32::from_rgb(0x80, 0x80, 0x80);
pub const WHITE: Color32 = Color32::WHITE;
pub const BLACK: Color32 = Color32::BLACK;
pub const NAVY: Color32 = Color32::from_rgb(0x00, 0x00, 0x80);
pub const YELLOW: Color32 = Color32::from_rgb(0xFF, 0xFF, 0x80);
pub const OLIVE: Color32 = Color32::from_rgb(0x80, 0x80, 0x00);
pub const MAROON: Color32 = Color32::from_rgb(0x80, 0x00, 0x00);
pub const GREEN: Color32 = Color32::from_rgb(0x00, 0x80, 0x00);
pub const BLUE: Color32 = Color32::from_rgb(0x00, 0x00, 0xFF);
pub const PURPLE: Color32 = Color32::from_rgb(0x80, 0x00, 0x80);

pub const ROW_H: f32 = 18.0;

pub fn apply(ctx: &egui::Context) {
    // Fonts: prefer "Microsoft Sans Serif", the TrueType successor of MS Sans Serif.
    let mut fonts = FontDefinitions::default();
    let candidates = [
        r"C:\Windows\Fonts\micross.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
    ];
    for c in candidates {
        if let Ok(bytes) = std::fs::read(c) {
            fonts
                .font_data
                .insert("win31".into(), std::sync::Arc::new(FontData::from_owned(bytes)));
            for fam in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().insert(0, "win31".into());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);

    ctx.global_style_mut(|style| {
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
        style.spacing.button_padding = vec2(6.0, 2.0);
        style.spacing.menu_margin = egui::Margin::same(2);
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.spacing.scroll.bar_width = 14.0;
        style.interaction.selectable_labels = false;

        let v = &mut style.visuals;
        v.dark_mode = false;
        v.override_text_color = Some(BLACK);
        v.panel_fill = GRAY;
        v.window_fill = GRAY;
        v.window_stroke = Stroke::new(1.0, BLACK);
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.window_shadow = egui::Shadow::NONE;
        v.popup_shadow = egui::Shadow::NONE;
        v.extreme_bg_color = WHITE;
        v.faint_bg_color = Color32::from_rgb(0xE0, 0xE0, 0xE0);
        v.text_edit_bg_color = Some(WHITE);
        v.selection.bg_fill = NAVY;
        v.selection.stroke = Stroke::new(1.0, WHITE);
        v.hyperlink_color = BLUE;
        v.striped = false;

        let w = &mut v.widgets;
        for wv in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            wv.corner_radius = CornerRadius::ZERO;
            wv.expansion = 0.0;
            wv.fg_stroke = Stroke::new(1.0, BLACK);
        }
        w.noninteractive.bg_fill = GRAY;
        w.noninteractive.weak_bg_fill = GRAY;
        w.noninteractive.bg_stroke = Stroke::new(1.0, DARK);
        w.inactive.bg_fill = GRAY;
        w.inactive.weak_bg_fill = GRAY;
        w.inactive.bg_stroke = Stroke::new(1.0, DARK);
        w.hovered.bg_fill = Color32::from_rgb(0xD0, 0xD0, 0xD0);
        w.hovered.weak_bg_fill = Color32::from_rgb(0xD0, 0xD0, 0xD0);
        w.hovered.bg_stroke = Stroke::new(1.0, BLACK);
        w.active.bg_fill = DARK;
        w.active.weak_bg_fill = DARK;
        w.active.bg_stroke = Stroke::new(1.0, BLACK);
        w.open.bg_fill = NAVY;
        w.open.weak_bg_fill = NAVY;
        w.open.fg_stroke = Stroke::new(1.0, WHITE);
        w.open.bg_stroke = Stroke::new(1.0, BLACK);
    });
}

/// Classic 3D bevel. `raised = false` draws it sunken.
pub fn bevel(painter: &egui::Painter, rect: Rect, raised: bool) {
    let (tl, br) = if raised { (WHITE, DARK) } else { (DARK, WHITE) };
    let r = rect.shrink(0.5);
    painter.line_segment([r.left_bottom(), r.left_top()], Stroke::new(1.0, tl));
    painter.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, tl));
    painter.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, br));
    painter.line_segment([r.right_bottom(), r.left_bottom()], Stroke::new(1.0, br));
}

/// A Windows 3.1 push button. Returns the click response.
pub fn button(ui: &mut Ui, text: &str) -> Response {
    button_sized(ui, text, None, false)
}

pub fn button_sized(ui: &mut Ui, text: &str, min_width: Option<f32>, pressed: bool) -> Response {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, BLACK);
    let w = (galley.size().x + 16.0).max(min_width.unwrap_or(0.0));
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let down = pressed || resp.is_pointer_button_down_on();
        p.rect_filled(rect, 0.0, if pressed { Color32::from_rgb(0xD8, 0xD8, 0xD8) } else { GRAY });
        p.rect_stroke(rect, 0.0, Stroke::new(1.0, BLACK), StrokeKind::Inside);
        let inner = rect.shrink(1.0);
        bevel(p, inner, !down);
        if !down {
            // the thicker bottom-right shadow of 3.1 buttons
            let r = inner.shrink(1.0);
            p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, DARK));
            p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, DARK));
        }
        let off = if down { vec2(1.0, 1.0) } else { Vec2::ZERO };
        let pos = rect.center() - galley.size() / 2.0 + off;
        p.galley(pos, galley, BLACK);
        if resp.has_focus() {
            p.rect_stroke(rect.shrink(4.0), 0.0, Stroke::new(1.0, DARK), StrokeKind::Inside);
        }
    }
    resp
}

/// Navy (active) or white (inactive) caption bar, like a 3.1 MDI child window.
pub fn caption(ui: &mut Ui, text: &str, active: bool) -> Rect {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
    let p = ui.painter();
    let (bg, fg) = if active { (NAVY, WHITE) } else { (WHITE, BLACK) };
    p.rect_filled(rect, 0.0, bg);
    p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0, BLACK));
    // Long paths are shortened from the left ("...\folder\*.*") so the end stays visible.
    let room = (rect.width() - 52.0).max(10.0);
    let font = FontId::proportional(13.0);
    let mut shown = text.to_string();
    let mut galley = p.layout_no_wrap(shown.clone(), font.clone(), fg);
    let chars: Vec<char> = text.chars().collect();
    let mut cut = 0;
    while galley.size().x > room && cut < chars.len() {
        cut += 1;
        shown = format!("...{}", chars[cut..].iter().collect::<String>());
        galley = p.layout_no_wrap(shown.clone(), font.clone(), fg);
    }
    p.galley(rect.center() - galley.size() / 2.0, galley, fg);
    // The system-menu box on the left.
    let sys = Rect::from_min_size(rect.min + vec2(2.0, 2.0), vec2(18.0, 15.0));
    p.rect_filled(sys, 0.0, GRAY);
    p.rect_stroke(sys, 0.0, Stroke::new(1.0, BLACK), StrokeKind::Inside);
    let bar = Rect::from_center_size(sys.center(), vec2(10.0, 3.0));
    p.rect_filled(bar, 0.0, WHITE);
    p.rect_stroke(bar, 0.0, Stroke::new(1.0, BLACK), StrokeKind::Outside);
    rect
}

// ---------------------------------------------------------------- icons

fn poly(p: &egui::Painter, pts: Vec<Pos2>, fill: Color32) {
    p.add(Shape::convex_polygon(pts, fill, Stroke::new(1.0, BLACK)));
}

/// Folder icon in a 16x16 box at `r.min`. `open` draws the open folder used for the current dir.
pub fn folder_icon(p: &egui::Painter, r: Rect, open: bool) {
    let o = r.min;
    if open {
        poly(p, vec![o + vec2(1.0, 3.0), o + vec2(6.0, 3.0), o + vec2(7.0, 5.0), o + vec2(13.0, 5.0), o + vec2(13.0, 13.0), o + vec2(1.0, 13.0)], OLIVE);
        poly(p, vec![o + vec2(4.0, 7.0), o + vec2(16.0, 7.0), o + vec2(13.0, 13.0), o + vec2(1.0, 13.0)], YELLOW);
    } else {
        poly(p, vec![o + vec2(1.0, 3.0), o + vec2(6.0, 3.0), o + vec2(7.0, 5.0), o + vec2(1.0, 5.0)], YELLOW);
        p.rect(
            Rect::from_min_max(o + vec2(1.0, 5.0), o + vec2(15.0, 13.0)),
            0.0,
            YELLOW,
            Stroke::new(1.0, BLACK),
            StrokeKind::Inside,
        );
    }
}

/// Document / program icon.
pub fn file_icon(p: &egui::Painter, r: Rect, entry: &Entry) {
    let o = r.min;
    if entry.is_program() {
        // A tiny application window
        let w = Rect::from_min_max(o + vec2(1.0, 3.0), o + vec2(15.0, 14.0));
        p.rect(w, 0.0, WHITE, Stroke::new(1.0, BLACK), StrokeKind::Inside);
        p.rect_filled(Rect::from_min_max(w.min + vec2(1.0, 1.0), pos2(w.max.x - 1.0, w.min.y + 4.0)), 0.0, NAVY);
        return;
    }
    let pts = vec![o + vec2(3.0, 1.0), o + vec2(10.0, 1.0), o + vec2(13.0, 4.0), o + vec2(13.0, 15.0), o + vec2(3.0, 15.0)];
    poly(p, pts, WHITE);
    p.line_segment([o + vec2(10.0, 1.0), o + vec2(10.0, 4.0)], Stroke::new(1.0, BLACK));
    p.line_segment([o + vec2(10.0, 4.0), o + vec2(13.0, 4.0)], Stroke::new(1.0, BLACK));
    if entry.is_document() {
        for y in [6.0, 8.0, 10.0, 12.0] {
            p.line_segment([o + vec2(5.0, y), o + vec2(11.0, y)], Stroke::new(1.0, DARK));
        }
    }
}

/// Up-arrow icon for the ".." entry.
pub fn up_icon(p: &egui::Painter, r: Rect) {
    let o = r.min;
    poly(p, vec![o + vec2(8.0, 2.0), o + vec2(14.0, 8.0), o + vec2(2.0, 8.0)], WHITE);
    p.rect(
        Rect::from_min_max(o + vec2(6.0, 8.0), o + vec2(10.0, 14.0)),
        0.0,
        WHITE,
        Stroke::new(1.0, BLACK),
        StrokeKind::Inside,
    );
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

/// Drive icon in a 22x14 box.
pub fn drive_icon(p: &egui::Painter, r: Rect, kind: DriveKind) {
    let o = r.min;
    match kind {
        DriveKind::CdRom => {
            let c = r.center();
            p.circle(c, 6.0, Color32::from_rgb(0xE0, 0xE0, 0xE0), Stroke::new(1.0, BLACK));
            p.circle(c, 1.5, GRAY, Stroke::new(1.0, BLACK));
        }
        DriveKind::Network => {
            let b = Rect::from_min_max(o + vec2(3.0, 1.0), o + vec2(19.0, 8.0));
            p.rect(b, 0.0, GRAY, Stroke::new(1.0, BLACK), StrokeKind::Inside);
            p.rect_filled(Rect::from_min_size(o + vec2(15.0, 4.0), vec2(2.0, 2.0)), 0.0, GREEN);
            p.line_segment([o + vec2(11.0, 8.0), o + vec2(11.0, 12.0)], Stroke::new(1.0, BLACK));
            p.line_segment([o + vec2(3.0, 12.0), o + vec2(19.0, 12.0)], Stroke::new(1.5, BLACK));
        }
        DriveKind::Removable => {
            let b = Rect::from_min_max(o + vec2(2.0, 3.0), o + vec2(20.0, 11.0));
            p.rect(b, 0.0, GRAY, Stroke::new(1.0, BLACK), StrokeKind::Inside);
            p.line_segment([o + vec2(5.0, 7.0), o + vec2(14.0, 7.0)], Stroke::new(2.0, BLACK));
        }
        _ => {
            let b = Rect::from_min_max(o + vec2(2.0, 3.0), o + vec2(20.0, 11.0));
            p.rect(b, 0.0, GRAY, Stroke::new(1.0, BLACK), StrokeKind::Inside);
            p.line_segment([b.left_top() + vec2(1.0, 1.0), b.right_top() + vec2(-1.0, 1.0)], Stroke::new(1.0, WHITE));
            p.rect_filled(Rect::from_min_size(o + vec2(15.0, 7.0), vec2(3.0, 2.0)), 0.0, Color32::from_rgb(0, 0xFF, 0));
        }
    }
}

/// The +/- box used in the tree.
pub fn expander(p: &egui::Painter, center: Pos2, expanded: bool) {
    let r = Rect::from_center_size(center, vec2(9.0, 9.0));
    p.rect(r, 0.0, WHITE, Stroke::new(1.0, DARK), StrokeKind::Inside);
    p.line_segment([center - vec2(2.0, 0.0), center + vec2(3.0, 0.0)], Stroke::new(1.0, BLACK));
    if !expanded {
        p.line_segment([center - vec2(0.0, 2.0), center + vec2(0.0, 3.0)], Stroke::new(1.0, BLACK));
    }
}

/// Dotted focus rectangle.
pub fn focus_rect(p: &egui::Painter, r: Rect, color: Color32) {
    let r = r.shrink(0.5);
    let mut x = r.min.x;
    while x < r.max.x {
        p.line_segment([pos2(x, r.min.y), pos2((x + 1.0).min(r.max.x), r.min.y)], Stroke::new(1.0, color));
        p.line_segment([pos2(x, r.max.y), pos2((x + 1.0).min(r.max.x), r.max.y)], Stroke::new(1.0, color));
        x += 2.0;
    }
    let mut y = r.min.y;
    while y < r.max.y {
        p.line_segment([pos2(r.min.x, y), pos2(r.min.x, (y + 1.0).min(r.max.y))], Stroke::new(1.0, color));
        p.line_segment([pos2(r.max.x, y), pos2(r.max.x, (y + 1.0).min(r.max.y))], Stroke::new(1.0, color));
        y += 2.0;
    }
}
