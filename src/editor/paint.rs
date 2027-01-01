//! Draw decorations against TextEdit's final galley and clip to the viewport.
use super::{Editor, Tab, byte_at, colors, edit_selection};
use eframe::egui::{self, Ui, text::CCursor, text_edit::TextEditOutput};
use std::ops::Range;

// Galley::pos_from_cursor scans every preceding row. Index the final,
// wrapped rows once per layout using Live's one scalar per source scalar.
#[derive(Default)]
pub(super) struct RowIndex(Vec<usize>);

impl RowIndex {
    pub fn new(
        text: &str,
        galley: &egui::Galley,
        doc: &super::Markdown,
        grids: &[super::Grid],
    ) -> Self {
        if doc.blocks.is_empty()
            && doc.rules.is_empty()
            && doc.callouts.is_empty()
            && grids.is_empty()
        {
            return Self::default();
        }
        let mut starts = Vec::with_capacity(galley.rows.len());
        let ascii = text.is_ascii();
        let mut offset = 0;
        for row in &galley.rows {
            starts.push(offset);
            let count = row.char_count_including_newline().0;
            offset += if ascii {
                count
            } else {
                byte_at(&text[offset..], count)
            };
        }
        Self(starts)
    }

    fn row(&self, byte: usize) -> usize {
        self.0
            .partition_point(|&start| start <= byte)
            .saturating_sub(1)
    }

    fn visible(&self, ui: &Ui, output: &TextEditOutput) -> Range<usize> {
        let rows = &output.galley.rows;
        let clip = ui
            .clip_rect()
            .expand(5.0)
            .translate(-output.galley_pos.to_vec2());
        let first = rows.partition_point(|r| r.max_y() < clip.top());
        let end = rows.partition_point(|r| r.min_y() <= clip.bottom());
        let byte = |i| self.0.get(i).copied().unwrap_or(usize::MAX);
        byte(first)..byte(end)
    }
}

/// TextEdit's caret extends beyond the whole layout row, including heading
/// leading and image space. Keep its native timing, clipping and IME behavior
/// and shorten just the vertical cursor stroke to the adjacent font.
pub(super) fn fit_caret(
    ui: &Ui,
    output: &TextEditOutput,
    background: egui::layers::ShapeIdx,
    source: bool,
) {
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

impl Editor {
    pub(super) fn paint_live(
        &self,
        ui: &mut Ui,
        output: &TextEditOutput,
        tab: &mut Tab,
        caret: Option<usize>,
        background: egui::layers::ShapeIdx,
    ) {
        let Some(layout) = &self.layout else { return };
        let index = &layout.rows;
        let visible = index.visible(ui, output);
        let rules = &self.document.rules;
        let first = rules.partition_point(|&start| start < visible.start);
        for &start in rules[first..]
            .iter()
            .take_while(|&&start| start < visible.end)
        {
            let row = output.galley.rows[index.row(start)].rect();
            if row.height() == 0.0 {
                continue;
            }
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
                if row.height() == 0.0 {
                    continue;
                }
                let top = output.galley_pos + egui::vec2(0.0, row.center().y - size.y / 2.0);
                let rect = egui::Rect::from_min_size(top, size);
                if ui.is_rect_visible(rect) {
                    egui::Image::new((texture.id(), size))
                        .corner_radius(6)
                        .paint_at(ui, rect);
                }
            }
        }
        self.paint_equations(ui, output, &tab.note.text, caret);
        let mut shapes = self.callouts(ui, output, index, &visible);
        self.paint_tables(ui, output, index, &visible, &mut shapes);
        shapes.extend(self.code_blocks(ui, output, tab, index, &visible));
        ui.painter().set(background, egui::Shape::Vec(shapes));
    }
    fn paint_tables(
        &self,
        ui: &Ui,
        output: &TextEditOutput,
        index: &RowIndex,
        visible: &Range<usize>,
        shapes: &mut Vec<egui::Shape>,
    ) {
        let p = colors(ui);
        let stroke = egui::Stroke::new(1.0, p.border);
        // Include the table that may straddle the top of the viewport.
        let start = self
            .grids
            .partition_point(|g| g.start < visible.start)
            .saturating_sub(1);
        for grid in self.grids[start..]
            .iter()
            .take_while(|g| g.start < visible.end)
        {
            let first = index.row(grid.start);
            // The Markdown delimiter row follows the header.
            let Some(rows) = output.galley.rows.get(first..=first + grid.rows) else {
                continue;
            };
            if rows[0].height() == 0.0 || rows[..grid.rows].iter().any(|row| !row.ends_with_newline)
            {
                continue;
            }
            let x = output.galley_pos.x;
            let y = output.galley_pos.y;
            let left = x + grid.boundaries[0];
            let right = x + grid.boundaries[grid.boundaries.len() - 1];
            let top = y + rows[0].min_y();
            let bottom = y + rows[grid.rows].max_y();
            let rect = egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom));
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let mut header = rect;
            header.set_bottom(y + rows[1].max_y());
            shapes.push(egui::Shape::rect_filled(header, 0, p.surface));
            for dx in &grid.boundaries {
                shapes.push(egui::Shape::vline(x + dx, top..=bottom, stroke));
            }
            shapes.push(egui::Shape::hline(left..=right, top, stroke));
            let clip = ui.clip_rect().expand(1.0);
            let start = rows.partition_point(|r| y + r.max_y() < clip.top()).max(1);
            for row in rows[start..]
                .iter()
                .take_while(|r| y + r.max_y() <= clip.bottom())
            {
                shapes.push(egui::Shape::hline(left..=right, y + row.max_y(), stroke));
            }
        }
    }

    fn callouts(
        &self,
        ui: &Ui,
        output: &TextEditOutput,
        index: &RowIndex,
        visible: &Range<usize>,
    ) -> Vec<egui::Shape> {
        let mut shapes = Vec::new();
        let p = colors(ui);
        let bodies = &self.document.callouts;
        let start = bodies.partition_point(|body| body.end <= visible.start);
        for body in bodies[start..]
            .iter()
            .take_while(|body| body.start < visible.end)
        {
            let top = output.galley.rows[index.row(body.start)].min_y();
            let bottom = output.galley.rows[index.row(body.end - 1)].max_y();
            let rect = egui::Rect::from_min_max(
                egui::pos2(output.galley_pos.x - 14.0, output.galley_pos.y + top - 4.0),
                egui::pos2(
                    output.response.rect.right() + 14.0,
                    output.galley_pos.y + bottom + 4.0,
                ),
            );
            if ui.is_rect_visible(rect) {
                shapes.push(egui::Shape::rect_filled(rect, 6.0, p.surface));
                let mut bar = rect.shrink2(egui::vec2(0.0, 4.0));
                bar.set_width(3.0);
                shapes.push(egui::Shape::rect_filled(bar, 2.0, p.accent));
            }
        }
        shapes
    }

    fn paint_equations(&self, ui: &Ui, output: &TextEditOutput, text: &str, caret: Option<usize>) {
        if self.document.equations.is_empty() {
            return;
        }
        let byte = caret.map(|i| byte_at(text, i));
        let width = output.galley.job.wrap.max_width;
        let (mut offset, mut index) = (0, 0);
        for eq in &self.document.equations {
            if let Some(texture) = &eq.texture
                && let Some(size) = eq.size(width, byte)
            {
                index += text[offset..eq.range.start].chars().count();
                offset = eq.range.start;
                let row = output.galley.pos_from_cursor(CCursor::new(index + 1));
                if row.height() == 0.0 {
                    continue;
                }
                let pos = output.galley_pos
                    + egui::vec2(
                        (row.left() - size.x - 2.0).max(0.0),
                        row.center().y - size.y / 2.0,
                    );
                let rect = egui::Rect::from_min_size(pos, size);
                if ui.is_rect_visible(rect) {
                    egui::Image::new((texture.id(), size)).paint_at(ui, rect);
                }
            }
        }
    }

    fn code_blocks(
        &self,
        ui: &mut Ui,
        output: &TextEditOutput,
        tab: &mut Tab,
        index: &RowIndex,
        visible: &Range<usize>,
    ) -> Vec<egui::Shape> {
        use egui::{Button, Rect, RichText, Shape, pos2, vec2};
        let text = &tab.note.text;
        let mut change = None;
        let p = colors(ui);
        let mut shapes = Vec::new();
        let blocks = &self.document.blocks;
        let start = blocks.partition_point(|b| b.range.end <= visible.start);
        for block in blocks[start..]
            .iter()
            .take_while(|b| b.range.start < visible.end)
        {
            let first = output.galley.rows[index.row(block.range.start)].rect();
            let last = output.galley.rows[index.row(block.range.end - 1)].rect();
            if first.height() == 0.0 {
                continue;
            }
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
}
