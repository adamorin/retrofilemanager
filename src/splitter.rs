//! A movable divider between two areas.
//!
//! The position is a share of the available space, and only dragging the divider changes it.
//! `egui`'s resizable panels take on the size of their contents after every frame instead, so a
//! pane whose contents do not quite fit grows by itself while nothing is pressed.

use eframe::egui::{CursorIcon, Id, Pos2, Rect, Sense, Ui, UiBuilder, emath::GuiRounding, pos2, vec2};

use crate::theme::pal;

#[derive(Clone, Copy)]
pub struct Splitter {
    pub id: Id,
    /// True: the areas are side by side. False: one above the other.
    pub side_by_side: bool,
    /// Width of the space between the areas.
    pub gap: f32,
    /// Smallest size of the first and second area.
    pub min: [f32; 2],
}

impl Splitter {
    /// Size of the first area. In a window that is too small for both minimums, both shrink.
    fn first(&self, total: f32, share: f32) -> f32 {
        let room = (total - self.gap).max(0.0);
        let min = self.min[0] + self.min[1];
        if room < min {
            return room * self.min[0] / min;
        }
        (room * share).clamp(self.min[0], room - self.min[1])
    }

    /// Fill the available space. `add` draws the area with the given number, 0 or 1.
    pub fn show(&self, ui: &mut Ui, share: &mut f32, mut add: impl FnMut(&mut Ui, usize)) {
        let full = ui.available_rect_before_wrap().round_ui();
        let (start, total) = if self.side_by_side { (full.min.x, full.width()) } else { (full.min.y, full.height()) };

        // Read the drag before drawing, so that the contents follow the pointer without delay.
        if let Some(r) = ui.ctx().read_response(self.id)
            && (r.dragged() || r.drag_stopped())
            && let Some(p) = r.interact_pointer_pos()
        {
            let along = |p: Pos2| if self.side_by_side { p.x } else { p.y };
            // Where the divider was grabbed, so that it does not jump to the pointer.
            let offset_id = self.id.with("grab");
            if r.drag_started() {
                let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                let offset = along(from) - start - self.first(total, *share);
                ui.data_mut(|d| d.insert_temp(offset_id, offset));
            }
            let offset = ui.data(|d| d.get_temp::<f32>(offset_id)).unwrap_or(0.0);
            let room = (total - self.gap).max(1.0);
            // Keep the visible position, not one beyond the limits.
            *share = self.first(total, (along(p) - offset - start) / room) / room;
        }

        let a = start + self.first(total, *share);
        let b = a + self.gap;
        let (first, second, gap) = if self.side_by_side {
            (
                Rect::from_min_max(full.min, pos2(a, full.max.y)),
                Rect::from_min_max(pos2(b, full.min.y), full.max),
                Rect::from_min_max(pos2(a, full.min.y), pos2(b, full.max.y)),
            )
        } else {
            (
                Rect::from_min_max(full.min, pos2(full.max.x, a)),
                Rect::from_min_max(pos2(full.min.x, b), full.max),
                Rect::from_min_max(pos2(full.min.x, a), pos2(full.max.x, b)),
            )
        };

        for (i, rect) in [first, second].into_iter().enumerate() {
            // Contents that do not fit are cut off. They cannot push the divider.
            let rect = rect.round_ui();
            let mut child = ui.new_child(UiBuilder::new().id_salt((self.id, i)).max_rect(rect));
            child.shrink_clip_rect(rect);
            add(&mut child, i);
        }
        ui.advance_cursor_after_rect(full);

        // After the contents, so that they do not cover the edges of the handle.
        let grab = if self.side_by_side { gap.expand2(vec2(2.0, 0.0)) } else { gap.expand2(vec2(0.0, 2.0)) };
        let r = ui.interact(grab, self.id, Sense::drag());
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(if self.side_by_side { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
            ui.painter().rect_filled(gap.shrink(1.0), 0.0, pal().accent);
        }
    }
}
