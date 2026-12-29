use std::{ops::Range, path::Path};

use eframe::egui::{
    self, Context, FontId, Id, TextBuffer, TextEdit, Ui,
    text::{CCursor, CCursorRange, LayoutJob},
    text_edit::{TextEditOutput, TextEditState},
    util::undoer::{Settings, Undoer},
};

use crate::{
    markdown::{self, COLORS, INK, Link, Markdown, byte_at},
    workspace::Tab,
};

#[derive(Clone, Copy)]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    Color(Option<&'static str>),
}

impl Format {
    fn apply(self, text: &mut String, chars: Range<usize>) -> Range<usize> {
        let open;
        let (left, right) = match self {
            Self::Bold => ("**", "**"),
            Self::Italic => ("_", "_"),
            Self::Strike => ("~~", "~~"),
            Self::Code => ("`", "`"),
            Self::Link => ("[[", "]]"),
            Self::Color(color) => {
                open = color.map(markdown::color_span).unwrap_or_default();
                (open.as_str(), "</span>")
            }
        };
        let mut start = byte_at(text, chars.start);
        let mut end = byte_at(text, chars.end);
        let mut cursor = chars.start;
        let existing = if matches!(self, Self::Color(_)) {
            COLORS
                .iter()
                .map(|(name, _)| markdown::color_span(name))
                .find(|tag| text[..start].ends_with(tag))
        } else {
            text[..start].ends_with(left).then(|| left.to_string())
        };
        if let Some(prefix) = existing
            && text[end..].starts_with(right)
        {
            text.replace_range(end..end + right.len(), "");
            text.replace_range(start - prefix.len()..start, "");
            cursor -= prefix.chars().count();
            start -= prefix.len();
            end -= prefix.len();
            if left == prefix {
                return cursor..cursor + chars.len();
            }
        }
        if !left.is_empty() {
            text.insert_str(end, right);
            text.insert_str(start, left);
            cursor += left.chars().count();
        }
        cursor..cursor + chars.len()
    }
}

fn editor_id(path: &Path) -> Id {
    Id::unique(("note editor", path))
}

pub fn forget(ctx: &Context, path: &Path) {
    ctx.data_mut(|data| data.remove::<TextEditState>(editor_id(path)));
}

fn state(ctx: &Context, tab: &Tab) -> TextEditState {
    let id = editor_id(&tab.note.path);
    TextEdit::load_state(ctx, id).unwrap_or_else(|| {
        let mut state = TextEditState::default();
        // egui stores whole strings in the undo history. Give large notes
        // fewer snapshots and drop the history when the tab closes.
        state.set_undoer(Undoer::with_settings(Settings {
            max_undos: (4_000_000 / tab.note.text.len().max(1)).clamp(2, 48),
            ..Default::default()
        }));
        state.clone().store(ctx, id);
        state
    })
}

pub fn format_selection(ctx: &Context, tab: &mut Tab, format: Format) {
    let id = editor_id(&tab.note.path);
    let mut state = state(ctx, tab);
    let range = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::end_of_str(&tab.note.text)))
        .as_sorted_char_range();
    let selection = format.apply(&mut tab.note.text, range.start.0..range.end.0);
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(selection.start),
        CCursor::new(selection.end),
    )));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
    tab.changed();
}

#[derive(Default)]
pub struct Editor {
    document: Markdown,
    fingerprint: Option<blake3::Hash>,
    pub focus: bool,
}

impl Editor {
    pub fn show(&mut self, ui: &mut Ui, tab: &mut Tab) -> Option<Link> {
        let id = editor_id(&tab.note.path);
        // A dismissed modal still owns focus for one egui pass.
        if self.focus {
            if ui.memory(|m| m.allows_interaction(ui.layer_id())) {
                self.focus = false;
                ui.memory_mut(|m| m.request_focus(id));
            } else {
                ui.ctx().request_repaint();
            }
        }
        let previous = state(ui.ctx(), tab).cursor.char_range();
        let caret = previous
            .filter(|r| {
                r.is_empty()
                    && ui.memory(|m| m.has_focus(id))
                    && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released())
            })
            .map(|r| r.primary.index.0);
        let source = tab.source;
        let mut layouter = |ui: &Ui, buf: &dyn TextBuffer, width: f32| {
            let text = buf.as_str();
            let job = if source || text.is_empty() {
                LayoutJob::simple(text.to_owned(), FontId::monospace(16.0), INK, width)
            } else {
                let hash = blake3::hash(text.as_bytes());
                if self.fingerprint != Some(hash) {
                    self.document = Markdown::parse(text);
                    self.fingerprint = Some(hash);
                }
                let byte = caret.map(|index| byte_at(text, index));
                self.document.layout(text, byte, width)
            };
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let output = TextEdit::multiline(&mut tab.note.text)
            .id(id)
            .font(FontId::proportional(17.0))
            .frame(egui::Frame::NONE)
            .desired_width(f32::INFINITY)
            .min_size(egui::vec2(0.0, ui.available_height().max(100.0)))
            .hint_text("Start writing…")
            .layouter(&mut layouter)
            .show(ui);
        if output.response.changed() {
            tab.changed();
        }
        if output.state.cursor.char_range() != previous || output.response.changed() {
            ui.ctx().request_repaint();
        }
        if !source
            && output.response.hovered()
            && !tab.note.text.is_empty()
            && let Some(link) = self.hovered_link(&output, &tab.note.text)
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if output.response.clicked() {
                return Some(link.clone());
            }
            output
                .response
                .response
                .on_hover_text(format!("Open {}", link.target));
        }
        None
    }

    fn hovered_link(&self, output: &TextEditOutput, text: &str) -> Option<&Link> {
        if self.document.links.is_empty() {
            return None;
        }
        let pos = output.response.hover_pos()? - output.galley_pos;
        let cursor = output.galley.cursor_from_pos(pos);
        let rect = output.galley.pos_from_cursor(cursor);
        // cursor_from_pos clamps empty space to the nearest row end.
        if pos.y < rect.top() || pos.y > rect.bottom() {
            return None;
        }
        let index = if pos.x < rect.left() {
            cursor.index.0.checked_sub(1)?
        } else {
            cursor.index.0
        };
        let byte = byte_at(text, index);
        self.document
            .links
            .iter()
            .find(|link| link.label.contains(&byte))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_toggles_and_recolors_unicode_without_touching_neighbors() {
        let mut text = String::from("🌲 研究 today");
        let selected = Format::Bold.apply(&mut text, 2..4);
        assert_eq!(text, "🌲 **研究** today");
        let selected = Format::Bold.apply(&mut text, selected);
        assert_eq!(text, "🌲 研究 today");
        let selected = Format::Color(Some("red")).apply(&mut text, selected);
        let selected = Format::Color(Some("blue")).apply(&mut text, selected);
        assert_eq!(text, "🌲 <span style=\"color: blue\">研究</span> today");
        let selected = Format::Color(None).apply(&mut text, selected);
        assert_eq!(text, "🌲 研究 today");
        assert_eq!(selected, 2..4);
        assert_eq!(Format::Link.apply(&mut text, 0..0), 2..2);
        assert_eq!(text, "[[]]🌲 研究 today");
    }
}

#[cfg(test)]
mod interaction {
    use super::*;
    use crate::{vault::Vault, workspace::Workspace};
    use egui::{Event, RawInput, Shape};

    fn render(
        ctx: &Context,
        editor: &mut Editor,
        tab: &mut Tab,
        events: Vec<Event>,
    ) -> (egui::epaint::TextShape, Option<Link>) {
        let mut link = None;
        let mut output = ctx.run_ui(
            RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                link = editor.show(ui, tab);
            },
        );
        output.textures_delta.clear();
        let shape = output
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                Shape::Text(shape) => Some(shape),
                _ => None,
            })
            .unwrap();
        (shape, link)
    }

    #[test]
    fn typing_renders_on_completion_and_source_is_lossless() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Test", false).unwrap();
        let tab = &mut ws.tabs[0];
        let ctx = Context::default();
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        render(&ctx, &mut editor, tab, vec![]);
        for input in ["**", "🌍", "**"] {
            render(&ctx, &mut editor, tab, vec![Event::Text(input.into())]);
        }
        let (live, _) = render(&ctx, &mut editor, tab, vec![]);
        assert_eq!(tab.note.text, "# Test\n\n**🌍**");
        assert!(tab.dirty());
        assert_eq!(live.galley.text().replace('\u{2060}', ""), "Test\n\n🌍");
        assert_eq!(live.galley.end().index.0, tab.note.text.chars().count());
        let x = |i: usize| live.galley.pos_from_cursor(CCursor::new(i)).left();
        assert!(
            (x(0) - x(2)).abs() < 1.0,
            "hidden heading shifted by {} points",
            x(2) - x(0)
        );
        tab.source = true;
        let (raw, _) = render(&ctx, &mut editor, tab, vec![]);
        assert_eq!(raw.galley.text(), tab.note.text);
    }

    #[test]
    fn clicks_hit_the_rendered_label_after_unicode_and_hidden_syntax() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Test", false).unwrap();
        let tab = &mut ws.tabs[0];
        tab.note.text = "π **go** [[Target|read me]]".to_owned();
        let ctx = Context::default();
        let mut editor = Editor::default();
        let (shape, _) = render(&ctx, &mut editor, tab, vec![]);
        let at = tab
            .note
            .text
            .split("read me")
            .next()
            .unwrap()
            .chars()
            .count()
            + 2;
        let pos = shape.pos
            + shape
                .galley
                .pos_from_cursor(CCursor::new(at))
                .center()
                .to_vec2();
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        render(
            &ctx,
            &mut editor,
            tab,
            vec![Event::PointerMoved(pos), button(true)],
        );
        let (_, link) = render(&ctx, &mut editor, tab, vec![button(false)]);
        assert_eq!(link.unwrap().target, "Target");
    }
}
