//! Only recognize balanced, allowlisted rich-text tags inside one Markdown block.
//! No general HTML attributes, CSS parser or HTML rendering are involved.
use std::ops::Range;

use super::{Effect, Markdown};
use crate::theme::COLOR_NAMES;

pub fn color_span(name: &str, highlight: bool) -> String {
    if highlight {
        format!(r#"<span color="{name}_bg">"#)
    } else {
        format!(r#"<span style="color: {name}">"#)
    }
}

/// Formatting commands share the renderer's allowlist, including imported spans.
pub fn preceding_color(before: &str, highlight: bool) -> Option<(&str, &'static str)> {
    if !before.ends_with("\">") {
        return None;
    }
    let tag = &before[before.rfind('<')?..];
    let index = match color_effect(tag)? {
        Effect::Background(i) if highlight => i,
        Effect::Color(i) if !highlight => i,
        _ => return None,
    };
    Some((tag, COLOR_NAMES[index]))
}

fn color_effect(tag: &str) -> Option<Effect> {
    let (name, background) = if let Some(value) = tag.strip_prefix("<span style=\"color:") {
        let value = value.strip_suffix("\">")?.trim();
        (value.strip_suffix(';').unwrap_or(value).trim(), false)
    } else {
        let value = tag.strip_prefix("<span color=\"")?.strip_suffix("\">")?;
        match value.strip_suffix("_bg") {
            Some(name) => (name, true),
            None => (value, false),
        }
    };
    let index = COLOR_NAMES.iter().position(|&n| n == name)?;
    Some(if background {
        Effect::Background(index)
    } else {
        Effect::Color(index)
    })
}

#[derive(Default)]
pub(super) struct InlineTags<'a> {
    stack: Vec<(&'a str, Range<usize>, Option<Effect>)>,
}

impl<'a> InlineTags<'a> {
    pub fn clear(&mut self) {
        self.stack.clear();
    }

    pub fn visit(&mut self, doc: &mut Markdown, raw: &'a str, range: Range<usize>) {
        if let Some(end) = raw.strip_prefix("</").and_then(|s| s.strip_suffix('>')) {
            if let Some((name, open, effect)) = self.stack.pop() {
                if name != end {
                    self.clear();
                } else if let Some(effect) = effect {
                    doc.delimited(open.start..range.end, open.len(), range.len(), effect);
                }
            }
            return;
        }
        let Some(tag) = raw.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
            return;
        };
        if tag.ends_with('/') {
            return;
        }
        let name = tag.split_ascii_whitespace().next().unwrap_or_default();
        let effect = match tag {
            "u" => Some(Effect::Underline),
            "b" | "strong" => Some(Effect::Bold),
            "i" | "em" => Some(Effect::Italic),
            "s" => Some(Effect::Strike),
            _ if name == "span" => color_effect(raw),
            _ => None,
        };
        self.stack.push((name, range, effect));
    }
}
