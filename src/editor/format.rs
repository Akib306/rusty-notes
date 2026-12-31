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
    Color(Option<&'static str>),
    Highlight(Option<&'static str>),
}

impl Format {
    pub(super) fn apply(self, text: &mut String, chars: Range<usize>) -> Range<usize> {
        let open;
        let (left, right) = match self {
            Self::Bold => ("**", "**"),
            Self::Italic => ("_", "_"),
            Self::Underline => ("<u>", "</u>"),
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
            Self::Color(color) | Self::Highlight(color) => {
                open = color
                    .map(|name| markdown::color_span(name, matches!(self, Self::Highlight(_))))
                    .unwrap_or_default();
                (open.as_str(), "</span>")
            }
        };
        let mut start = byte_at(text, chars.start);
        let mut end = byte_at(text, chars.end);
        let mut cursor = chars.start;
        let before = &text[..start];
        let existing = match self {
            Self::Color(color) | Self::Highlight(color) => {
                markdown::preceding_color(before, matches!(self, Self::Highlight(_)))
                    .map(|(tag, name)| (tag, color == Some(name)))
            }
            _ => before.ends_with(left).then_some((left, true)),
        };
        if let Some((prefix, same)) = existing
            && text[end..].starts_with(right)
        {
            cursor -= prefix.chars().count();
            let n = prefix.len();
            text.replace_range(end..end + right.len(), "");
            text.replace_range(start - n..start, "");
            start -= n;
            end -= n;
            if same {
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
