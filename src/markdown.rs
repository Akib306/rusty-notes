//! Markdown offsets are byte ranges. egui cursors count Unicode scalar values.
//! Every replacement keeps exactly one scalar per source scalar and all line breaks.
use std::ops::Range;

use eframe::egui::{Color32, FontId, Stroke, TextFormat, text::LayoutJob};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

pub const INK: Color32 = Color32::from_rgb(38, 41, 51);
pub const ACCENT: Color32 = Color32::from_rgb(99, 80, 200);
pub const MUTED: Color32 = Color32::from_rgb(112, 115, 132);
pub const COLORS: [(&str, Color32); 5] = [
    ("blue", Color32::from_rgb(40, 104, 194)),
    ("green", Color32::from_rgb(18, 128, 95)),
    ("orange", Color32::from_rgb(189, 92, 19)),
    ("red", Color32::from_rgb(207, 54, 75)),
    ("purple", Color32::from_rgb(138, 71, 184)),
];
const HIDDEN: char = '\u{2060}';

pub fn byte_at(text: &str, character: usize) -> usize {
    text.char_indices()
        .nth(character)
        .map_or(text.len(), |(i, _)| i)
}

pub fn color_span(name: &str) -> String {
    format!("<span style=\"color: {name}\">")
}

fn span_color(tag: &str) -> Option<Color32> {
    let value = tag
        .strip_prefix("<span style=\"color:")?
        .strip_suffix("\">")?
        .trim()
        .trim_end_matches(';')
        .trim();
    COLORS
        .iter()
        .find(|(name, _)| *name == value)
        .map(|(_, color)| *color)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub target: String,
    pub wiki: bool,
    pub label: Range<usize>,
}

enum Effect {
    Heading(u8),
    Bold,
    Italic,
    Strike,
    Code,
    Quote,
    Link,
    Color(Color32),
    Syntax(Range<usize>),
    Symbol(char),
}

struct Mark {
    range: Range<usize>,
    effect: Effect,
}

#[derive(Default)]
pub struct Markdown {
    marks: Vec<Mark>,
    pub links: Vec<Link>,
}

impl Markdown {
    fn mark(&mut self, range: Range<usize>, effect: Effect) {
        if !range.is_empty() {
            self.marks.push(Mark { range, effect });
        }
    }

    fn delimited(&mut self, range: Range<usize>, left: usize, right: usize, effect: Effect) {
        if left + right > range.len() {
            return;
        }
        self.mark(range.clone(), effect);
        self.mark(
            range.start..range.start + left,
            Effect::Syntax(range.clone()),
        );
        self.mark(range.end - right..range.end, Effect::Syntax(range));
    }

    pub fn parse(text: &str) -> Self {
        let options =
            Options::ENABLE_STRIKETHROUGH | Options::ENABLE_WIKILINKS | Options::ENABLE_TASKLISTS;
        let mut doc = Self::default();
        let mut spans = Vec::new();
        for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
            let raw = &text[range.clone()];
            let start = range.start;
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    let content = raw.trim_end_matches(['\r', '\n']);
                    doc.mark(start..start + content.len(), Effect::Heading(level as u8));
                    if content.starts_with('#') {
                        let prefix = content.len()
                            - content
                                .trim_start_matches('#')
                                .trim_start_matches([' ', '\t'])
                                .len();
                        let marker = start..start + prefix;
                        doc.mark(marker.clone(), Effect::Syntax(marker));
                    }
                }
                Event::Start(Tag::Strong) => doc.delimited(range, 2, 2, Effect::Bold),
                Event::Start(Tag::Emphasis) => doc.delimited(range, 1, 1, Effect::Italic),
                Event::Start(Tag::Strikethrough) => {
                    let n = if raw.starts_with("~~") { 2 } else { 1 };
                    doc.delimited(range, n, n, Effect::Strike);
                }
                Event::Code(_) => {
                    let n = raw.len() - raw.trim_start_matches('`').len();
                    doc.delimited(range, n, n, Effect::Code);
                }
                Event::Start(Tag::CodeBlock(_)) => doc.mark(range, Effect::Code),
                Event::Start(Tag::BlockQuote(_)) => {
                    doc.mark(range, Effect::Quote);
                    let mut pos = start;
                    for line in raw.split_inclusive('\n') {
                        if line.starts_with('>') {
                            doc.mark(pos..pos + 1, Effect::Symbol('┃'));
                        }
                        pos += line.len();
                    }
                }
                Event::Start(Tag::Item) if raw.starts_with(['-', '+', '*']) => {
                    if raw
                        .get(2..5)
                        .is_some_and(|s| matches!(s, "[ ]" | "[x]" | "[X]"))
                    {
                        doc.mark(start..start + 2, Effect::Syntax(start..start + 2));
                    } else {
                        doc.mark(start..start + 1, Effect::Symbol('•'));
                    }
                }
                Event::TaskListMarker(done) => {
                    doc.mark(range, Effect::Symbol(if done { '☑' } else { '☐' }));
                }
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }) => {
                    // Remote links remain inert, including their visible destinations.
                    if dest_url.contains(':')
                        || dest_url.starts_with(['/', '#'])
                        || dest_url.is_empty()
                    {
                        continue;
                    }
                    let wiki = matches!(link_type, LinkType::WikiLink { .. });
                    let (left, right) = match link_type {
                        LinkType::WikiLink { has_pothole: true } => {
                            (raw.find('|').unwrap_or(1) + 1, 2)
                        }
                        LinkType::WikiLink { has_pothole: false } => (2, 2),
                        LinkType::Inline => (1, raw.find("](").map_or(1, |i| raw.len() - i)),
                        _ => continue,
                    };
                    if left + right < range.len() {
                        doc.links.push(Link {
                            target: dest_url.into_string(),
                            wiki,
                            label: start + left..range.end - right,
                        });
                        doc.delimited(range, left, right, Effect::Link);
                    }
                }
                Event::InlineHtml(_) if raw.starts_with("<span ") || raw == "<span>" => {
                    spans.push(span_color(raw).map(|color| (range, color)));
                }
                Event::InlineHtml(_) if raw == "</span>" => {
                    if let Some(Some((opener, color))) = spans.pop() {
                        doc.delimited(
                            opener.start..range.end,
                            opener.len(),
                            range.len(),
                            Effect::Color(color),
                        );
                    }
                }
                Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item) => spans.clear(),
                _ => {}
            }
        }
        // Outer styles apply before inner styles, including nested colors.
        doc.marks
            .sort_by_key(|mark| (mark.range.start, std::cmp::Reverse(mark.range.end)));
        doc
    }

    /// Sweep the boundaries of overlapping styles, never allocate a style per character.
    pub fn layout(&self, text: &str, caret: Option<usize>, width: f32) -> LayoutJob {
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        let mut pending = self.marks.iter().peekable();
        let mut active: Vec<&Mark> = Vec::new();
        let mut pos = 0;
        while pos < text.len() {
            active.retain(|m| m.range.end > pos);
            while let Some(mark) = pending.next_if(|m| m.range.start == pos) {
                active.push(mark);
            }
            let mut end = pending.peek().map_or(text.len(), |m| m.range.start);
            let mut fmt = TextFormat {
                font_id: FontId::proportional(17.0),
                line_height: Some(27.0),
                color: INK,
                ..Default::default()
            };
            let mut substitute = None;
            let mut bold = false;
            for mark in &active {
                end = end.min(mark.range.end);
                match &mark.effect {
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
                    Effect::Strike => fmt.strikethrough = Stroke::new(1.0, MUTED),
                    Effect::Code => {
                        fmt.font_id = FontId::monospace(15.0);
                        fmt.color = Color32::from_rgb(149, 62, 89);
                        fmt.background = Color32::from_rgb(248, 241, 244);
                        fmt.background_corner_radius = 3.into();
                    }
                    Effect::Quote => fmt.color = MUTED,
                    Effect::Color(color) => fmt.color = *color,
                    Effect::Link => {
                        fmt.color = ACCENT;
                        fmt.underline = Stroke::new(1.0, ACCENT);
                    }
                    Effect::Syntax(span) => {
                        if caret.is_some_and(|p| span.start < p && p < span.end) {
                            fmt.color = MUTED;
                        } else {
                            substitute = Some(HIDDEN);
                        }
                    }
                    Effect::Symbol(symbol) => {
                        substitute = Some(*symbol);
                        fmt.color = ACCENT;
                    }
                }
            }
            if bold {
                fmt.coords.push("wght", 700.0);
            }
            let part = &text[pos..end];
            if let Some(symbol) = substitute {
                let mut chars = part.chars();
                let first = chars.next().unwrap();
                let mut glyphs = String::new();
                glyphs.push(if first == '\n' { '\n' } else { symbol });
                glyphs.extend(chars.map(|c| if c == '\n' { c } else { HIDDEN }));
                job.append(&glyphs, 0.0, fmt);
            } else {
                job.append(part, 0.0, fmt);
            }
            pos = end;
        }
        job
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visible(text: &str, caret: Option<usize>) -> String {
        let job = Markdown::parse(text).layout(text, caret, 600.0);
        assert_eq!(job.text.chars().count(), text.chars().count());
        assert_eq!(job.text.lines().count(), text.lines().count());
        job.text.replace(HIDDEN, "")
    }

    #[test]
    fn renders_completed_syntax_and_reveals_it_inside_the_span() {
        let text = "# Hello 🌍\n\n**two _words_** and ~~gone~~ with `#[x]`";
        assert_eq!(
            visible(text, Some(text.len())),
            "Hello 🌍\n\ntwo words and gone with #[x]"
        );
        assert_eq!(visible("**bold*", Some(7)), "*bold");
        assert_eq!(visible("**bold**", Some(4)), "**bold**");
        assert_eq!(visible("**bold**", Some(8)), "bold");
        assert_eq!(visible("**still typing", None), "**still typing");
        assert_eq!(
            visible("- item\n- [x] done\n- [ ] later", None),
            "• item\n☑ done\n☐ later"
        );
        let job = Markdown::parse(text).layout(text, None, 600.0);
        assert_eq!(job.sections[0].format.font_id.size, 34.0);
        assert!(
            job.sections
                .iter()
                .any(|s| s.format.italics && !s.format.coords.as_ref().is_empty())
        );
    }

    #[test]
    fn link_targets_and_labels_use_source_byte_offsets() {
        let text = "日 [[Other]] [[Ideas|代案]] [read](One%20two.md) `[[not a link]]`";
        let md = Markdown::parse(text);
        assert_eq!(visible(text, None), "日 Other 代案 read [[not a link]]");
        let links: Vec<_> = md
            .links
            .iter()
            .map(|link| (link.target.as_str(), &text[link.label.clone()], link.wiki))
            .collect();
        assert_eq!(
            links,
            [
                ("Other", "Other", true),
                ("Ideas", "代案", true),
                ("One%20two.md", "read", false)
            ]
        );
        assert_eq!(byte_at(text, 2), 4);
    }

    #[test]
    fn html_requires_a_complete_matching_pair_and_an_allowed_color() {
        let text = "<span style=\"color: green\">**yes**</span>";
        assert_eq!(visible(text, None), "yes");
        let job = Markdown::parse(text).layout(text, None, 400.0);
        assert!(job.sections.iter().any(|s| s.format.color == COLORS[1].1));
        for raw in [
            "<span style=\"color: green\">unfinished",
            "<span style=\"color: cyan\">unknown</span>",
            "<span style=\"color: red; display: none\">unsafe</span>",
            "<script>alert(1)</script>",
            "<img src=\"https://example.org/i\">",
            "[remote](https://example.org)",
            "```\n[[Note]] **code**\n```",
        ] {
            assert_eq!(visible(raw, None), raw);
            assert!(Markdown::parse(raw).links.is_empty());
        }
    }
}
