//! Keep local image destinations valid when a draft moves to another folder.
use std::{borrow::Cow, collections::BTreeMap, fs::File, io, ops::Range, path::Path};

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

use crate::{markdown, vault::Vault, workspace::Tab};

// Quote characters that can terminate or change a Markdown destination.
const ESCAPE: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'#')
    .add(b'%')
    .add(b'(')
    .add(b')')
    .add(b'<')
    .add(b'>')
    .add(b'&')
    .add(b'?')
    .add(b'\\');

fn relative_path(folder: &Path, image: &Path, wiki: bool) -> io::Result<String> {
    let mut base = folder;
    let mut result = String::new();
    while !image.starts_with(base) {
        base = base
            .parent()
            .ok_or_else(|| io::Error::other("Image outside vault."))?;
        result.push_str("../");
    }
    for (i, part) in image.strip_prefix(base).unwrap().iter().enumerate() {
        if i > 0 {
            result.push('/');
        }
        let part = part
            .to_str()
            .ok_or_else(|| io::Error::other("Invalid image path."))?;
        if wiki {
            result.push_str(part);
        } else {
            result.extend(utf8_percent_encode(part, ESCAPE));
        }
    }
    Ok(result)
}

// Locate just the URL. Preserve alt text, angle brackets, titles, aliases,
// and shared reference definitions. The parser has validated the markup.
fn destination(text: &str, range: Range<usize>, kind: LinkType) -> Option<Range<usize>> {
    let raw = &text[range.clone()];
    if matches!(kind, LinkType::WikiLink { .. }) {
        let target = raw
            .strip_prefix("![[")?
            .strip_suffix("]]")?
            .split('|')
            .next()?;
        return Some(range.start + 3..range.start + 3 + target.len());
    }
    let separator = if kind == LinkType::Inline { "](" } else { "]:" };
    let tail = raw.split_once(separator)?.1.trim_start();
    let start = range.end - tail.len();
    if let Some(inner) = tail.strip_prefix('<') {
        return Some(start + 1..start + 1 + inner.find('>')?);
    }
    let mut depth = 0;
    let mut escaped = false;
    for (i, ch) in tail.char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '(' {
            depth += 1;
        } else if ch == ')' && depth > 0 {
            depth -= 1;
        } else if ch == ')' || ch.is_whitespace() {
            return Some(start..start + i);
        }
    }
    Some(start..range.end)
}

pub fn recovered_text<'a>(tab: &'a Tab, vault: &Vault, path: &Path) -> io::Result<Cow<'a, str>> {
    let note = &tab.note;
    let text = note.text.as_str();
    if !text.contains("![") || (tab.external.is_none() && note.path.parent() == path.parent()) {
        return Ok(Cow::Borrowed(text));
    }
    let folder = vault.root.join(path.parent().unwrap_or(Path::new("")));
    let options = Options::ENABLE_WIKILINKS | Options::ENABLE_TABLES | Options::ENABLE_MATH;
    let prepared = markdown::callout::prepare(text, options, &mut markdown::Markdown::default());
    let mut events = Parser::new_ext(&prepared, options).into_offset_iter();
    let mut edits = BTreeMap::new();
    let mut imports = BTreeMap::new();
    let mut images = Vec::new();
    let mut label_end = 0;
    while let Some((event, range)) = events.next() {
        // Alt text may itself contain links or other images. Wait for its
        // final parser event before looking for the destination separator.
        let (link_type, dest_url, id) = match event {
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                id,
                ..
            }) => {
                images.push((link_type, dest_url, id));
                label_end = range.start;
                continue;
            }
            Event::End(TagEnd::Image) => images.pop().expect("balanced image events"),
            _ => {
                label_end = range.end;
                continue;
            }
        };
        let after_label = label_end;
        label_end = range.end;
        let wiki = matches!(link_type, LinkType::WikiLink { .. });
        let Ok(image) = tab.folder(vault).image_path(&note.path, &dest_url, wiki) else {
            // Keep missing, unsupported and remote references as written.
            continue;
        };
        let range = if link_type == LinkType::Inline {
            after_label..range.end
        } else if wiki {
            range
        } else if let Some(definition) = events.reference_definitions().get(&id) {
            definition.span.clone()
        } else {
            continue;
        };
        let Some(dest) = destination(text, range, link_type) else {
            continue;
        };
        let mut link = if image.starts_with(&vault.root) {
            relative_path(&folder, &image, wiki)?
        } else {
            if !imports.contains_key(&image) {
                let file = File::open(&image)?;
                if file.metadata()?.len() > super::MAX_BYTES {
                    continue;
                }
                let bytes = super::read(file)?;
                let Ok((_, ext)) = super::decode(&bytes) else {
                    continue;
                };
                let link = vault.store_attachment(path, &bytes, ext)?;
                imports.insert(image.clone(), link);
            }
            imports[&image].clone()
        };
        if let Some((_, fragment)) = dest_url.split_once('#') {
            link.push('#');
            link.push_str(fragment);
        }
        edits.insert(dest.start, (dest.end, link));
    }
    let mut result = String::new();
    let mut pos = 0;
    for (start, (end, link)) in edits {
        result.push_str(&text[pos..start]);
        result.push_str(&link);
        pos = end;
    }
    result.push_str(&text[pos..]);
    Ok(Cow::Owned(result))
}
