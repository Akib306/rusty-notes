use super::{Effect, HIDDEN, Markdown, TOGGLE_MARKER};
use crate::code::Block;
use std::ops::Range;
impl Markdown {
    pub(super) fn heading(&mut self, raw: &str, start: usize, level: u8) {
        let content = raw.trim_end_matches(['\r', '\n']);
        let heading = if let Some((heading, underline)) = content.rsplit_once('\n')
            && underline.trim().starts_with(['=', '-'])
        {
            self.mark(
                start + heading.len() + 1..start + content.len(),
                Effect::Symbol(HIDDEN),
            );
            heading
        } else {
            content
        };
        self.mark(start..start + heading.len(), Effect::Heading(level));
        if content.starts_with('#') {
            let prefix = content.len()
                - content
                    .trim_start_matches('#')
                    .trim_start_matches([' ', '\t'])
                    .len();
            let marker = start..start + prefix;
            self.mark(marker.clone(), Effect::Syntax(marker));
            let suffix = content.trim_end().trim_end_matches('#');
            if suffix.ends_with([' ', '\t']) && suffix.len() < content.trim_end().len() {
                let mark = start + suffix.len()..start + content.len();
                self.mark(mark.clone(), Effect::Syntax(mark));
            }
        }
    }

    pub(super) fn code_block(
        &mut self,
        source: &str,
        range: Range<usize>,
        block: Option<Block>,
        dark: bool,
    ) {
        let start = range.start;

        self.mark(range.clone(), Effect::Block);
        if let Some(block) = block {
            self.mark(start..block.body.start, Effect::Fence(true));
            self.mark(block.body.end..range.end, Effect::Fence(false));
            block.highlight(source, dark, |span, color| {
                self.mark(span, Effect::Token(color))
            });
            self.blocks.push(block);
        }
    }
}

fn task_marker(text: &str) -> Option<&str> {
    ["[]", "[ ]", "[x]", "[X]"].into_iter().find(|marker| {
        text.strip_prefix(marker)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with([' ', '\t', '\r', '\n']))
    })
}

impl Markdown {
    pub(super) fn task(&mut self, text: &str, range: Range<usize>, done: bool) {
        let end = range.end;
        self.tasks.push(range.clone());
        self.mark(range, Effect::Symbol(if done { '☑' } else { '☐' }));
        if done {
            let label = text[end..].split('\n').next().unwrap_or_default();
            self.mark(end..end + label.len(), Effect::Completed);
        }
    }

    pub(super) fn item(&mut self, text: &str, range: Range<usize>) {
        let raw = text[range.clone()].trim_start_matches([' ', '\t']);
        let start = range.end - raw.len();
        if !raw.starts_with(['-', '+', '*']) {
            let n = raw.bytes().take_while(|b| b.is_ascii_digit()).count();
            if n > 0 && raw[n..].starts_with(['.', ')']) {
                self.mark(start..start + n + 1, Effect::ListNumber);
            }
            return;
        }
        let label = raw[1..].trim_start_matches([' ', '\t']);
        if let Some(marker) = task_marker(label) {
            let pos = range.end - label.len();
            self.mark(start..pos, Effect::Syntax(start..pos));
            // Other forms have a TaskListMarker event.
            if marker == "[]" {
                self.task(text, pos..pos + marker.len(), false);
            }
        } else {
            self.mark(start..start + 1, Effect::Symbol('•'));
        }
    }

    /// Only inspect the first literal text on a line. Delimiters in escapes,
    /// links, images, code and unfinished drafts never enter this path.
    pub(super) fn line_prefix(&mut self, text: &str, raw: &str, start: usize) {
        if !raw.starts_with(['[', '"', '•', '-', '*', '+'])
            && !raw.as_bytes().first().is_some_and(u8::is_ascii_digit)
        {
            return;
        }
        // Check at most three spaces and the preceding newline, even
        // for a long paragraph with many inline spans.
        let prefix = &text.as_bytes()[start.saturating_sub(4)..start];
        let indent = prefix.rsplit(|&b| b == b'\n').next().unwrap_or_default();
        if indent.len() > 3 || !indent.iter().all(|&b| b == b' ') {
            return;
        }
        let tail = &text[start..];
        if let Some(marker) = task_marker(tail) {
            self.task(
                text,
                start..start + marker.len(),
                matches!(marker, "[x]" | "[X]"),
            );
        } else if tail.starts_with("\" ") {
            let len = tail.split('\n').next().unwrap().len();
            self.mark(start..start + len, Effect::Quote);
            self.mark(start..start + 1, Effect::Symbol('┃'));
        } else if tail.starts_with("• ") {
            self.mark(start..start + '•'.len_utf8(), Effect::Symbol('•'));
        } else {
            let line = tail
                .split('\n')
                .next()
                .unwrap_or_default()
                .trim_end_matches('\r');
            // An empty item doesn't interrupt a preceding CommonMark paragraph.
            if matches!(line, "- " | "+ " | "* ") {
                self.mark(start..start + 1, Effect::Symbol('•'));
            } else if let Some(number) = line.strip_suffix(". ")
                && !number.is_empty()
                && number.bytes().all(|b| b.is_ascii_digit())
            {
                self.mark(start..start + number.len() + 1, Effect::ListNumber);
            }
        }
    }
}

pub struct Toggle {
    pub marker: usize,
    pub body: Range<usize>,
    pub collapsed: bool,
    pub key: super::ToggleKey,
}

impl Markdown {
    /// Keep ordinary Markdown quotes, including consecutive '>' lines. A
    /// top-level title with indented children has Notion's disclosure behavior.
    pub(super) fn quote(&mut self, text: &str, range: Range<usize>) {
        let mut pos = range.start;
        let mut children_end = pos;
        for line in text[range].split_inclusive('\n') {
            let start = pos;
            pos += line.len();
            if start < children_end {
                continue;
            }
            let content = line.trim_start_matches(' ');
            let explicit = content.starts_with(TOGGLE_MARKER);
            if explicit
                || (line.starts_with("> ")
                    && (start == 0 || text[..start].ends_with('\n'))
                    && !line[2..].trim().is_empty())
            {
                // Look past the quote range for the existing indented child syntax.
                let len: usize = text[pos..]
                    .split_inclusive('\n')
                    .take_while(|next| {
                        (next.starts_with("  ") || next.starts_with('\t'))
                            && !next.trim().is_empty()
                    })
                    .map(str::len)
                    .sum();
                if explicit || len > 0 {
                    children_end = pos + len;
                    let width = if explicit {
                        TOGGLE_MARKER.trim_end().len()
                    } else {
                        1
                    };
                    let marker = start + line.len() - content.len();
                    self.toggle(text, marker..marker + width, pos..children_end);
                    continue;
                }
            }
            let marker = start + line.len() - line.trim_start_matches([' ', '\t']).len();
            self.mark(start..pos, Effect::Quote);
            if text[marker..pos].starts_with('>') {
                self.mark(marker..marker + 1, Effect::Symbol('┃'));
            }
        }
    }

    fn toggle(&mut self, text: &str, marker: Range<usize>, body: Range<usize>) {
        let i = self.toggles.len();
        self.toggles.push(Toggle {
            marker: marker.start,
            body: body.clone(),
            collapsed: false,
            key: (
                blake3::hash(text[marker.start..body.end].trim_end().as_bytes()),
                0,
            ),
        });
        self.mark(marker, Effect::Disclosure(i));
        self.mark(body, Effect::Children(i));
    }

    pub fn expand_at(
        &mut self,
        byte: usize,
        folded: &mut std::collections::HashSet<super::ToggleKey>,
    ) {
        for toggle in &mut self.toggles {
            if toggle.collapsed && toggle.body.contains(&byte) {
                toggle.collapsed = false;
                folded.remove(&toggle.key);
            }
        }
    }
}
