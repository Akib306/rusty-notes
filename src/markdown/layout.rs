//! Project source-aligned marks into an egui text job without editing the note.
use super::{Effect, HIDDEN, Mark, Markdown};
use crate::theme::Palette;
use eframe::egui::{FontId, Stroke, TextFormat, Ui, Vec2, text::LayoutJob};

impl Markdown {
    #[cfg(test)]
    pub fn layout(&self, text: &str, caret: Option<usize>, width: f32, p: &Palette) -> LayoutJob {
        self.build_job(text, caret, width, p).0
    }

    pub fn live_layout(
        &self,
        ui: &Ui,
        text: &str,
        caret: Option<usize>,
        width: f32,
    ) -> (LayoutJob, Vec<super::Grid>) {
        let (mut job, starts) = self.build_job(text, caret, width, crate::theme::colors(ui));
        let grids = super::table::align(ui, &mut job, &self.tables, &starts);
        (job, grids)
    }

    /// Sweep the boundaries of overlapping styles, never allocate a style per character.
    fn build_job(
        &self,
        text: &str,
        caret: Option<usize>,
        width: f32,
        p: &Palette,
    ) -> (LayoutJob, Vec<usize>) {
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        let mut pending = self.marks.iter().peekable();
        let mut active: Vec<&Mark> = Vec::new();
        let mut starts = Vec::new();
        let mut pos = 0;
        while pos < text.len() {
            active.retain(|m| m.range.end > pos);
            while let Some(mark) = pending.next_if(|m| m.range.start <= pos) {
                if mark.range.end > pos {
                    active.push(mark);
                }
            }
            let mut end = pending.peek().map_or(text.len(), |m| m.range.start);
            for mark in &active {
                end = end.min(mark.range.end);
            }
            let run = self.styled_run(&active, caret, width, p);
            end = run.append(&mut job, text, pos, end);
            if !self.tables.is_empty() {
                starts.resize(job.sections.len(), pos);
            }
            pos = end;
        }
        (job, starts)
    }

    fn styled_run<'a>(
        &self,
        active: &[&'a Mark],
        caret: Option<usize>,
        width: f32,
        p: &Palette,
    ) -> Run<'a> {
        let mut fmt = TextFormat {
            font_id: FontId::proportional(17.0),
            line_height: Some(27.0),
            color: p.ink,
            ..Default::default()
        };
        let mut content = Content::Source;
        let mut preview = None;
        let mut bold = false;
        let mut underline = false;
        for mark in active {
            match &mark.effect {
                Effect::Equation(i) => {
                    let equation = &self.equations[*i];
                    if let Some(size) = equation.size(width, caret) {
                        let left = if equation.target.is_display() {
                            (width - size.x - 4.0).max(0.0) / 2.0
                        } else {
                            0.0
                        };
                        preview = Some(Content::Equation(size, mark.range.end, left));
                    }
                }
                Effect::Picture(i) => {
                    if let Some(size) = self.pictures[*i].size(width) {
                        preview = Some(Content::Picture(size, mark.range.end));
                    }
                }
                Effect::CalloutBoundary => {
                    fmt.line_height = Some(7.0);
                    content = Content::Symbol(HIDDEN);
                }
                Effect::TableRow(header) => {
                    fmt.line_height = Some(32.0);
                    bold |= *header;
                }
                Effect::TableRule => {
                    fmt.line_height = Some(3.0);
                    content = Content::Symbol(HIDDEN);
                }
                Effect::TableGap => {
                    fmt.color = p.border;
                    fmt.font_id = FontId::monospace(17.0);
                    bold = false;
                    content = Content::Symbol('│');
                }
                Effect::Cell => {}
                Effect::Block => {
                    fmt.font_id = FontId::monospace(15.0);
                    fmt.line_height = Some(23.0);
                    fmt.color = p.ink;
                }
                Effect::Token(color) => fmt.color = *color,
                Effect::Fence(opening) => {
                    fmt.line_height = Some(if *opening { 36.0 } else { 12.0 });
                    content = Content::Symbol(HIDDEN);
                }
                Effect::Heading(level) => {
                    let size = match level {
                        1 => 34.0,
                        2 => 24.0,
                        3 => 20.0,
                        _ => 18.0,
                    };
                    fmt.font_id.size = size;
                    fmt.line_height = Some(size + 13.0);
                    bold = true;
                }
                Effect::Bold => bold = true,
                Effect::Italic => fmt.italics = true,
                Effect::Underline => underline = true,
                Effect::Background(index) => {
                    fmt.background = p.highlight(*index);
                    fmt.background_corner_radius = 3.into();
                }
                Effect::Disclosure(i) => {
                    content = Content::Symbol(if self.toggles[*i].collapsed {
                        '▶'
                    } else {
                        '▼'
                    });
                    fmt.color = p.accent;
                }
                Effect::Children(i) => {
                    if self.toggles[*i].collapsed {
                        return Run {
                            fmt: TextFormat {
                                line_height: Some(0.0),
                                ..Default::default()
                            },
                            content: Content::Symbol(HIDDEN),
                        };
                    }
                }
                Effect::ListNumber => fmt.color = p.accent,
                Effect::Completed => {
                    fmt.strikethrough = Stroke::new(1.0, p.muted);
                    fmt.color = p.muted;
                }
                Effect::Strike => fmt.strikethrough = Stroke::new(1.0, p.muted),
                Effect::Code => {
                    fmt.font_id = FontId::monospace(15.0);
                    fmt.color = p.code;
                    fmt.background = p.code_bg;
                    fmt.background_corner_radius = 3.into();
                }
                Effect::Quote => fmt.color = p.muted,
                Effect::Color(color) => fmt.color = p.colors[*color],
                Effect::Link => {
                    fmt.color = p.accent;
                    fmt.underline = Stroke::new(1.0, p.accent);
                }
                Effect::Syntax(span) => {
                    if caret.is_some_and(|p| span.start < p && p < span.end) {
                        fmt.color = p.muted;
                    } else {
                        content = Content::Symbol(HIDDEN);
                    }
                }
                Effect::Symbol(symbol) => {
                    match symbol {
                        '┃' => fmt.font_id = FontId::monospace(17.0),
                        '☑' | '☐' => fmt.font_id.size = 21.0,
                        _ => {}
                    }
                    content = Content::Symbol(*symbol);
                    fmt.color = p.accent;
                }
                Effect::Decoded(value) => {
                    if !caret.is_some_and(|p| mark.range.start < p && p < mark.range.end) {
                        content = Content::Decoded(value, mark.range.start);
                    }
                }
            }
        }
        if underline {
            fmt.underline = Stroke::new(1.0, fmt.color);
        }
        if bold {
            fmt.coords.push("wght", 700.0);
        }

        Run {
            fmt,
            content: preview.unwrap_or(content),
        }
    }
}

enum Content<'a> {
    Source,
    Symbol(char),
    Decoded(&'a str, usize),
    Picture(Vec2, usize),
    Equation(Vec2, usize, f32),
}

struct Run<'a> {
    fmt: TextFormat,
    content: Content<'a>,
}

impl Run<'_> {
    /// A preview occupies its entire source range, even when an outer
    /// style ends halfway through a multiline equation.
    fn append(self, job: &mut LayoutJob, text: &str, start: usize, end: usize) -> usize {
        let mut fmt = self.fmt;
        match self.content {
            Content::Source => job.append(&text[start..end], 0.0, fmt),
            Content::Symbol(symbol) => job.append(&substitute(&text[start..end], symbol), 0.0, fmt),
            Content::Decoded(value, offset) => {
                let skip = text[offset..start].chars().count();
                let count = text[start..end].chars().count();
                let shown: String = value
                    .chars()
                    .chain(std::iter::repeat(HIDDEN))
                    .skip(skip)
                    .take(count)
                    .collect();
                job.append(&shown, 0.0, fmt);
            }
            Content::Equation(size, stop, left) => {
                // Reserve width between opening source positions so a click
                // is mapped inside the equation. Keep an immediate newline.
                fmt.line_height = Some((size.y + 10.0).max(27.0));
                let hidden = HIDDEN.to_string();
                let mut chars = text[start..stop].chars();
                chars.next();
                if !chars.as_str().starts_with('\n') {
                    job.append(&hidden, 0.0, fmt.clone());
                    chars.next();
                }
                job.append(&hidden, left + size.x + 4.0, fmt.clone());
                fmt.line_height = Some(2.0);
                job.append(&substitute(chars.as_str(), HIDDEN), 0.0, fmt);
                return stop;
            }
            Content::Picture(size, stop) => {
                // Spend the first and last marker on visual line breaks
                // when a picture shares its source line with prose.
                let before = start > 0 && !text[..start].ends_with('\n');
                let after = stop < text.len() && !text[stop..].starts_with('\n');
                if before {
                    job.append("\n", 0.0, fmt.clone());
                }
                let count =
                    text[start..stop].chars().count() - usize::from(before) - usize::from(after);
                let mut image = fmt.clone();
                image.line_height = Some(size.y + 12.0);
                job.append(&HIDDEN.to_string().repeat(count), 0.0, image);
                if after {
                    job.append("\n", 0.0, fmt);
                }
                return stop;
            }
        }
        end
    }
}

fn substitute(text: &str, symbol: char) -> String {
    text.chars()
        .enumerate()
        .map(|(i, c)| match c {
            '\n' => '\n',
            _ if i == 0 => symbol,
            _ => HIDDEN,
        })
        .collect()
}
