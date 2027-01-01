//! Map pointer hits back to source offsets before applying editor actions.
use super::{Editor, Link, Tab, byte_at, edit_selection};
use crate::markdown;
use eframe::egui::{
    self, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditOutput,
};
impl Editor {
    pub(super) fn pointer_action(
        &mut self,
        ui: &Ui,
        mut output: TextEditOutput,
        tab: &mut Tab,
    ) -> Option<Link> {
        // Live hides padding. Keep clicks in that space inside the cell,
        // with a space on each side when typing into an empty cell.
        if output.response.clicked()
            && !output.response.changed()
            && let Some(range) = output.cursor_range.filter(|r| r.is_empty())
        {
            let text = &tab.note.text;
            let byte = byte_at(text, range.primary.index.0);
            if let Some(cell) = self.document.cell_content_at(text, byte) {
                let target = byte.clamp(cell.start, cell.end);
                if target != byte {
                    let cursor = CCursor::new(text[..target].chars().count());
                    output
                        .state
                        .cursor
                        .set_char_range(Some(CCursorRange::one(cursor)));
                    output.state.clone().store(ui.ctx(), output.response.id);
                    ui.ctx().request_repaint();
                }
            }
        }
        if output.response.hovered()
            && (!self.document.links.is_empty()
                || !self.document.tasks.is_empty()
                || !self.document.toggles.is_empty())
            && let Some(byte) = Self::hovered_byte(&output, &tab.note.text)
        {
            if let Some(toggle) = self.document.toggles.iter_mut().find(|t| t.marker == byte) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if output.response.clicked() {
                    toggle.collapsed = !toggle.collapsed;
                    if toggle.collapsed {
                        tab.folded.insert(toggle.key);
                    } else {
                        tab.folded.remove(&toggle.key);
                    }
                    self.layout = None;
                    ui.ctx().request_repaint();
                }
            } else if let Some(task) = self.document.tasks.iter().find(|task| task.contains(&byte))
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if output.response.clicked() {
                    let task = task.clone();
                    edit_selection(ui.ctx(), tab, |text, mut selection| {
                        let marker = &text[task.clone()];
                        let next = if matches!(marker, "[]" | "[ ]") {
                            "[x]"
                        } else {
                            "[ ]"
                        };
                        if marker.len() != next.len() {
                            let end = text[..task.end].chars().count();
                            selection.start += usize::from(selection.start >= end);
                            selection.end += usize::from(selection.end >= end);
                        }
                        text.replace_range(task, next);
                        selection
                    });
                    ui.ctx().request_repaint();
                }
            } else if let Some(link) = self
                .document
                .links
                .iter()
                .find(|link| link.label.contains(&byte))
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if output.response.clicked() {
                    return Some(link.clone());
                }
                let verb = if link.destination == markdown::Destination::Web {
                    "Open in browser"
                } else {
                    "Open note"
                };
                output
                    .response
                    .response
                    .on_hover_text(format!("{verb} · {}", link.target));
            }
        }
        None
    }

    fn hovered_byte(output: &TextEditOutput, text: &str) -> Option<usize> {
        let pos = output.response.hover_pos()? - output.galley_pos;
        let cursor = output.galley.cursor_from_pos(pos);
        let rect = output.galley.pos_from_cursor(cursor);
        // cursor_from_pos clamps empty space to the nearest row end.
        if rect.height() == 0.0 || pos.y < rect.top() || pos.y > rect.bottom() {
            return None;
        }
        let index = if pos.x < rect.left() {
            cursor.index.0.checked_sub(1)?
        } else {
            cursor.index.0
        };
        Some(byte_at(text, index))
    }
}
