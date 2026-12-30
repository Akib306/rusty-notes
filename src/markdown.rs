//! Markdown offsets are byte ranges. egui cursors count Unicode scalar values.
//! Every replacement keeps exactly one scalar per source scalar and all line breaks.
use std::ops::Range;

use eframe::egui::{Color32, FontId, Stroke, TextFormat, text::LayoutJob};
use linkify::{LinkFinder, LinkKind};
use pulldown_cmark::{
    CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd, TextMergeWithOffset,
};

use crate::{
    code::Block,
    images::{Picture, Target},
    theme::{COLOR_NAMES, Palette},
};

const HIDDEN: char = '\u{2060}';

pub fn byte_at(text: &str, character: usize) -> usize {
    text.char_indices()
        .nth(character)
        .map_or(text.len(), |(i, _)| i)
}

pub fn color_span(name: &str) -> String {
    format!("<span style=\"color: {name}\">")
}

fn span_color(tag: &str) -> Option<usize> {
    let value = tag
        .strip_prefix("<span style=\"color:")?
        .strip_suffix("\">")?
        .trim()
        .trim_end_matches(';')
        .trim();
    COLOR_NAMES.iter().position(|name| *name == value)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destination {
    Note,
    Wiki,
    Web,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub target: String,
    pub destination: Destination,
    pub label: Range<usize>,
}

/// Only HTTP(S) destinations can leave the editor. In particular, never
/// forward an arbitrary URI scheme or a file path to the system URL handler.
pub fn is_web_url(target: &str) -> bool {
    let Some((scheme, rest)) = target.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && !authority.is_empty()
        && !authority.contains('@')
        && !target.contains(['\\', '<', '>'])
        && !target.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn web_address(target: &str, finder: &LinkFinder) -> Option<String> {
    if is_web_url(target) {
        return Some(target.to_owned());
    }
    // Preserve relative note paths and filenames, including bare "Plan.md".
    let path = target.split(['?', '#']).next().unwrap_or_default();
    if target.contains("://") || crate::vault::is_markdown(std::path::Path::new(path)) {
        return None;
    }
    let candidate = finder.links(target).next()?;
    if candidate.as_str() != target || *candidate.kind() != LinkKind::Url {
        return None;
    }
    let address = format!("https://{target}");
    is_web_url(&address).then_some(address)
}

enum Effect {
    Picture(usize),
    Block,
    Fence(bool),
    Token(Color32),
    Heading(u8),
    Bold,
    Italic,
    Strike,
    Code,
    Quote,
    Link,
    Color(usize),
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
    pub blocks: Vec<Block>,
    pub pictures: Vec<Picture>,
    pub tasks: Vec<Range<usize>>,
    pub rules: Vec<usize>,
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

    pub fn parse(source: &str, draft: Option<usize>, dark: bool) -> Self {
        let mut doc = Self::default();
        // Mask only the line under construction. Byte offsets after it must
        // stay valid, and typing a fence must not restyle the rest of the note.
        let masked;
        let text = if let Some(start) = draft
            && let Some(tail) = source.get(start..)
        {
            let end = start + tail.find('\n').unwrap_or(tail.len());
            masked = format!(
                "{}{}{}",
                &source[..start],
                " ".repeat(end - start),
                &source[end..]
            );
            masked.as_str()
        } else {
            source
        };
        let options =
            Options::ENABLE_STRIKETHROUGH | Options::ENABLE_WIKILINKS | Options::ENABLE_TASKLISTS;
        let mut finder = LinkFinder::new();
        finder.url_must_have_scheme(false);
        let mut spans = Vec::new();
        let mut in_link = false;
        let mut in_code = false;
        let mut in_image = false;
        let events = Parser::new_ext(text, options).into_offset_iter();
        for (event, range) in TextMergeWithOffset::new(events) {
            let raw = &text[range.clone()];
            let start = range.start;
            match event {
                Event::End(TagEnd::Image) => in_image = false,
                _ if in_image => continue,
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    ..
                }) => {
                    in_image = true;
                    if !raw.contains('\n') && !dest_url.contains(':') && !dest_url.starts_with('/')
                    {
                        let target = Target {
                            path: dest_url.into_string(),
                            wiki: matches!(link_type, LinkType::WikiLink { .. }),
                        };
                        doc.mark(range.clone(), Effect::Picture(doc.pictures.len()));
                        doc.pictures.push(Picture {
                            range,
                            target,
                            texture: None,
                        });
                    }
                }
                Event::Rule => {
                    doc.rules.push(start);
                    doc.mark(range, Effect::Symbol(HIDDEN));
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    let content = raw.trim_end_matches(['\r', '\n']);
                    let heading = if let Some((heading, underline)) = content.rsplit_once('\n')
                        && underline.trim().starts_with(['=', '-'])
                    {
                        doc.mark(
                            start + heading.len() + 1..start + content.len(),
                            Effect::Symbol(HIDDEN),
                        );
                        heading
                    } else {
                        content
                    };
                    doc.mark(start..start + heading.len(), Effect::Heading(level as u8));
                    if content.starts_with('#') {
                        let prefix = content.len()
                            - content
                                .trim_start_matches('#')
                                .trim_start_matches([' ', '\t'])
                                .len();
                        let marker = start..start + prefix;
                        doc.mark(marker.clone(), Effect::Syntax(marker));
                        let suffix = content.trim_end().trim_end_matches('#');
                        if suffix.ends_with([' ', '\t']) && suffix.len() < content.trim_end().len()
                        {
                            let mark = start + suffix.len()..start + content.len();
                            doc.mark(mark.clone(), Effect::Syntax(mark));
                        }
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
                Event::Start(Tag::CodeBlock(kind)) => {
                    in_code = true;
                    doc.mark(range.clone(), Effect::Block);
                    if let CodeBlockKind::Fenced(_) = kind {
                        let block = Block::fenced(text, range.clone());
                        doc.mark(start..block.body.start, Effect::Fence(true));
                        doc.mark(block.body.end..range.end, Effect::Fence(false));
                        block.highlight(source, dark, |span, color| {
                            doc.mark(span, Effect::Token(color))
                        });
                        doc.blocks.push(block);
                    }
                }
                Event::End(TagEnd::CodeBlock) => in_code = false,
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
                    doc.tasks.push(range.clone());
                    doc.mark(range, Effect::Symbol(if done { '☑' } else { '☐' }));
                }
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }) => {
                    in_link = true;
                    let wiki = matches!(link_type, LinkType::WikiLink { .. });
                    let (left, right) = match link_type {
                        LinkType::WikiLink { has_pothole: true } => {
                            (raw.find('|').unwrap_or(1) + 1, 2)
                        }
                        LinkType::WikiLink { has_pothole: false } => (2, 2),
                        LinkType::Inline => (1, raw.rfind("](").map_or(1, |i| raw.len() - i)),
                        LinkType::Autolink => (1, 1),
                        LinkType::Reference | LinkType::Collapsed => {
                            (1, raw.find("][").map_or(1, |i| raw.len() - i))
                        }
                        LinkType::Shortcut => (1, 1),
                        _ => continue,
                    };
                    let (destination, target) = if let Some(url) = web_address(&dest_url, &finder) {
                        (Destination::Web, url)
                    } else if dest_url.is_empty()
                        || dest_url.contains([':', '\\'])
                        || dest_url.starts_with(['/', '#'])
                    {
                        continue;
                    } else {
                        (
                            if wiki {
                                Destination::Wiki
                            } else {
                                Destination::Note
                            },
                            dest_url.into_string(),
                        )
                    };
                    if left + right < range.len() {
                        doc.links.push(Link {
                            target,
                            destination,
                            label: start + left..range.end - right,
                        });
                        doc.delimited(range, left, right, Effect::Link);
                    }
                }
                Event::End(TagEnd::Link) => in_link = false,
                Event::Text(_) if !in_code && !in_link => {
                    for found in finder
                        .links(raw)
                        .filter(|link| *link.kind() == LinkKind::Url)
                    {
                        if let Some(target) = web_address(found.as_str(), &finder) {
                            let label = start + found.start()..start + found.end();
                            doc.mark(label.clone(), Effect::Link);
                            doc.links.push(Link {
                                target,
                                destination: Destination::Web,
                                label,
                            });
                        }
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
    pub fn layout(&self, text: &str, caret: Option<usize>, width: f32, p: &Palette) -> LayoutJob {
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
                color: p.ink,
                ..Default::default()
            };
            let mut substitute = None;
            let mut bold = false;
            let mut picture = None;
            for mark in &active {
                end = end.min(mark.range.end);
                match &mark.effect {
                    Effect::Picture(i) => picture = self.pictures[*i].size(width),
                    Effect::Block => {
                        fmt.font_id = FontId::monospace(15.0);
                        fmt.line_height = Some(23.0);
                        fmt.color = p.ink;
                    }
                    Effect::Token(color) => fmt.color = *color,
                    Effect::Fence(opening) => {
                        fmt.line_height = Some(if *opening { 36.0 } else { 12.0 });
                        substitute = Some(HIDDEN);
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
                            substitute = Some(HIDDEN);
                        }
                    }
                    Effect::Symbol(symbol) => {
                        substitute = Some(*symbol);
                        fmt.color = p.accent;
                    }
                }
            }
            if bold {
                fmt.coords.push("wght", 700.0);
            }
            let part = &text[pos..end];
            if let Some(size) = picture {
                // Use the first and last marker for visual line breaks when a
                // picture shares its source line with prose. Cursor counts stay exact.
                let before = pos > 0 && !text[..pos].ends_with('\n');
                let after = end < text.len() && !text[end..].starts_with('\n');
                if before {
                    job.append("\n", 0.0, fmt.clone());
                }
                let count = part.chars().count() - usize::from(before) - usize::from(after);
                let mut image = fmt.clone();
                image.line_height = Some(size.y + 12.0);
                job.append(&HIDDEN.to_string().repeat(count), 0.0, image);
                if after {
                    job.append("\n", 0.0, fmt);
                }
            } else if let Some(symbol) = substitute {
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
        let job =
            Markdown::parse(text, None, false).layout(text, caret, 600.0, &crate::theme::LIGHT);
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
            visible("Title\n====\n\n---\n\n## Subhead ##", None),
            "Title\n\n\n\n\nSubhead "
        );
        assert_eq!(
            visible("- item\n- [x] done\n- [ ] later", None),
            "• item\n☑ done\n☐ later"
        );
        let job =
            Markdown::parse(text, None, false).layout(text, None, 600.0, &crate::theme::LIGHT);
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
        let md = Markdown::parse(text, None, false);
        assert_eq!(visible(text, None), "日 Other 代案 read [[not a link]]");
        let links: Vec<_> = md
            .links
            .iter()
            .map(|link| {
                (
                    link.target.as_str(),
                    &text[link.label.clone()],
                    link.destination == Destination::Wiki,
                )
            })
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
    fn draft_has_no_style_symbols_or_clickable_links_and_keeps_offsets() {
        let start = "# Title\n".len();
        for line in [
            "# 🌈 Heading",
            "**bold**",
            "- [x] ✓",
            "> quote",
            "[[Note]]",
            "[site](https://example.org)",
            "https://example.org",
            "```",
        ] {
            let text = format!("# Title\n{line}\n\n**after**");
            let doc = Markdown::parse(&text, Some(start), false);
            let job = doc.layout(&text, None, 600.0, &crate::theme::LIGHT);
            assert_eq!(
                job.text.replace(HIDDEN, ""),
                format!("Title\n{line}\n\nafter")
            );
            assert!(doc.links.is_empty());
            let draft = job
                .sections
                .iter()
                .find(|s| job.text[s.byte_range.start.0..s.byte_range.end.0].contains(line))
                .unwrap();
            assert_eq!(draft.format.font_id, FontId::proportional(17.0));
            assert!(draft.format.coords.as_ref().is_empty());
        }
    }

    #[test]
    fn web_links_are_distinct_from_notes_and_skip_code_images_and_unsafe_schemes() {
        let text = "旅 [site](https://example.org/page?d=2#here) <http://example.net> \
            (https://example.org/a_b?x=1&y=2), www.example.com. [[https://example.com|wiki]] \
            [note](Plan.md) [[Plan]] [docs](example.com/docs)";
        let doc = Markdown::parse(text, None, false);
        let links: Vec<_> = doc
            .links
            .iter()
            .map(|link| {
                (
                    &text[link.label.clone()],
                    link.target.as_str(),
                    link.destination,
                )
            })
            .collect();
        assert_eq!(
            links,
            [
                (
                    "site",
                    "https://example.org/page?d=2#here",
                    Destination::Web
                ),
                ("http://example.net", "http://example.net", Destination::Web),
                (
                    "https://example.org/a_b?x=1&y=2",
                    "https://example.org/a_b?x=1&y=2",
                    Destination::Web
                ),
                (
                    "www.example.com",
                    "https://www.example.com",
                    Destination::Web
                ),
                ("wiki", "https://example.com", Destination::Web),
                ("note", "Plan.md", Destination::Note),
                ("Plan", "Plan", Destination::Wiki),
                ("docs", "https://example.com/docs", Destination::Web),
            ]
        );
        for raw in [
            "`https://example.org`",
            "```\nhttps://example.org\n```",
            "[https://example.org](javascript:alert)",
            "![alt](https://example.org/x.png)",
            "ftp://example.org",
            "[file](file:///etc/hosts)",
            "Plan.md",
            "[bad](https://name@example.org)",
            "[bad](http:///missing)",
        ] {
            assert!(Markdown::parse(raw, None, false).links.is_empty(), "{raw}");
        }
    }

    #[test]
    fn html_requires_a_complete_matching_pair_and_an_allowed_color() {
        let text = "<span style=\"color: green\">**yes**</span>";
        assert_eq!(visible(text, None), "yes");
        let job =
            Markdown::parse(text, None, false).layout(text, None, 400.0, &crate::theme::LIGHT);
        assert!(
            job.sections
                .iter()
                .any(|s| s.format.color == crate::theme::LIGHT.colors[1])
        );
        for raw in [
            "<span style=\"color: green\">unfinished",
            "<span style=\"color: cyan\">unknown</span>",
            "<span style=\"color: red; display: none\">unsafe</span>",
            "<script>alert(1)</script>",
            "<img src=\"https://example.org/i\">",
            "[unsafe](file:///tmp/data)",
        ] {
            assert_eq!(visible(raw, None), raw);
            assert!(Markdown::parse(raw, None, false).links.is_empty());
        }
    }
}
