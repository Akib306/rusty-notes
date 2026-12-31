mod format;
mod paint;
mod pointer;
mod shortcuts;
pub use format::Format;

use std::{
    ops::Range,
    sync::{Arc, Weak},
};

use eframe::egui::{
    self, Context, FontId, Id, TextBuffer, TextEdit, Ui,
    text::{CCursor, CCursorRange, LayoutJob},
    text_edit::TextEditState,
    util::undoer::{Settings, Undoer},
};

use crate::{
    images::Previews,
    markdown::{Grid, Link, Markdown, byte_at},
    math::Equations,
    theme::colors,
    vault::Vault,
    workspace::Tab,
};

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
    tab.rendered_line = None;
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

#[derive(Default)]
pub struct Editor {
    document: Markdown,
    grids: Vec<Grid>,
    active: Option<Id>,
    previews: Previews,
    equations: Equations,
    fingerprint: Option<(blake3::Hash, Option<usize>, bool)>,
    layout: Option<LiveLayout>,
    pub focus: bool,
}

struct LiveLayout {
    caret: Option<usize>,
    width: f32,
    pixels_per_point: f32,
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
        self.grids.clear();
        self.equations.clear();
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
        self.equations.reap_discarded();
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
                    || shortcuts::can_indent_toggle(&tab.note.text, pos, &self.document)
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
            if self
                .equations
                .update(ui.ctx(), &mut self.document.equations)
            {
                self.layout = None;
            }
            let pixels_per_point = ui.pixels_per_point();
            let cached = self
                .layout
                .as_ref()
                .filter(|layout| {
                    layout.caret == caret
                        && layout.width == width
                        && layout.pixels_per_point == pixels_per_point
                })
                .and_then(|layout| layout.job.upgrade());
            let job = if let Some(job) = cached {
                (*job).clone()
            } else {
                let byte = caret.map(|index| byte_at(text, index));
                if let Some(byte) = byte {
                    self.document.expand_at(byte);
                }
                let (job, grids) = self.document.live_layout(ui, text, byte, width);
                self.grids = grids;
                job
            };
            // Keep only a weak reference to the styled job. egui still owns the
            // galleys and can rebuild them after changes to the font atlas or DPI.
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            self.layout = Some(LiveLayout {
                caret,
                width,
                pixels_per_point,
                job: Arc::downgrade(&galley.job),
            });
            galley
        };
        let typed = (!source)
            .then(|| {
                ui.input(|input| {
                    let event = input.events.iter().rev().find_map(|event| match event {
                        egui::Event::Text(text) => Some(text),
                        _ => None,
                    })?;
                    let mut chars = event.chars();
                    let ch = chars.next()?;
                    (chars.next().is_none() && shortcuts::is_trigger(ch)).then_some(ch)
                })
            })
            .flatten();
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
        paint::fit_caret(ui, &output, background, source);
        if output.response.changed() {
            if source {
                self.fingerprint = None;
                self.document = Markdown::default();
            }
            let cursor = output.state.cursor.char_range();
            let next =
                cursor.filter(|range| range.is_empty()).and_then(|range| {
                    let ch = typed?;
                    let byte = byte_at(&tab.note.text, range.primary.index.0);
                    let start = shortcuts::line_start(&tab.note.text, byte);
                    // Opening a shortcut inside fenced code should type the literal
                    // character. The closing fence remains editable in its draft.
                    if self.document.blocks.iter().any(|b| {
                        b.range.start < start && b.body.start <= byte && byte <= b.body.end
                    }) {
                        return None;
                    }
                    shortcuts::apply(
                        &mut tab.note.text,
                        range.primary,
                        ch,
                        ui.visuals().dark_mode,
                    )
                });
            tab.changed();
            // Only edits start a draft. Moving the caret, clicking a link or
            // reopening an existing file must not unformat the line.
            let rendered = next.or_else(|| cursor.map(|range| range.primary));
            let line = rendered.map(|at| {
                let end = byte_at(&tab.note.text, at.index.0);
                (shortcuts::line_start(&tab.note.text, end), end)
            });
            tab.rendered_line = line.and_then(|(start, end)| {
                (!source && start < end && (next.is_some() || tab.rendered_line == Some(start)))
                    .then_some(start)
            });
            tab.draft_line = line.and_then(|(start, end)| {
                (!source && start < end && tab.rendered_line != Some(start)).then_some(start)
            });
            let moved = next.filter(|at| cursor.is_none_or(|range| range.primary != *at));
            if let Some(at) = moved {
                let mut state = output.state.clone();
                state.cursor.set_char_range(Some(CCursorRange::one(at)));
                state.store(ui.ctx(), id);
            }
            if draft != tab.draft_line || moved.is_some() {
                // TextEdit lays out the mutation before returning the new cursor.
                // Redo that first frame to avoid a flash of styled text.
                ui.ctx().request_discard("Markdown input projected");
                ui.ctx().request_repaint();
                return None;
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
            self.paint_live(ui, &output, tab, caret, background);
            return self.pointer_action(ui, output, tab);
        }
        None
    }
}

#[cfg(test)]
mod interaction;
