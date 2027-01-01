//! Markdown offsets are byte ranges. egui cursors count Unicode scalar values.
//! Every replacement keeps exactly one scalar per source scalar and all line breaks.
mod blocks;
pub(crate) mod callout;
mod inline;
mod layout;
mod links;
mod notion;
mod table;
#[cfg(test)]
mod tests_live;
pub use inline::{color_span, preceding_color};
#[cfg(target_os = "macos")]
pub use links::is_web_url;
pub use links::{Destination, Link};
pub use table::Grid;

use std::ops::Range;

use eframe::egui::Color32;
use linkify::LinkFinder;
use pulldown_cmark::{
    CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd, TextMergeWithOffset,
};

use crate::{
    code::Block,
    images::{Picture, Target},
    math::Equation,
};

const HIDDEN: char = '\u{2060}';

pub const TOGGLE_MARKER: &str = "> [!toggle] ";

// Content and occurrence distinguish repeated groups without tying view
// state to byte offsets that change whenever an earlier line is edited.
pub type ToggleKey = (blake3::Hash, usize);

pub fn byte_at(text: &str, character: usize) -> usize {
    if character >= text.len() {
        return text.len();
    }
    if text.as_bytes()[..character].is_ascii() {
        return character;
    }
    text.char_indices()
        .nth(character)
        .map_or(text.len(), |(i, _)| i)
}

enum Effect {
    Picture(usize),
    Equation(usize),
    CalloutBoundary,
    TableRow(bool),
    TableRule,
    TableGap,
    Cell,
    Block,
    Fence(bool),
    Token(Color32),
    Heading(u8),
    Bold,
    Italic,
    Underline,
    Background(usize),
    Strike,
    Completed,
    ListNumber,
    Disclosure(usize),
    Children(usize),
    Code,
    Quote,
    Link,
    Color(usize),
    Syntax(Range<usize>),
    Symbol(char),
    Decoded(String),
}

struct Mark {
    range: Range<usize>,
    effect: Effect,
}

#[derive(Default)]
pub struct Markdown {
    marks: Vec<Mark>,
    tables: Vec<table::Table>,
    pub links: Vec<Link>,
    pub blocks: Vec<Block>,
    pub pictures: Vec<Picture>,
    pub equations: Vec<Equation>,
    pub tasks: Vec<Range<usize>>,
    pub rules: Vec<usize>,
    pub callouts: Vec<Range<usize>>,
    pub toggles: Vec<blocks::Toggle>,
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
        let options = Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_TABLES
            | Options::ENABLE_WIKILINKS;
        let callouts = callout::prepare(text, options, &mut doc);
        let normalize_math = notion::needs_math_normalization(&callouts);
        let prepared = notion::prepare(&callouts, options, &mut doc, dark, draft, normalize_math);
        let mut finder = LinkFinder::new();
        finder.url_must_have_scheme(false);
        let mut tags = inline::InlineTags::default();
        let mut table = None;
        let mut in_link = false;
        let mut code_block = None;
        let mut image_depth = 0;
        let parser = Parser::new_ext(&prepared, options | Options::ENABLE_MATH);
        for (_, definition) in parser.reference_definitions().iter() {
            doc.mark(
                definition.span.clone(),
                Effect::Syntax(definition.span.clone()),
            );
        }
        let mut decoded = Vec::new();
        let mut code = false;
        let mut images = 0_usize;
        let events = parser
            .into_offset_iter()
            .inspect(|(event, range)| match event {
                Event::Start(Tag::CodeBlock(_)) => code = true,
                Event::End(TagEnd::CodeBlock) => code = false,
                Event::Start(Tag::Image { .. }) => images += 1,
                Event::End(TagEnd::Image) => images -= 1,
                Event::Text(value) if !code && images == 0 => {
                    let raw = &text[range.clone()];
                    if raw.starts_with('&') && raw.ends_with(';') && value.as_ref() != raw {
                        decoded.push((range.clone(), value.replace(['\r', '\n'], " ")));
                    }
                }
                _ => {}
            });
        for (event, mut range) in TextMergeWithOffset::new(events) {
            if matches!(
                event,
                Event::Start(
                    Tag::Link {
                        link_type: LinkType::Collapsed,
                        ..
                    } | Tag::Image {
                        link_type: LinkType::Collapsed,
                        ..
                    }
                )
            ) && text[range.end..].starts_with("[]")
            {
                range.end += 2;
            }
            let raw = &text[range.clone()];
            let start = range.start;
            match event {
                Event::End(TagEnd::Image) => image_depth -= 1,
                Event::Start(Tag::Image { .. }) if image_depth > 0 => image_depth += 1,
                _ if image_depth > 0 => continue,
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    ..
                }) => {
                    image_depth = 1;
                    if table.is_none()
                        && !raw.contains('\n')
                        && !dest_url.contains(':')
                        && !dest_url.starts_with('/')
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
                Event::Start(Tag::Table(align)) => table = Some(table::Table::new(range, align)),
                Event::Start(Tag::TableHead | Tag::TableRow) => {
                    if let Some(table) = &mut table {
                        table.row(range);
                    }
                }
                Event::Start(Tag::TableCell) => {
                    if let Some(table) = &mut table {
                        table.cell(range);
                    }
                }
                Event::End(TagEnd::Table) => {
                    if let Some(table) = table.take() {
                        table.finish(text, &mut doc);
                    }
                }
                Event::End(TagEnd::Paragraph) => tags.clear(),
                Event::InlineMath(latex) | Event::DisplayMath(latex) => {
                    let double = raw.starts_with("$$");
                    let standalone = notion::on_own_line(text, &range);
                    // Retain native multiline equations inside a container.
                    let nested = double && raw.contains('\n') && !standalone;
                    if (!normalize_math || nested) && !draft.is_some_and(|i| range.contains(&i)) {
                        let n = if double { 2 } else { 1 };
                        doc.mark(start..start + n, Effect::Syntax(range.clone()));
                        doc.mark(range.end - n..range.end, Effect::Syntax(range.clone()));
                        doc.equation(range, &latex, double && (standalone || nested), dark);
                    }
                }
                Event::Rule => {
                    doc.rules.push(start);
                    doc.mark(range, Effect::Symbol(HIDDEN));
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    doc.heading(raw, start, level as u8);
                }
                Event::Start(Tag::Strong) => doc.delimited(range, 2, 2, Effect::Bold),
                Event::Start(Tag::Emphasis) => doc.delimited(range, 1, 1, Effect::Italic),
                Event::Start(Tag::Strikethrough) => {
                    let n = if raw.starts_with("~~") { 2 } else { 1 };
                    doc.delimited(range, n, n, Effect::Strike);
                }
                Event::Code(_) => {
                    let n = raw.len() - raw.trim_start_matches('`').len();
                    let effect = if table.as_ref().is_some_and(table::Table::single_column) {
                        Effect::Block
                    } else {
                        Effect::Code
                    };
                    doc.delimited(range, n, n, effect);
                }
                Event::Start(Tag::CodeBlock(kind)) => code_block = Some((kind, start)),
                Event::Text(_) if code_block.is_some() => {
                    if let Some((_, body_end)) = &mut code_block {
                        *body_end = range.end;
                    }
                }
                Event::End(TagEnd::CodeBlock) => {
                    if let Some((kind, body_end)) = code_block.take() {
                        let block = matches!(kind, CodeBlockKind::Fenced(_)).then(|| {
                            let mut block = Block::fenced(&prepared, range.clone());
                            if draft.is_none() {
                                block.body.end = body_end.max(block.body.start);
                            }
                            block
                        });
                        doc.code_block(source, range, block, dark);
                    }
                }
                Event::Start(Tag::BlockQuote(_)) => doc.quote(text, range),
                Event::Start(Tag::Item) => doc.item(text, range),
                Event::TaskListMarker(done) => doc.task(text, range, done),
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }) => {
                    in_link = true;
                    doc.link(raw, range, link_type, dest_url, &finder);
                }
                Event::End(TagEnd::Link) => in_link = false,
                Event::Text(_) if !in_link => {
                    if table.is_none() {
                        doc.line_prefix(text, raw, start);
                    }
                    doc.bare_urls(text, &prepared, range, &finder);
                }
                Event::InlineHtml(_) => tags.visit(&mut doc, raw, range),
                Event::End(TagEnd::Heading(_) | TagEnd::Item | TagEnd::TableCell) => tags.clear(),
                _ => {}
            }
        }
        for (range, value) in decoded {
            doc.mark(range, Effect::Decoded(value));
        }
        doc.order_equations();
        let mut occurrences = std::collections::HashMap::new();
        for toggle in &mut doc.toggles {
            let count = occurrences.entry(toggle.key.0).or_insert(0);
            toggle.key.1 = *count;
            *count += 1;
        }
        // Outer styles apply before inner styles, including nested colors.
        doc.marks
            .sort_by_key(|mark| (mark.range.start, std::cmp::Reverse(mark.range.end)));
        doc
    }

    pub fn completes_inline(&self, at: usize, typed: char) -> bool {
        self.marks.iter().any(|mark| {
            mark.range.end == at
                && matches!(
                    (&mark.effect, typed),
                    (Effect::Bold | Effect::Italic, '*' | '_')
                        | (Effect::Strike, '~')
                        | (Effect::Code, '`')
                        | (Effect::Underline, '>')
                        | (Effect::Link, ')' | ']' | '>' | ' ')
                        | (Effect::Equation(_), '$')
                )
        })
    }

    fn order_equations(&mut self) {
        if self
            .equations
            .is_sorted_by_key(|equation| equation.range.start)
        {
            return;
        }
        let mut numbered: Vec<_> = self.equations.drain(..).enumerate().collect();
        numbered.sort_unstable_by_key(|(_, equation)| equation.range.start);
        let mut indices = vec![0; numbered.len()];
        for (old, equation) in numbered {
            indices[old] = self.equations.len();
            self.equations.push(equation);
        }
        for mark in &mut self.marks {
            if let Effect::Equation(index) = &mut mark.effect {
                *index = indices[*index];
            }
        }
    }

    fn equation(&mut self, range: Range<usize>, latex: &str, display: bool, dark: bool) {
        if let Some(eq) = Equation::new(
            range.clone(),
            latex,
            display,
            crate::theme::palette(dark).ink,
        ) {
            self.mark(range, Effect::Equation(self.equations.len()));
            self.equations.push(eq);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::FontId;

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
        let passive =
            "person@example.org [Mail](mailto:person@example.org) [Heading](#title) [Root](/path)";
        assert_eq!(
            visible(passive, None),
            "person@example.org Mail Heading Root"
        );
        assert!(Markdown::parse(passive, None, false).links.is_empty());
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
