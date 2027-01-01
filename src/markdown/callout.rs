//! Notion exports callout blocks as paired <aside> lines. These delimiters
//! would otherwise make CommonMark treat the first paragraph as raw HTML.
use std::{borrow::Cow, ops::Range};

use pulldown_cmark::{Event, Options, Parser, Tag};

use super::{Effect, Markdown};

pub(crate) fn prepare<'a>(source: &'a str, options: Options, doc: &mut Markdown) -> Cow<'a, str> {
    if !source.contains("<aside>") && !source.contains("<callout>") {
        return Cow::Borrowed(source);
    }
    let mut result = Cow::Borrowed(source);
    let mut open: Option<(&str, Range<usize>)> = None;
    let mut boundary = false;
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        let raw = &source[range.clone()];
        if let Event::Start(Tag::HtmlBlock) = event {
            boundary = matches!(
                raw.lines().next(),
                Some("<aside>" | "<callout>" | "</aside>" | "</callout>")
            );
        }
        if !boundary
            || !matches!(event, Event::Html(_))
            || (range.start != 0 && !source[..range.start].ends_with('\n'))
        {
            continue;
        }
        match raw.trim_end_matches(['\r', '\n']) {
            tag @ ("<aside>" | "<callout>") => {
                open = Some((
                    if tag == "<aside>" {
                        "</aside>"
                    } else {
                        "</callout>"
                    },
                    range,
                ));
            }
            close @ ("</aside>" | "</callout>") => {
                let Some((expected, start)) = open.take() else {
                    continue;
                };
                let body = start.end..range.start;
                if close != expected || source[body.clone()].trim().is_empty() {
                    continue;
                }
                for delimiter in [start, range] {
                    // The tags are ASCII. Keep the byte offsets, scalar counts
                    // and newlines unchanged for the real Markdown pass.
                    let n = source[delimiter.clone()].trim_end().len();
                    result
                        .to_mut()
                        .replace_range(delimiter.start..delimiter.start + n, &" ".repeat(n));
                    doc.mark(delimiter, Effect::CalloutBoundary);
                }
                doc.callouts.push(body);
            }
            _ => {}
        }
    }
    result
}
