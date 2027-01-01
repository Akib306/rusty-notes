//! Source-level formatting commands. Selection offsets count Unicode scalars.
use crate::markdown::{self, byte_at};
use std::ops::Range;

#[derive(Clone, Copy)]
pub enum Format {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    CodeBlock,
    Link,
    Table { columns: usize, rows: usize },
    Color(Option<&'static str>),
    Highlight(Option<&'static str>),
}

impl Format {
    pub(super) fn apply(self, text: &mut String, chars: Range<usize>) -> Range<usize> {
        let (left, right) = match self {
            Self::Bold => ("**", "**"),
            Self::Italic => ("_", "_"),
            Self::Underline => ("<u>", "</u>"),
            Self::Strike => ("~~", "~~"),
            Self::Code => ("`", "`"),
            Self::Table { columns, rows } => return insert_table(text, chars, columns, rows),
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
            Self::Color(color) => return apply_color(text, chars, color, false),
            Self::Highlight(color) => return apply_color(text, chars, color, true),
        };
        let start = byte_at(text, chars.start);
        let end = byte_at(text, chars.end);
        let cursor = if text[..start].ends_with(left) && text[end..].starts_with(right) {
            text.replace_range(end..end + right.len(), "");
            text.replace_range(start - left.len()..start, "");
            chars.start - left.chars().count()
        } else {
            text.insert_str(end, right);
            text.insert_str(start, left);
            chars.start + left.chars().count()
        };
        cursor..cursor + chars.len()
    }
}

pub(super) fn blank_row(columns: usize) -> String {
    format!("|{}", "  |".repeat(columns))
}

fn insert_table(
    text: &mut String,
    chars: Range<usize>,
    columns: usize,
    rows: usize,
) -> Range<usize> {
    use std::fmt::Write;

    // A table is a separate block. Keep the current paragraph's inline
    // markup intact and never discard text selected before opening the menu.
    let mut at = byte_at(text, chars.end);
    if at != 0 && !text[..at].ends_with('\n') {
        at += text[at..].find('\n').unwrap_or(text.len() - at);
    }
    let mut block = String::new();
    if at != 0 && !text[..at].ends_with("\n\n") {
        if !text[..at].ends_with('\n') {
            block.push('\n');
        }
        block.push('\n');
    }
    block.push('|');
    let first = text[..at].chars().count() + block.len() + 1;
    for col in 1..=columns {
        write!(block, " Column {col} |").unwrap();
    }
    block.push_str("\n|");
    block.push_str(&" --- |".repeat(columns));
    let row = blank_row(columns);
    for _ in 1..rows {
        block.push('\n');
        block.push_str(&row);
    }
    if !text[at..].starts_with("\n\n") {
        block.push('\n');
        if at < text.len() && !text[at..].starts_with('\n') {
            block.push('\n');
        }
    }
    text.insert_str(at, &block);
    first..first + "Column 1".len()
}

fn apply_color(
    text: &mut String,
    chars: Range<usize>,
    color: Option<&str>,
    highlight: bool,
) -> Range<usize> {
    const CLOSE: &str = "</span>";
    let mut selected = byte_at(text, chars.start)..byte_at(text, chars.end);
    // Triple-click and Select All can include the line terminator. Keep
    // both tags inside the paragraph so they render in Live.
    let raw = &text[selected.clone()];
    if !raw.is_empty() {
        let body = raw.trim_matches('\n');
        if body.is_empty() {
            return chars;
        }
        selected.start += raw.len() - raw.trim_start_matches('\n').len();
        selected.end = selected.start + body.len();
    }
    if text.contains("<span ") {
        let doc = markdown::Markdown::parse(text, None, false);
        // A drag across hidden tags can include either delimiter. Normalize
        // to the text, then look outward through the other color layer.
        let spans = doc.color_spans().filter_map(|(span, name, bg)| {
            let start = span.start + text[span.clone()].find('>')? + 1;
            let body = start..span.end - CLOSE.len();
            Some((span, body, name, bg))
        });
        for (span, body, ..) in spans.clone() {
            if (span.start..=body.start).contains(&selected.start)
                && (body.end..=span.end).contains(&selected.end)
            {
                selected = body;
            }
        }
        let mut wrapped = selected.clone();
        for (span, body, name, bg) in spans.rev() {
            if body != wrapped {
                continue;
            }
            if bg == highlight {
                let replacement = color
                    .filter(|&c| c != name)
                    .map(|c| markdown::color_span(c, highlight))
                    .unwrap_or_default();
                let start = text[..span.start].chars().count()
                    + replacement.chars().count()
                    + text[body.start..selected.start].chars().count();
                let len = text[selected].chars().count();
                if replacement.is_empty() {
                    text.replace_range(body.end..span.end, "");
                }
                text.replace_range(span.start..body.start, &replacement);
                return start..start + len;
            }
            wrapped = span;
        }
    }
    let Some(name) = color else { return chars };
    let open = markdown::color_span(name, highlight);
    let start = text[..selected.start].chars().count() + open.chars().count();
    let len = text[selected.clone()].chars().count();
    text.insert_str(selected.end, CLOSE);
    text.insert_str(selected.start, &open);
    start..start + len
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
        let selected = Format::Underline.apply(&mut text, selected);
        assert_eq!(text, "🌲 <u>研究</u> today");
        let selected = Format::Underline.apply(&mut text, selected);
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

    #[test]
    fn selecting_whole_lines_keeps_color_tags_inside_the_paragraph() {
        let mut text = "\n🌲 Test\n\n".to_owned();
        let all = 0..text.chars().count();
        let selection = Format::Highlight(Some("pink")).apply(&mut text, all);
        assert_eq!(text, "\n<span color=\"pink_bg\">🌲 Test</span>\n\n");
        assert_eq!(
            &text[byte_at(&text, selection.start)..byte_at(&text, selection.end)],
            "🌲 Test"
        );
        let all = 0..text.chars().count();
        let selection = Format::Highlight(None).apply(&mut text, all);
        assert_eq!(text, "\n🌲 Test\n\n");
        assert_eq!(selection, 1..7);
    }

    #[test]
    fn toolbar_reuses_imported_spans_and_distinguishes_highlighting() {
        let mut text = String::from(r#"<span color="red">旅</span>"#);
        let i = text.find('旅').unwrap();
        let selected = Format::Color(Some("blue")).apply(&mut text, i..i + 1);
        assert_eq!(text, r#"<span style="color: blue">旅</span>"#);
        let selected = Format::Highlight(Some("pink")).apply(&mut text, selected);
        assert_eq!(
            text,
            r#"<span style="color: blue"><span color="pink_bg">旅</span></span>"#
        );
        let selected = Format::Highlight(None).apply(&mut text, selected);
        assert_eq!(Format::Color(None).apply(&mut text, selected), 0..1);
        assert_eq!(text, "旅");
    }
}
