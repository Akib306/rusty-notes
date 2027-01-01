//! Parse tables from CommonMark cell offsets. Measure the styled cell contents
//! only when laying out a table, so links and formatting stay in TextEdit.
use eframe::epaint::text::ByteRangeExt;
use std::ops::Range;

use eframe::egui::{FontId, Ui, text::LayoutJob};
use pulldown_cmark::Alignment;

use super::{Effect, Markdown};

pub(super) struct Table {
    range: Range<usize>,
    align: Vec<Alignment>,
    rows: Vec<Row>,
}

struct Row {
    range: Range<usize>,
    cells: Vec<Range<usize>>,
}

pub enum TableStep {
    Select(Range<usize>),
    AddRow { at: usize, columns: usize },
}

impl Markdown {
    fn cell_at(&self, selected: Range<usize>) -> Option<(&Table, usize, usize)> {
        let index = self
            .tables
            .partition_point(|t| t.range.end < selected.start);
        let table = self.tables.get(index)?;
        let row = table
            .rows
            .partition_point(|r| r.range.start <= selected.start)
            .checked_sub(1)?;
        let line = table.rows.get(row)?;
        let col = line.cells.iter().position(|cell| {
            cell.start < line.range.end && cell.start <= selected.start && selected.end <= cell.end
        })?;
        Some((table, row, col))
    }

    pub fn in_table_cell(&self, at: usize) -> bool {
        self.cell_at(at..at).is_some()
    }

    pub fn cell_content_at(&self, text: &str, at: usize) -> Option<Range<usize>> {
        let (table, row, col) = self.cell_at(at..at)?;
        Some(cell_content(text, &table.rows[row].cells[col]))
    }

    /// Navigate real source cells, skipping the rule and any trailing
    /// placeholders pulldown-cmark synthesizes for short rows.
    pub fn table_step(&self, text: &str, selected: Range<usize>, back: bool) -> Option<TableStep> {
        let (table, row, col) = self.cell_at(selected)?;
        let columns = table.align.len();
        let mut index = row * columns + col;
        loop {
            index = if back {
                index.checked_sub(1)?
            } else {
                index + 1
            };
            let Some(line) = table.rows.get(index / columns) else {
                let at = text[..table.range.end].trim_end_matches(['\r', '\n']).len();
                return Some(TableStep::AddRow { at, columns });
            };
            let cell = &line.cells[index % columns];
            if cell.start == line.range.end {
                continue;
            }
            return Some(TableStep::Select(cell_content(text, cell)));
        }
    }
}

fn cell_content(text: &str, cell: &Range<usize>) -> Range<usize> {
    let raw = &text[cell.clone()];
    let start = if raw.trim().is_empty() {
        cell.start + usize::from(raw.starts_with(' '))
    } else {
        cell.start + raw.len() - raw.trim_start().len()
    };
    start..start + raw.trim().len()
}

impl Table {
    pub fn new(range: Range<usize>, align: Vec<Alignment>) -> Self {
        Self {
            range,
            align,
            rows: Vec::new(),
        }
    }

    pub fn row(&mut self, range: Range<usize>) {
        self.rows.push(Row {
            range,
            cells: Vec::new(),
        });
    }

    pub fn cell(&mut self, range: Range<usize>) {
        if let Some(row) = self.rows.last_mut() {
            row.cells.push(range);
        }
    }

    pub fn single_column(&self) -> bool {
        self.align.len() == 1
    }

    pub fn finish(self, text: &str, doc: &mut Markdown) {
        let Some(header) = self.rows.first() else {
            return;
        };
        if self.align.is_empty()
            || !self
                .rows
                .iter()
                .all(|row| row.valid(text, self.align.len()))
        {
            return;
        }
        let separator_end = self
            .rows
            .get(1)
            .map_or(self.range.end, |row| row.range.start);
        doc.mark(header.range.end..separator_end, Effect::TableRule);
        let flattened = self.single_column();
        if flattened {
            doc.rules.push(header.range.end);
        }
        let gap = || {
            if flattened {
                Effect::Symbol(super::HIDDEN)
            } else {
                Effect::TableGap
            }
        };
        for (index, row) in self.rows.iter().enumerate() {
            if !flattened {
                doc.mark(row.range.clone(), Effect::TableRow(index == 0));
            }
            if text[row.range.clone()].trim() == "|" {
                doc.mark(row.range.clone(), Effect::Syntax(row.range.clone()));
                continue;
            }
            let mut offset = row.range.start;
            for cell in &row.cells {
                if cell.start == row.range.end {
                    break; // Synthesized trailing cell with no source bytes.
                }
                let raw = &text[cell.clone()];
                let start = cell.start + raw.len() - raw.trim_start().len();
                let end = start + raw.trim().len();
                doc.mark(offset..cell.start, gap());
                doc.mark(cell.start..start, Effect::Symbol(super::HIDDEN));
                doc.mark(start..end, Effect::Cell);
                for (relative, _) in raw.match_indices("\\|") {
                    let backslash = cell.start + relative;
                    doc.mark(backslash..backslash + 1, Effect::Syntax(cell.clone()));
                }
                doc.mark(end..cell.end, Effect::Symbol(super::HIDDEN));
                offset = cell.end;
            }
            let end =
                row.range.start + text[row.range.clone()].trim_end_matches(['\n', '\r']).len();
            let rest = &text[offset..end];
            if rest.trim_start().starts_with('|') {
                let boundary = offset + rest.find('|').unwrap_or_default() + 1;
                doc.mark(offset..boundary, gap());
                if boundary < end {
                    doc.mark(boundary..end, Effect::Syntax(row.range.clone()));
                }
            } else {
                doc.mark(offset..end, gap());
            }
        }
        if !flattened {
            doc.tables.push(self);
        }
    }
}

impl Row {
    fn valid(&self, text: &str, columns: usize) -> bool {
        if self.cells.len() != columns {
            return false;
        }
        let mut offset = self.range.start;
        for cell in &self.cells {
            if cell.start == self.range.end && cell.is_empty() {
                break;
            }
            if cell.start < offset
                || cell.end > self.range.end
                || !matches!(text[offset..cell.start].trim(), "" | "|")
            {
                return false;
            }
            offset = cell.end;
        }
        let tail = text[offset..self.range.end].trim();
        tail.is_empty() || tail.starts_with('|')
    }
}

/// Positions of the column boundaries, in points relative to the text origin.
pub struct Grid {
    pub start: usize,
    pub rows: usize,
    pub boundaries: Vec<f32>,
}

struct Cell {
    sections: Range<usize>,
    width: f32,
}

impl Cell {
    fn measure(
        job: &LayoutJob,
        starts: &[usize],
        source: &Range<usize>,
        fonts: &mut eframe::epaint::text::FontsView<'_>,
    ) -> Self {
        let first = starts.partition_point(|&s| s < source.start);
        let end = starts.partition_point(|&s| s < source.end);
        let mut content = LayoutJob::default();
        for section in &job.sections[first..end] {
            content.append(
                &job.text[section.byte_range.as_usize()],
                section.leading_space,
                section.format.clone(),
            );
        }
        Self {
            sections: first..end,
            width: fonts.layout_job(content).size().x,
        }
    }
}

const PAD: f32 = 10.0;

/// On narrow screens keep readable separators and normal line wrapping.
/// When the table fits, shift each column into place using the actual font.
pub(super) fn align(ui: &Ui, job: &mut LayoutJob, tables: &[Table], starts: &[usize]) -> Vec<Grid> {
    if tables.is_empty() {
        return Vec::new();
    }
    ui.fonts_mut(|fonts| {
        let bar = fonts.glyph_width(&FontId::monospace(17.0), '│');
        tables
            .iter()
            .filter_map(|table| {
                if table.rows.iter().any(|row| {
                    row.cells
                        .last()
                        .is_some_and(|cell| cell.start == row.range.end)
                }) {
                    return None;
                }
                let mut widths = vec![0.0_f32; table.align.len()];
                let mut cells = Vec::new();
                for row in &table.rows {
                    for (column, range) in row.cells.iter().enumerate() {
                        let cell = Cell::measure(job, starts, range, fonts);
                        widths[column] = widths[column].max(cell.width);
                        cells.push(cell);
                    }
                }
                let mut x = bar / 2.0;
                let mut boundaries = vec![x];
                for w in &widths {
                    x += w + 2.0 * PAD + bar;
                    boundaries.push(x);
                }
                if x + bar / 2.0 > job.wrap.max_width {
                    return None;
                }
                for (row, measured) in table.rows.iter().zip(cells.chunks_exact(widths.len())) {
                    // A leading pipe is optional, even within the same table.
                    let left = if row.cells[0].start == row.range.start {
                        bar
                    } else {
                        0.0
                    };
                    pad_cells(job, measured, &widths, &table.align, left);
                }
                Some(Grid {
                    start: table.range.start,
                    rows: table.rows.len(),
                    boundaries,
                })
            })
            .collect()
    })
}

fn pad_cells(job: &mut LayoutJob, cells: &[Cell], widths: &[f32], align: &[Alignment], left: f32) {
    for (i, cell) in cells.iter().enumerate() {
        let extra = widths[i] - cell.width;
        let shift = match align[i] {
            Alignment::Right => extra,
            Alignment::Center => extra / 2.0,
            _ => 0.0,
        };
        let before = PAD + shift + if i == 0 { left } else { 0.0 };
        let mut after = PAD + extra - shift;
        if cell.sections.is_empty() {
            after += before;
        } else {
            job.sections[cell.sections.start].leading_space += before;
        }
        if let Some(section) = job.sections.get_mut(cell.sections.end)
            && job.text[section.byte_range.as_usize()].starts_with('│')
        {
            section.leading_space += after;
        }
    }
}
