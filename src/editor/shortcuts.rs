//! Markdown input rules for a single directly typed character.
use eframe::egui::text::CCursor;

use crate::markdown::{Markdown, TOGGLE_MARKER, byte_at};

use super::pair_fence;

pub(super) fn is_trigger(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '*' | '_' | '~' | '`' | '$' | ']' | ')' | '>' | '-'
    )
}

pub(super) fn line_start(text: &str, end: usize) -> usize {
    text[..end].rfind('\n').map_or(0, |i| i + 1)
}

pub(super) fn can_indent_toggle(text: &str, caret: usize, doc: &Markdown) -> bool {
    let start = line_start(text, caret);
    let Some(before) = start.checked_sub(1) else {
        return false;
    };
    doc.toggles.iter().any(|toggle| {
        toggle.body.contains(&caret)
            || (text[start..caret].trim().is_empty()
                && (toggle.body.contains(&before)
                    || toggle.marker >= line_start(text, before) && toggle.marker < start))
    })
}

pub(super) fn apply(
    text: &mut String,
    cursor: CCursor,
    typed: char,
    dark: bool,
) -> Option<CCursor> {
    let end = byte_at(text, cursor.index.0);
    let start = line_start(text, end);
    let before = &text[start..end];
    let typed_prefix = before.strip_suffix(typed)?;
    let marker = typed_prefix.trim_start_matches(' ');
    let indent = typed_prefix.len() - marker.len();

    if typed == ' ' && indent <= 3 {
        if marker == ">" {
            text.replace_range(start + indent..end, TOGGLE_MARKER);
            return Some(CCursor::new(cursor.index.0 + TOGGLE_MARKER.len() - 2));
        }
        if matches!(
            marker,
            "#" | "##" | "###" | "-" | "*" | "+" | "•" | "[]" | "[ ]" | "[x]" | "\""
        ) || marker
            .strip_suffix('.')
            .is_some_and(|s| (1..=9).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))
        {
            return Some(cursor);
        }
    }
    let end_of_line = end == text.len() || text[end..].starts_with('\n');
    if typed == '-' && marker == "--" && indent <= 3 && end_of_line {
        let previous = text[..start]
            .strip_suffix('\n')
            .unwrap_or_default()
            .rsplit('\n')
            .next();
        if previous.is_some_and(|line| !line.trim().is_empty()) {
            text.insert(start, '\n');
            return Some(CCursor::new(cursor.index.0 + 1));
        }
        return Some(cursor);
    }
    if typed == '`' && marker == "``" && end_of_line {
        return pair_fence(text, cursor);
    }
    let candidate = match typed {
        '*' | '_' | '~' | '`' | '$' => typed_prefix.contains(typed),
        ']' => typed_prefix.contains("[["),
        ')' => typed_prefix.contains("]("),
        '>' => typed_prefix.contains('<'),
        ' ' => typed_prefix
            .split_whitespace()
            .next_back()
            .is_some_and(|word| word.contains('.')),
        _ => false,
    };
    if candidate {
        let end_of_line = end + text[end..].find('\n').unwrap_or(text.len() - end);
        let line = &text[start..end_of_line];
        let at = if typed == ' ' {
            typed_prefix.len()
        } else {
            before.len()
        };
        if Markdown::parse(line, None, dark).completes_inline(at, typed) {
            return Some(cursor);
        }
    }
    None
}
