//! Adapt Notion's Markdown file-preview syntax to source-aligned Markdown events.
use std::{borrow::Cow, ops::Range};

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

use super::{Effect, Markdown, links};

pub(super) fn on_own_line(text: &str, range: &Range<usize>) -> bool {
    text[..range.start]
        .rsplit('\n')
        .next()
        .unwrap()
        .trim()
        .is_empty()
        && text[range.end..]
            .split('\n')
            .next()
            .unwrap()
            .trim()
            .is_empty()
}

/// Common balanced, single-line equations can use the native parser's offsets.
pub(super) fn needs_math_normalization(text: &str) -> bool {
    if !text.contains('$') {
        return false;
    }
    for line in text.lines().filter(|line| line.contains('$')) {
        let bytes = line.as_bytes();
        let mut runs = dollars(bytes, 0..line.len());
        while let Some(open) = runs.next() {
            let Some(close) = runs.next() else {
                return true;
            };
            let body = &line[open.end..close.start];
            if open.len() != close.len()
                || open.len() > 2
                || body.trim() != body
                || body.contains("\\|")
                || word_before(bytes, open.start, open.len())
                || (close.len() == 1 && bytes.get(close.end).is_some_and(is_word_byte))
            {
                return true;
            }
            let mut depth = 0_i32;
            for byte in body.bytes() {
                match byte {
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    _ => {}
                }
                if depth < 0 {
                    return true;
                }
            }
            if depth != 0 {
                return true;
            }
        }
    }
    false
}

pub(super) fn prepare<'a>(
    source: &'a str,
    options: Options,
    doc: &mut Markdown,
    dark: bool,
    draft: Option<usize>,
    normalize_math: bool,
) -> Cow<'a, str> {
    let triple_tilde = source.contains("~~~");
    let mut input = prepare_tables(source, options);
    if !triple_tilde && !normalize_math {
        return input;
    }
    let InlineRuns {
        runs,
        protected,
        blocks,
        tables,
    } = inline_runs(&input, options);
    if triple_tilde {
        for offset in triple_strike_markers(&input, &runs, &protected) {
            input.to_mut().replace_range(offset..offset + 1, "^");
        }
    }
    if !normalize_math {
        return input;
    }
    let mut math = display_math(source, &blocks);
    let mut display = 0;
    let mut shield = 0;
    let mut inline = Vec::new();
    let bytes = source.as_bytes();
    for run in runs {
        let mut delimiters = dollars(bytes, run);
        while let Some(open) = delimiters.next() {
            display += math[display..].partition_point(|m| m.range.end <= open.start);
            if let Some(span) = math.get(display)
                && span.range.contains(&open.start)
            {
                continue;
            }
            shield += protected[shield..].partition_point(|p| p.end <= open.start);
            if protected
                .get(shield)
                .is_some_and(|p| p.contains(&open.start))
            {
                continue;
            }
            let count = open.len();
            if count > 2 || word_before(bytes, open.start, count) {
                continue;
            }
            let mut candidates = delimiters.clone();
            let close = if count == 1 {
                candidates.next().filter(|close| close.len() == 1)
            } else {
                candidates
                    .find(|close| close.len() >= 2)
                    .filter(|close| close.len() == 2)
            };
            let Some(close) = close else { continue };
            if count == 1 && bytes.get(close.end).is_some_and(is_word_byte) {
                continue;
            }
            if math.get(display).is_some_and(|m| m.range.start < close.end) {
                continue;
            }
            delimiters = candidates;
            inline.push(Math {
                range: open.start..close.end,
                body: open.end..close.start,
                display: false,
            });
        }
    }
    math.extend(inline);
    math.sort_unstable_by_key(|m| m.range.start);
    let mut table = 0;
    for Math {
        range,
        body,
        display,
    } in math
    {
        let mut formula = Cow::Borrowed(&source[body.clone()]);
        table += tables[table..].partition_point(|r| r.end <= range.start);
        if tables.get(table).is_some_and(|r| r.contains(&range.start)) && formula.contains("\\|") {
            formula = Cow::Owned(formula.replace("\\|", "|"));
        }
        if !display && formula.contains('\n') {
            let prefix = source[..range.start]
                .rsplit('\n')
                .next()
                .unwrap_or_default();
            if prefix.trim_start().starts_with('>') {
                formula = Cow::Owned(unquote_formula(&formula));
            }
        }
        if formula.trim().len() > 4096 || draft.is_some_and(|i| range.contains(&i)) {
            continue;
        }
        doc.mark(range.start..body.start, Effect::Syntax(range.clone()));
        doc.mark(body.end..range.end, Effect::Syntax(range.clone()));
        doc.equation(range.clone(), &formula, display, dark);
        // Keep UTF-8 boundaries, line breaks, and all source cursor positions.
        // Neutral bytes prevent Markdown inside an equation from becoming markup.
        let placeholder: String = input[range.clone()]
            .chars()
            .map(|c| {
                if c.is_ascii() && !c.is_whitespace() {
                    'x'
                } else {
                    c
                }
            })
            .collect();
        input.to_mut().replace_range(range, &placeholder);
    }
    input
}

fn unquote_formula(formula: &str) -> String {
    let mut lines = formula.split_inclusive('\n');
    let mut content = lines.next().unwrap_or_default().to_owned();
    for line in lines {
        let unquoted = line.trim_start_matches([' ', '\t']);
        if let Some(tail) = unquoted.strip_prefix('>') {
            content.push_str(tail.strip_prefix(' ').unwrap_or(tail));
        } else {
            content.push_str(line);
        }
    }
    content
}

fn triple_strike_markers(
    text: &str,
    runs: &[Range<usize>],
    protected: &[Range<usize>],
) -> Vec<usize> {
    let mut result = Vec::new();
    let mut shield = 0;
    for run in runs {
        let mut open = None;
        for (offset, _) in text[run.clone()].match_indices("~~~") {
            let start = run.start + offset;
            let end = start + 3;
            shield += protected[shield..].partition_point(|r| r.end <= start);
            if protected.get(shield).is_some_and(|r| r.contains(&start))
                || text[..start].ends_with(['~', '\\'])
                || text[end..].starts_with('~')
            {
                continue;
            }
            let left = text[..start].chars().next_back();
            let right = text[end..].chars().next();
            let can_close = left.is_some_and(|ch| !ch.is_whitespace());
            let can_open = right.is_some_and(|ch| !ch.is_whitespace());
            if can_close && let Some(begin) = open.take() {
                result.push(begin);
                result.push(end - 1);
            } else if can_open {
                open = Some(start);
            }
        }
    }
    result
}

fn prepare_tables(source: &str, options: Options) -> Cow<'_, str> {
    if !source.contains('|')
        || !source
            .lines()
            .any(|line| line.trim() == "|" || line.trim_start().starts_with("- |"))
    {
        return Cow::Borrowed(source);
    }
    let mut changes = Vec::new();
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        if let Event::Start(Tag::Table(_)) = event {
            table_placeholders(source, range, &mut changes);
        }
    }
    if changes.is_empty() {
        return Cow::Borrowed(source);
    }
    let mut input = source.as_bytes().to_vec();
    for i in changes {
        input[i] = b'^';
    }
    Cow::Owned(String::from_utf8(input).expect("only ASCII bytes are replaced"))
}

fn table_placeholders(source: &str, range: Range<usize>, changes: &mut Vec<usize>) {
    let table = &source[range.clone()];
    if let Some((header, rest)) = table.split_once('\n') {
        let separator = rest.split('\n').next().unwrap_or_default();
        if separator.trim_start().starts_with("- ") {
            changes.extend(
                separator
                    .match_indices('|')
                    .map(|(i, _)| range.start + header.len() + 1 + i),
            );
            return;
        }
    }
    // The parser stops at a line containing only a pipe. Notion treats
    // it as an empty row, so give the parser a cell at that position.
    let mut offset = range.end;
    for line in source[range.end..].split_inclusive('\n') {
        if !line.trim_start().starts_with('|') {
            break;
        }
        if line.trim() == "|" {
            changes.push(offset + line.find('|').unwrap());
        }
        offset += line.len();
    }
}

fn merge_ranges(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_unstable_by_key(|r| r.start);
    let mut merged = Vec::with_capacity(ranges.len());
    for range in ranges {
        push_cover(&mut merged, range);
    }
    merged
}

fn push_cover(ranges: &mut Vec<Range<usize>>, range: Range<usize>) {
    if let Some(last) = ranges.last_mut()
        && last.start <= range.start
        && range.start < last.end
    {
        last.end = last.end.max(range.end);
    } else {
        ranges.push(range);
    }
}

struct InlineRuns {
    runs: Vec<Range<usize>>,
    protected: Vec<Range<usize>>,
    blocks: Vec<Range<usize>>,
    tables: Vec<Range<usize>>,
}

fn inline_runs(text: &str, options: Options) -> InlineRuns {
    let mut result = InlineRuns {
        runs: Vec::new(),
        protected: Vec::new(),
        blocks: Vec::new(),
        tables: Vec::new(),
    };
    let mut run: Option<Range<usize>> = None;
    let mut code = false;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_)) => {
                code = true;
                push_cover(&mut result.blocks, range);
            }
            Event::End(TagEnd::CodeBlock) => code = false,
            _ if code => {}
            Event::Start(Tag::Table(_)) => {
                push_cover(&mut result.blocks, range.clone());
                push_cover(&mut result.tables, range);
            }
            Event::Start(Tag::Link { link_type, .. }) => {
                let raw = &text[range.clone()];
                if matches!(link_type, LinkType::Autolink | LinkType::Email) {
                    result.protected.push(range.clone());
                } else if let Some((_, right)) = links::label_edges(raw, link_type) {
                    result.protected.push(range.end - right..range.end);
                }
                include(&mut run, range);
            }
            Event::Start(Tag::Image { .. }) | Event::Code(_) | Event::InlineHtml(_) => {
                result.protected.push(range.clone());
                include(&mut run, range);
            }
            Event::Text(_) | Event::SoftBreak | Event::HardBreak => include(&mut run, range),
            Event::Start(Tag::Paragraph | Tag::Heading { .. } | Tag::TableCell | Tag::Item)
            | Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::TableCell | TagEnd::Item,
            )
            | Event::TaskListMarker(_)
            | Event::Rule => {
                result.runs.extend(run.take());
            }
            _ => {}
        }
    }
    result.runs.extend(run);
    result.protected = merge_ranges(result.protected);
    result
}

fn include(run: &mut Option<Range<usize>>, range: Range<usize>) {
    let current = run.get_or_insert_with(|| range.clone());
    current.end = current.end.max(range.end);
}

struct Math {
    range: Range<usize>,
    body: Range<usize>,
    display: bool,
}

fn display_math(text: &str, protected: &[Range<usize>]) -> Vec<Math> {
    let mut math = Vec::new();
    let mut offset = 0;
    let mut shield = 0;
    let mut lines = text.split_inclusive('\n');
    while let Some(line) = lines.next() {
        let line_start = offset;
        offset += line.len();
        let trimmed = line.trim_start_matches(' ');
        let start = line_start + line.len() - trimmed.len();
        shield += protected[shield..].partition_point(|r| r.end <= start);
        if start - line_start > 3 || protected.get(shield).is_some_and(|r| r.contains(&start)) {
            continue;
        }
        let Some(first) = trimmed.strip_prefix("$$") else {
            continue;
        };
        let first = first.trim_end();
        let body_start = start + 2;
        let (body_end, end) = if let Some(inner) = first.strip_suffix("$$")
            && !inner.contains("$$")
        {
            (body_start + inner.len(), body_start + first.len())
        } else if first.contains("$$") {
            continue;
        } else {
            let mut closing = None;
            for next in lines.by_ref() {
                let next_start = offset;
                offset += next.len();
                if let Some(close) =
                    dollars(text.as_bytes(), next_start..offset).find(|run| run.len() == 2)
                {
                    closing = Some((close.start, close.end));
                    break;
                }
            }
            let Some(closing) = closing else { break };
            closing
        };
        math.push(Math {
            range: start..end,
            body: body_start..body_end,
            display: true,
        });
    }
    math
}

fn dollars(bytes: &[u8], range: Range<usize>) -> impl Iterator<Item = Range<usize>> + Clone {
    let mut pos = range.start;
    std::iter::from_fn(move || {
        while pos < range.end {
            let start = pos;
            pos += 1;
            if bytes[start] != b'$' {
                continue;
            }
            let slashes = bytes[..start]
                .iter()
                .rev()
                .take_while(|&&b| b == b'\\')
                .count();
            if slashes % 2 == 0 {
                while pos < range.end && bytes[pos] == b'$' {
                    pos += 1;
                }
                return Some(start..pos);
            }
        }
        None
    })
}

fn word_before(bytes: &[u8], start: usize, count: usize) -> bool {
    start.checked_sub(1).is_some_and(|i| {
        matches!(bytes[i], b'\\' | b'$') || (count == 1 && is_word_byte(&bytes[i]))
    })
}

fn is_word_byte(byte: &u8) -> bool {
    byte.is_ascii_alphanumeric() || *byte == b'_'
}
