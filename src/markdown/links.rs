//! Classify web and vault destinations once for both markup and bare URLs.
use super::{Effect, Markdown};
use linkify::{LinkFinder, LinkKind};
use pulldown_cmark::{CowStr, LinkType};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destination {
    Note,
    Wiki,
    Web,
}

#[derive(Clone)]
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

fn fuzzy_domain(raw: &str) -> bool {
    let domain = raw.split(['/', '?', '#']).next().unwrap_or_default();
    let domain = domain.split(':').next().unwrap_or_default();
    let Some((_, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    let tld = tld.to_ascii_lowercase();
    tld.len() == 2
        || tld.starts_with("xn--")
        || matches!(
            tld.as_str(),
            "aero"
                | "asia"
                | "biz"
                | "com"
                | "coop"
                | "edu"
                | "gov"
                | "info"
                | "museum"
                | "name"
                | "net"
                | "org"
                | "pro"
                | "shop"
                | "web"
                | "xxx"
                | "рф"
        )
}

impl Markdown {
    pub(super) fn link(
        &mut self,
        raw: &str,
        range: Range<usize>,
        link_type: LinkType,
        dest_url: CowStr<'_>,
        finder: &LinkFinder,
    ) {
        let start = range.start;
        let wiki = matches!(link_type, LinkType::WikiLink { .. });
        let Some((left, right)) = label_edges(raw, link_type) else {
            return;
        };
        if left + right > raw.len() {
            return;
        }
        if dest_url.is_empty() || raw[left..raw.len() - right].trim().is_empty() {
            self.mark(start..start + left, Effect::Syntax(range.clone()));
            self.mark(range.end - right..range.end, Effect::Syntax(range));
            return;
        }
        // Dots are ordinary filename characters inside [[wiki links]].
        // Only an explicit HTTP(S) scheme should send one to a browser.
        let target = if (!wiki || is_web_url(&dest_url))
            && let Some(url) = web_address(&dest_url, finder)
        {
            Some((Destination::Web, url))
        } else if link_type == LinkType::Email
            || dest_url.starts_with(['/', '#'])
            || dest_url
                .split_once(':')
                .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("mailto"))
        {
            None
        } else if dest_url.contains([':', '\\']) {
            return;
        } else {
            Some((
                if wiki {
                    Destination::Wiki
                } else {
                    Destination::Note
                },
                dest_url.into_string(),
            ))
        };
        if let Some((destination, target)) = target {
            self.links.push(Link {
                target,
                destination,
                label: start + left..range.end - right,
            });
        }
        self.delimited(range, left, right, Effect::Link);
    }
    pub(super) fn bare_urls(
        &mut self,
        source: &str,
        prepared: &str,
        range: Range<usize>,
        finder: &LinkFinder,
    ) {
        for found in finder.links(&prepared[range.clone()]) {
            let label = range.start + found.start()..range.start + found.end();
            let raw = &source[label.clone()];
            match *found.kind() {
                LinkKind::Url => {
                    if let Some(target) = web_address(raw, finder) {
                        self.mark(label.clone(), Effect::Link);
                        self.links.push(Link {
                            target,
                            destination: Destination::Web,
                            label,
                        });
                    }
                }
                LinkKind::Email if fuzzy_domain(raw) => self.mark(label, Effect::Link),
                _ => {}
            }
        }
    }
}

pub(super) fn label_edges(raw: &str, link_type: LinkType) -> Option<(usize, usize)> {
    Some(match link_type {
        LinkType::WikiLink { has_pothole: true } => (raw.find('|').unwrap_or(1) + 1, 2),
        LinkType::WikiLink { has_pothole: false } => (2, 2),
        LinkType::Inline => (1, raw.rfind("](").map_or(1, |i| raw.len() - i)),
        LinkType::Autolink | LinkType::Email => (1, 1),
        LinkType::Reference | LinkType::Collapsed => {
            (1, raw.rfind("][").map_or(1, |i| raw.len() - i))
        }
        LinkType::Shortcut => (1, 1),
        _ => return None,
    })
}
