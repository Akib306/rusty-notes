use std::{
    ops::Range,
    sync::{Arc, Weak},
};

use eframe::egui::{
    self, Context, FontId, Id, TextBuffer, TextEdit, Ui,
    text::{CCursor, CCursorRange, LayoutJob},
    text_edit::{TextEditOutput, TextEditState},
    util::undoer::{Settings, Undoer},
};

use crate::{
    images::Previews,
    markdown::{self, Link, Markdown, byte_at},
    theme::{COLOR_NAMES, colors},
    vault::Vault,
    workspace::Tab,
};

#[derive(Clone, Copy)]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    CodeBlock,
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
            Self::CodeBlock => {
                let start = byte_at(text, chars.start);
                let end = byte_at(text, chars.end);
                let before = if start == 0 || text[..start].ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                let after = if text[end..].starts_with('\n') {
                    ""
                } else {
                    "\n"
                };
                let mut fence = "```".to_owned();
                while text[start..end].contains(&fence) {
                    fence.push('`');
                }
                let left = format!("{before}{fence}\n");
                let right = format!("\n{fence}{after}");
                text.insert_str(end, &right);
                text.insert_str(start, &left);
                return chars.start + left.len()..chars.end + left.len();
            }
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
            COLOR_NAMES
                .iter()
                .map(|name| markdown::color_span(name))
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

fn editor_id(tab_id: u64) -> Id {
    Id::unique(("note editor", tab_id))
}

pub fn forget(ctx: &Context, tab_id: u64) {
    ctx.data_mut(|data| data.remove::<TextEditState>(editor_id(tab_id)));
}

fn state(ctx: &Context, tab: &Tab) -> TextEditState {
    let id = editor_id(tab.id);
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
    edit_selection(ctx, tab, |text, range| format.apply(text, range));
}

pub fn insert_image(ctx: &Context, tab: &mut Tab, markdown: &str) {
    edit_selection(ctx, tab, |text, chars| {
        let start = byte_at(text, chars.start);
        let end = byte_at(text, chars.end);
        let mut insertion = String::new();
        if start > 0 && !text[..start].ends_with('\n') {
            insertion.push('\n');
        }
        insertion.push_str(markdown);
        insertion.push('\n');
        text.replace_range(start..end, &insertion);
        let cursor = chars.start + insertion.chars().count();
        cursor..cursor
    });
}

fn edit_selection(
    ctx: &Context,
    tab: &mut Tab,
    edit: impl FnOnce(&mut String, Range<usize>) -> Range<usize>,
) {
    let id = editor_id(tab.id);
    let mut state = state(ctx, tab);
    let range = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::end_of_str(&tab.note.text)))
        .as_sorted_char_range();
    let selection = edit(&mut tab.note.text, range.start.0..range.end.0);
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(selection.start),
        CCursor::new(selection.end),
    )));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
    tab.draft_line = None;
    tab.changed();
}

/// Only a freshly typed opening fence is a shortcut. Parse the real source
/// here because Live intentionally masks the line currently being typed.
fn pair_fence(text: &mut String, cursor: CCursor) -> Option<CCursor> {
    use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag};
    let end = byte_at(text, cursor.index.0);
    let before = &text[..end];
    let line = before.rsplit('\n').next()?;
    let indent = line.strip_suffix("```")?;
    if indent.len() > 3
        || !indent.bytes().all(|b| b == b' ')
        || !(end == text.len() || text[end..].starts_with('\n'))
    {
        return None;
    }
    let start = end - 3;
    let unpaired = Parser::new(text).into_offset_iter().any(|(event, range)| {
        matches!(
            event,
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_)))
        ) && range.start == start
            && crate::code::Block::fenced(text, range.clone()).body.end == range.end
    });
    if !unpaired {
        return None;
    }
    let after = if end == text.len() { "\n" } else { "" };
    let insertion = format!("\n{indent}\n{indent}```{after}");
    let next = cursor.index.0 + 1 + indent.len();
    text.insert_str(end, &insertion);
    Some(CCursor::new(next))
}

/// TextEdit's caret extends beyond the whole layout row, including heading
/// leading and image space. Keep its native timing, clipping and IME behavior
/// and shorten just the vertical cursor stroke to the adjacent font.
fn fit_caret(ui: &Ui, output: &TextEditOutput, background: egui::layers::ShapeIdx, source: bool) {
    let Some(range) = output.cursor_range else {
        return;
    };
    let cursor = range.primary;
    let layout = output.galley.layout_from_cursor(cursor);
    let Some(row) = output.galley.rows.get(layout.row) else {
        return;
    };
    let glyph = row
        .glyphs
        .get(layout.column.0)
        .or_else(|| row.glyphs.last());
    let (center, height) = if let Some(glyph) = glyph {
        let font = glyph.font_rect();
        (row.pos.y + font.center().y, font.height() * 0.8)
    } else {
        (row.rect().center().y, if source { 16.0 } else { 17.0 })
    };
    let center = output.galley_pos.y + center;
    let half = height.min(row.rect().height()) * 0.5;
    let x = output.galley_pos.x + output.galley.pos_from_cursor(cursor).left();
    let caret = ui.visuals().text_cursor.stroke;
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|graphics| {
        let shapes = graphics.entry(layer);
        for i in background.0 + 1..shapes.next_idx().0 {
            shapes.mutate_shape(egui::layers::ShapeIdx(i), |shape| {
                if let egui::Shape::LineSegment { points, stroke } = &mut shape.shape
                    && *stroke == caret
                    && points[0].x == points[1].x
                    && (points[0].x - x).abs() < 1.0
                {
                    points[0].y = center - half;
                    points[1].y = center + half;
                }
            });
        }
    });
}

#[derive(Default)]
pub struct Editor {
    document: Markdown,
    active: Option<Id>,
    previews: Previews,
    fingerprint: Option<(blake3::Hash, Option<usize>, bool)>,
    layout: Option<LiveLayout>,
    pub focus: bool,
}

struct LiveLayout {
    caret: Option<usize>,
    width: f32,
    job: Weak<LayoutJob>,
}

impl Editor {
    pub fn reset(&mut self) {
        self.active = None;
        self.focus = false;
        self.clear_document();
    }

    fn clear_document(&mut self) {
        self.previews.clear();
        self.fingerprint = None;
        self.document = Markdown::default();
        self.layout = None;
    }

    fn parse(&mut self, text: &str, draft: Option<usize>, dark: bool) {
        let fingerprint = (blake3::hash(text.as_bytes()), draft, dark);
        if self.fingerprint != Some(fingerprint) {
            self.document = Markdown::parse(text, draft, dark);
            self.fingerprint = Some(fingerprint);
            self.layout = None;
        }
    }

    pub fn reap_discarded_previews(&mut self) {
        self.previews.reap_discarded();
    }

    pub fn focused(&self, ctx: &Context) -> bool {
        self.active
            .is_some_and(|id| ctx.memory(|m| m.has_focus(id)))
    }

    pub fn show(&mut self, ui: &mut Ui, tab: &mut Tab, vault: &Vault) -> Option<Link> {
        let id = editor_id(tab.id);
        if self.active != Some(id) {
            self.active = Some(id);
            self.clear_document();
        }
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
        let vault = tab.external.as_ref().unwrap_or(vault);
        let source = tab.source;
        let draft = tab.draft_line;
        let background = ui.painter().add(egui::Shape::Noop);
        if !source && caret.is_some() && self.fingerprint.is_none() && !tab.note.text.is_empty() {
            self.parse(&tab.note.text, draft, ui.visuals().dark_mode);
        }
        let indent = source
            || caret.is_some_and(|pos| {
                let pos = byte_at(&tab.note.text, pos);
                self.document
                    .blocks
                    .iter()
                    .any(|b| b.body.start <= pos && pos <= b.body.end)
            });
        let mut layouter = |ui: &Ui, buf: &dyn TextBuffer, width: f32| {
            let text = buf.as_str();
            if source || text.is_empty() {
                if text.is_empty() {
                    self.clear_document();
                }
                self.layout = None;
                let job = LayoutJob::simple(
                    text.to_owned(),
                    FontId::monospace(16.0),
                    colors(ui).ink,
                    width,
                );
                return ui.fonts_mut(|fonts| fonts.layout_job(job));
            }
            self.parse(text, draft, ui.visuals().dark_mode);
            if self
                .previews
                .update(ui.ctx(), vault, &tab.note.path, &mut self.document.pictures)
            {
                self.layout = None;
            }
            let cached = self
                .layout
                .as_ref()
                .filter(|layout| layout.caret == caret && layout.width == width)
                .and_then(|layout| layout.job.upgrade());
            let job = if let Some(job) = cached {
                (*job).clone()
            } else {
                let byte = caret.map(|index| byte_at(text, index));
                self.document.layout(text, byte, width, colors(ui))
            };
            // Keep only a weak reference to the styled job. egui still owns the
            // galleys and can rebuild them after changes to the font atlas or DPI.
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            self.layout = Some(LiveLayout {
                caret,
                width,
                job: Arc::downgrade(&galley.job),
            });
            galley
        };
        let typed_tick = !source
            && ui.input(|i| {
                i.events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Text(text) if text.ends_with('`')))
            });
        let output = TextEdit::multiline(&mut tab.note.text)
            .id(id)
            .lock_focus(indent)
            .font(FontId::proportional(17.0))
            .frame(egui::Frame::NONE)
            .desired_width(f32::INFINITY)
            .min_size(egui::vec2(0.0, ui.available_height().max(100.0)))
            .hint_text("Start writing…")
            .layouter(&mut layouter)
            .show(ui);
        fit_caret(ui, &output, background, source);
        if output.response.changed() {
            if source {
                self.fingerprint = None;
                self.document = Markdown::default();
            }
            if typed_tick
                && let Some(range) = output.cursor_range.filter(|r| r.is_empty())
                && let Some(next) = pair_fence(&mut tab.note.text, range.primary)
            {
                let mut state = output.state;
                state.cursor.set_char_range(Some(CCursorRange::one(next)));
                state.store(ui.ctx(), id);
                tab.draft_line = None;
                tab.changed();
                ui.ctx().request_discard("Inserted matching code fence");
                ui.ctx().request_repaint();
                return None;
            }
            tab.changed();
            // Only edits start a draft. Moving the caret, clicking a link or
            // reopening an existing file must not unformat the line.
            tab.draft_line = output.state.cursor.char_range().and_then(|range| {
                let end = byte_at(&tab.note.text, range.primary.index.0);
                let before = &tab.note.text[..end];
                let start = before.rfind('\n').map_or(0, |i| i + 1);
                (start < end).then_some(start)
            });
            if draft != tab.draft_line {
                // TextEdit lays out the mutation before returning the new cursor.
                // Redo that first frame to avoid a flash of styled text.
                ui.ctx().request_discard("Markdown draft moved");
            }
        }
        if output.state.cursor.char_range() != previous || output.response.changed() {
            ui.ctx().request_repaint();
        }
        // The closing fence is invisible in Live. Moving vertically across it
        // should land on an editable line, never inside its hidden backticks.
        if !source
            && !output.response.changed()
            && !self.document.blocks.is_empty()
            && let Some(cursor) = output.cursor_range.filter(|range| range.is_empty())
            && let Some(down) = ui.input(|i| {
                if !i.modifiers.is_none() {
                    None
                } else if i.key_pressed(egui::Key::ArrowDown) {
                    Some(true)
                } else if i.key_pressed(egui::Key::ArrowUp) {
                    Some(false)
                } else {
                    None
                }
            })
        {
            let text = &tab.note.text;
            let pos = byte_at(text, cursor.primary.index.0);
            if let Some(block) = self.document.blocks.iter().find(|block| {
                block.body.end < block.range.end
                    && (block.body.end..=block.range.end).contains(&pos)
            }) && let Some((fence, _)) = text[block.body.end..].split_once('\n')
            {
                let target = if down {
                    block.body.end + fence.len() + 1
                } else {
                    block.body.end.saturating_sub(1)
                };
                let next = CCursor::new(text[..target].chars().count());
                let mut state = output.state;
                state.cursor.set_char_range(Some(CCursorRange::one(next)));
                state.store(ui.ctx(), id);
                ui.ctx().request_discard("Skipped closing code fence");
                return None;
            }
        }
        if !source && !tab.note.text.is_empty() {
            let (mut offset, mut index) = (0, 0);
            for &start in &self.document.rules {
                index += tab.note.text[offset..start].chars().count();
                offset = start;
                let row = output.galley.pos_from_cursor(CCursor::new(index));
                ui.painter().hline(
                    output.response.rect.x_range(),
                    output.galley_pos.y + row.center().y,
                    egui::Stroke::new(1.0, colors(ui).border),
                );
            }
            for picture in &self.document.pictures {
                if let Some(texture) = &picture.texture
                    && let Some(size) = picture.size(output.galley.job.wrap.max_width)
                {
                    let index = tab.note.text[..picture.range.start].chars().count() + 1;
                    let row = output.galley.pos_from_cursor(CCursor::new(index));
                    let top = output.galley_pos + egui::vec2(0.0, row.center().y - size.y / 2.0);
                    let rect = egui::Rect::from_min_size(top, size);
                    if ui.is_rect_visible(rect) {
                        egui::Image::new((texture.id(), size))
                            .corner_radius(6)
                            .paint_at(ui, rect);
                    }
                }
            }
            let shapes = self.code_blocks(ui, &output, tab);
            ui.painter().set(background, egui::Shape::Vec(shapes));
        }
        if !source
            && output.response.hovered()
            && !tab.note.text.is_empty()
            && (!self.document.links.is_empty() || !self.document.tasks.is_empty())
            && let Some(byte) = Self::hovered_byte(&output, &tab.note.text)
        {
            if let Some(task) = self.document.tasks.iter().find(|task| task.contains(&byte)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if output.response.clicked() {
                    let mark = if &tab.note.text[task.clone()] == "[ ]" {
                        "[x]"
                    } else {
                        "[ ]"
                    };
                    tab.note.text.replace_range(task.clone(), mark);
                    tab.changed();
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

    fn code_blocks(&self, ui: &mut Ui, output: &TextEditOutput, tab: &mut Tab) -> Vec<egui::Shape> {
        use egui::{Button, Rect, RichText, Shape, pos2, vec2};
        let text = &tab.note.text;
        let mut change = None;
        let p = colors(ui);
        let mut shapes = Vec::new();
        let mut offset = 0;
        let mut index = 0;
        for block in &self.document.blocks {
            index += text[offset..block.range.start].chars().count();
            let first = output.galley.pos_from_cursor(CCursor::new(index));
            index += text[block.range.clone()].chars().count();
            offset = block.range.end;
            let last = output
                .galley
                .pos_from_cursor(CCursor::new(index.saturating_sub(1)));
            let rect = Rect::from_min_max(
                pos2(
                    output.galley_pos.x - 14.0,
                    output.galley_pos.y + first.top(),
                ),
                pos2(
                    output.response.rect.right() + 14.0,
                    output.galley_pos.y + last.bottom(),
                ),
            );
            if !ui.is_rect_visible(rect) {
                continue;
            }
            shapes.push(Shape::rect_filled(rect, 8.0, p.surface));
            let header = rect.left_top() + vec2(6.0, 4.0);
            let language = &text[block.language.clone()];
            if let Some(value) = crate::code::language_picker(ui, header, language) {
                change = Some((block, value));
            }
            let button = Rect::from_min_size(rect.right_top() + vec2(-77.0, 4.0), vec2(69.0, 28.0));
            let id = output.response.id.with(("copied", block.range.start));
            let now = ui.input(|i| i.time);
            let copied = ui
                .data(|d| d.get_temp::<f64>(id))
                .is_some_and(|until| now < until);
            let label = if copied { "Copied" } else { "Copy" };
            if ui
                .place(
                    button,
                    Button::new(RichText::new(label).size(13.0).color(p.secondary))
                        .frame_when_inactive(false),
                )
                .on_hover_text("Copy code")
                .clicked()
            {
                let code = &text[block.body.clone()];
                ui.ctx()
                    .copy_text(code.strip_suffix('\n').unwrap_or(code).to_owned());
                ui.data_mut(|d| d.insert_temp(id, now + 1.5));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(1500));
            }
        }
        if let Some((block, language)) = change {
            edit_selection(ui.ctx(), tab, |text, _| {
                text.replace_range(block.language.clone(), language);
                let body = block.body.start - block.language.len() + language.len();
                let cursor = text[..body].chars().count();
                cursor..cursor
            });
        }
        shapes
    }

    fn hovered_byte(output: &TextEditOutput, text: &str) -> Option<usize> {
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
        Some(byte_at(text, index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_wraps_selected_code_without_colliding_with_inner_fences() {
        let mut text = String::from("🌲 ```🌍!");
        let selected = Format::CodeBlock.apply(&mut text, 2..6);
        assert_eq!(text, "🌲 \n````\n```🌍\n````\n!");
        assert_eq!(selected, 8..12);
    }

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
        vault: &Vault,
        events: Vec<Event>,
    ) -> (egui::epaint::TextShape, Option<Link>) {
        render_input(
            ctx,
            editor,
            tab,
            vault,
            RawInput {
                events,
                ..Default::default()
            },
        )
    }

    fn render_input(
        ctx: &Context,
        editor: &mut Editor,
        tab: &mut Tab,
        vault: &Vault,
        input: RawInput,
    ) -> (egui::epaint::TextShape, Option<Link>) {
        let mut link = None;
        let mut output = ctx.run_ui(input, |ui| {
            link = editor.show(ui, tab, vault);
        });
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
    fn typing_stays_raw_until_enter_and_source_is_lossless() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Test", false).unwrap();
        let tab = &mut ws.tabs[0];
        tab.note.text = "# Test\n\n".into();
        let ctx = Context::default();
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        for input in ["**", "🌍", "**"] {
            render(
                &ctx,
                &mut editor,
                tab,
                &ws.vault,
                vec![Event::Text(input.into())],
            );
        }
        let (draft, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        assert_eq!(tab.note.text, "# Test\n\n**🌍**");
        assert!(tab.dirty());
        assert_eq!(
            draft.galley.text().replace('\u{2060}', ""),
            "Test\n\n**🌍**"
        );
        let enter = Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let (live, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![enter]);
        assert_eq!(live.galley.text().replace('\u{2060}', ""), "Test\n\n🌍\n");
        assert_eq!(live.galley.end().index.0, tab.note.text.chars().count());
        let x = |i: usize| live.galley.pos_from_cursor(CCursor::new(i)).left();
        assert!(
            (x(0) - x(2)).abs() < 1.0,
            "hidden heading shifted by {} points",
            x(2) - x(0)
        );
        tab.source = true;
        let (raw, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        assert_eq!(raw.galley.text(), tab.note.text);
    }

    #[test]
    fn live_layout_tracks_caret_text_and_display_scale() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Test", false).unwrap();
        let tab = &mut ws.tabs[0];
        tab.note.text = "**word**".into();
        let ctx = Context::default();
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        let input = |scale| {
            let mut input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700.0, 490.0),
                )),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            input
        };
        let (hidden, _) = render_input(&ctx, &mut editor, tab, &ws.vault, input(1.0));
        assert_eq!(hidden.galley.text().replace('\u{2060}', ""), "word");

        let mut state = state(&ctx, tab);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(4))));
        state.store(&ctx, editor_id(tab.id));
        let (revealed, _) = render_input(&ctx, &mut editor, tab, &ws.vault, input(1.0));
        assert_eq!(revealed.galley.text(), "**word**");

        tab.note.text = "**edit**".into();
        let (edited, _) = render_input(&ctx, &mut editor, tab, &ws.vault, input(1.0));
        assert_eq!(edited.galley.text(), "**edit**");
        let (scaled, _) = render_input(&ctx, &mut editor, tab, &ws.vault, input(2.0));
        assert_eq!(
            scaled.galley.job.wrap.max_width,
            edited.galley.job.wrap.max_width
        );
        assert_eq!(scaled.galley.pixels_per_point, 2.0);
        assert_eq!(scaled.galley.text(), "**edit**");
    }

    #[test]
    fn previews_stay_warm_in_source_and_clear_on_tab_switch() {
        use std::{
            thread,
            time::{Duration, Instant},
        };

        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Picture", false).unwrap();
        ws.create("Blank", false).unwrap();
        image::RgbaImage::new(4, 3)
            .save(dir.path().join("picture.png"))
            .unwrap();
        ws.tabs[0].note.text = "![Picture](picture.png)".into();
        let ctx = Context::default();
        let mut editor = Editor::default();
        let timeout = Instant::now() + Duration::from_secs(3);
        let texture = loop {
            render(&ctx, &mut editor, &mut ws.tabs[0], &ws.vault, vec![]);
            if let Some(texture) = &editor.document.pictures[0].texture {
                break texture.id();
            }
            assert!(Instant::now() < timeout, "image preview took too long");
            thread::sleep(Duration::from_millis(2));
        };

        for source in [true, false] {
            ws.tabs[0].source = source;
            render(&ctx, &mut editor, &mut ws.tabs[0], &ws.vault, vec![]);
            assert_eq!(
                editor.document.pictures[0].texture.as_ref().unwrap().id(),
                texture
            );
        }
        render(&ctx, &mut editor, &mut ws.tabs[1], &ws.vault, vec![]);
        assert!(editor.document.pictures.is_empty());
        assert!(editor.layout.is_none());
    }

    #[test]
    fn tab_indents_on_the_first_live_frame_after_a_source_edit() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Test", false).unwrap();
        let tab = &mut ws.tabs[0];
        tab.note.text = "```\ncode\n```\n".into();
        tab.source = true;
        let ctx = Context::default();
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        let mut state = state(&ctx, tab);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(8))));
        state.store(&ctx, editor_id(tab.id));
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text("!".into())],
        );

        tab.source = false;
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert_eq!(tab.note.text, "```\ncode!\t\n```\n");
    }

    #[test]
    #[ignore = "editor benchmark"]
    fn editor_timings() {
        use std::{hint::black_box, time::Instant};

        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Benchmark", false).unwrap();
        let tab = &mut ws.tabs[0];
        let ctx = Context::default();
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        tab.note.text =
            "## Notes\n\nA **bold** idea with _emphasis_, `code`, and a [[Plan|link]].\n\n"
                .repeat(1200);
        for source in [false, true] {
            tab.source = source;
            for _ in 0..10 {
                black_box(render(&ctx, &mut editor, tab, &ws.vault, vec![]));
            }
            let mut times = [0; 7];
            for time in &mut times {
                let start = Instant::now();
                for _ in 0..30 {
                    black_box(render(&ctx, &mut editor, tab, &ws.vault, vec![]));
                }
                *time = start.elapsed().as_nanos() / 30;
            }
            times.sort_unstable();
            eprintln!(
                "source={source}, {} bytes, ns/frame {times:?}",
                tab.note.text.len()
            );
        }
    }

    #[test]
    fn third_backtick_places_cursor_inside_a_complete_block() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("🌲", false).unwrap();
        let tab = &mut ws.tabs[0];
        let ctx = Context::default();
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        for _ in 0..3 {
            render(
                &ctx,
                &mut editor,
                tab,
                &ws.vault,
                vec![Event::Text("`".into())],
            );
        }
        assert_eq!(tab.note.text, "```\n\n```\n");
        assert_eq!(editor.document.blocks.len(), 1);
        assert!(tab.draft_line.is_none());
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text("**literal**".into())],
        );
        assert_eq!(tab.note.text, "```\n**literal**\n```\n");
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Key {
                key: egui::Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text("After".into())],
        );
        assert!(tab.note.text.ends_with("\n```\nAfter"), "{}", tab.note.text);
        assert!(tab.dirty());
    }

    #[test]
    fn fence_shortcut_does_not_pair_inline_closing_existing_pasted_or_source_text() {
        for raw in [
            "text ```",
            "    ```",
            "```rust\nx\n```",
            "~~~~\n```",
            "```\nhello\n```",
        ] {
            let mut text = raw.to_owned();
            let pos = if raw == "```\nhello\n```" {
                3
            } else {
                text.chars().count()
            };
            assert!(pair_fence(&mut text, CCursor::new(pos)).is_none(), "{raw}");
        }
        let mut text = "  ```\nnext".to_owned();
        let cursor = pair_fence(&mut text, CCursor::new(5)).unwrap();
        assert_eq!(text, "  ```\n  \n  ```\nnext");
        assert_eq!(cursor.index.0, 8);

        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        let ctx = Context::default();
        for (source, input) in [
            (false, Event::Paste("```".into())),
            (true, Event::Text("```".into())),
        ] {
            ws.create(if source { "Source" } else { "Paste" }, false)
                .unwrap();
            let tab = &mut ws.tabs[ws.active];
            tab.source = source;
            let mut editor = Editor {
                focus: true,
                ..Default::default()
            };
            render(&ctx, &mut editor, tab, &ws.vault, vec![]);
            render(&ctx, &mut editor, tab, &ws.vault, vec![input]);
            assert_eq!(tab.note.text, "```");
        }
    }

    #[test]
    fn blinking_caret_follows_the_font_instead_of_row_padding() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Test", false).unwrap();
        let tab = &mut ws.tabs[0];
        let ctx = Context::default();
        crate::ui::configure(&ctx);
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        tab.note.text = "# Heading\nBody\n```\ncode\n```\n".into();
        render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        let stroke = ctx.global_style().visuals.text_cursor.stroke;
        for (index, min, max) in [
            (4, 28., 36.),
            (12, 14., 19.),
            (21, 12., 18.),
            (tab.note.text.chars().count(), 14., 19.),
        ] {
            let mut state = state(&ctx, tab);
            state
                .cursor
                .set_char_range(Some(CCursorRange::one(CCursor::new(index))));
            state.store(&ctx, editor_id(tab.id));
            let mut output = ctx.run_ui(RawInput::default(), |ui| {
                editor.show(ui, tab, &ws.vault);
            });
            output.textures_delta.clear();
            let height = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    Shape::LineSegment { points, stroke: s } if *s == stroke => {
                        Some(points[1].y - points[0].y)
                    }
                    _ => None,
                })
                .expect("focused text caret");
            assert!(
                (min..=max).contains(&height),
                "caret at {index} is {height} points high"
            );
        }
    }

    #[test]
    fn typing_a_fence_commits_on_return_and_keeps_code_literal() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Test", false).unwrap();
        let tab = &mut ws.tabs[0];
        let ctx = Context::default();
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        let enter = Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        for line in ["```rust", "// **literal** 🌲 [[Note]]", "```", "**after**"] {
            let (raw, _) = render(
                &ctx,
                &mut editor,
                tab,
                &ws.vault,
                vec![Event::Text(line.into())],
            );
            assert!(raw.galley.text().ends_with(line), "typing {line}");
            let (live, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![enter.clone()]);
            assert_eq!(live.galley.end().index.0, tab.note.text.chars().count());
            assert_eq!(editor.document.blocks.len(), 1);
            assert!(editor.document.links.is_empty());
            if line == "**after**" {
                assert_eq!(
                    live.galley.text().replace('\u{2060}', ""),
                    "\n// **literal** 🌲 [[Note]]\n\nafter\n"
                );
            }
        }
    }

    #[test]
    fn tasks_toggle_in_place_and_plain_urls_click_through_as_web_destinations() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Test", false).unwrap();
        let tab = &mut ws.tabs[0];
        tab.note.text = "🌲\n\n- [ ] Trip\n\nhttps://example.org".into();
        let ctx = Context::default();
        let mut editor = Editor::default();
        for (label, expected) in [("☐", "[x]"), ("☑", "[ ]"), ("https", "[ ]")] {
            let (shape, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
            let index = shape
                .galley
                .text()
                .split_once(label)
                .unwrap()
                .0
                .chars()
                .count();
            let cursor = shape.galley.pos_from_cursor(CCursor::new(index));
            let pos = shape.pos + cursor.center().to_vec2() + egui::vec2(3.0, 0.0);
            let click = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            render(
                &ctx,
                &mut editor,
                tab,
                &ws.vault,
                vec![Event::PointerMoved(pos), click(true)],
            );
            let (_, link) = render(&ctx, &mut editor, tab, &ws.vault, vec![click(false)]);
            assert!(tab.note.text.contains(expected), "{}", tab.note.text);
            if label == "https" {
                let link = link.unwrap();
                assert_eq!(link.destination, markdown::Destination::Web);
                assert_eq!(link.target, "https://example.org");
            } else {
                assert!(link.is_none());
                assert!(tab.dirty());
            }
        }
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
        let (shape, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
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
            &ws.vault,
            vec![Event::PointerMoved(pos), button(true)],
        );
        let (_, link) = render(&ctx, &mut editor, tab, &ws.vault, vec![button(false)]);
        assert_eq!(link.unwrap().target, "Target");
    }
}
