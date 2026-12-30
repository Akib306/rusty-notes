//! Fences stay in the note. Only the code body is highlighted and copied.
use std::{ops::Range, sync::LazyLock};

use eframe::egui::Color32;
use syntect::{
    easy::HighlightLines, highlighting::ThemeSet, parsing::SyntaxSet, util::LinesWithEndings,
};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

pub struct Block {
    pub range: Range<usize>,
    pub body: Range<usize>,
    pub language: Range<usize>,
}

impl Block {
    pub fn fenced(text: &str, range: Range<usize>) -> Self {
        let raw = &text[range.clone()];
        let first = raw.as_bytes()[0] as char;
        let fence = raw.len() - raw.trim_start_matches(first).len();
        let body_start = range.start + raw.find('\n').map_or(raw.len(), |i| i + 1);
        let header = text[range.start + fence..body_start].trim_end();
        let info = header.trim_start();
        let lang_start = range.start + fence + header.len() - info.len();
        let language =
            lang_start..lang_start + info.split_whitespace().next().unwrap_or_default().len();
        let body = &text[body_start..range.end];
        let tail = body.strip_suffix('\n').unwrap_or(body);
        let last = tail.rsplit('\n').next().unwrap_or_default();
        let marker = last.trim();
        let closed = marker.len() >= fence
            && marker.chars().all(|c| c == first)
            && last.len() - last.trim_start().len() <= 3;
        let body_end = if closed {
            body_start + tail.len() - last.len()
        } else {
            range.end
        };
        Self {
            body: body_start..body_end,
            range,
            language,
        }
    }

    pub fn highlight(&self, text: &str, dark: bool, mut add: impl FnMut(Range<usize>, Color32)) {
        if self.language.is_empty() || self.body.len() > 128 * 1024 {
            return;
        }
        let Some(syntax) = SYNTAXES.find_syntax_by_token(&text[self.language.clone()]) else {
            return;
        };
        let name = if dark {
            "base16-ocean.dark"
        } else {
            "InspiredGitHub"
        };
        let theme = &THEMES.themes[name];
        let mut highlighter = HighlightLines::new(syntax, theme);
        let mut start = self.body.start;
        for line in LinesWithEndings::from(&text[self.body.clone()]) {
            if line.len() > 4096 {
                break;
            }
            let Ok(tokens) = highlighter.highlight_line(line, &SYNTAXES) else {
                break;
            };
            for (style, token) in tokens {
                let end = start + token.len();
                let c = style.foreground;
                if Some(c) != theme.settings.foreground {
                    let color = Color32::from_rgb(c.r, c.g, c.b);
                    add(start..end, crate::theme::palette(dark).token_color(color));
                }
                start = end;
            }
        }
    }
}

const LANGUAGES: &[(&str, &str)] = &[
    ("Plain text", ""),
    ("Bash", "sh"),
    ("C", "c"),
    ("C++", "cpp"),
    ("C#", "cs"),
    ("CSS", "css"),
    ("Go", "go"),
    ("HTML", "html"),
    ("Java", "java"),
    ("JavaScript", "js"),
    ("JSON", "json"),
    ("Markdown", "md"),
    ("Python", "python"),
    ("Ruby", "rb"),
    ("Rust", "rust"),
    ("SQL", "sql"),
    ("XML", "xml"),
    ("YAML", "yaml"),
];

pub fn language_picker(
    ui: &mut eframe::egui::Ui,
    pos: eframe::egui::Pos2,
    language: &str,
) -> Option<&'static str> {
    use eframe::egui::{Button, Popup, Rect, RichText, ScrollArea, vec2};
    let p = crate::theme::colors(ui);
    let name = LANGUAGES
        .iter()
        .find(|(_, tag)| tag.eq_ignore_ascii_case(language))
        .map_or(language, |(name, _)| name);
    let width = (name.chars().count() as f32 * 7.5 + 38.0).min(160.0);
    let button = ui
        .place(
            Rect::from_min_size(pos, vec2(width, 28.0)),
            Button::new((
                RichText::new(name).size(13.0).color(p.secondary),
                crate::ui::symbol(egui_phosphor::regular::CARET_DOWN, 12.0, p.muted),
            ))
            .truncate()
            .frame_when_inactive(false),
        )
        .on_hover_text("Code language");
    let mut choice = None;
    Popup::menu(&button).show(|ui| {
        ui.set_min_width(144.0);
        ScrollArea::vertical().max_height(234.0).show(ui, |ui| {
            for &(label, value) in LANGUAGES {
                if ui.selectable_label(name == label, label).clicked() {
                    if name != label {
                        choice = Some(value);
                    }
                    ui.close();
                }
            }
        });
    });
    choice
}

#[cfg(test)]
mod tests {
    use crate::markdown::Markdown;

    #[test]
    fn fences_are_separate_from_highlighted_code_and_preserve_unicode() {
        let source = "Before 🌲\n\n````rust\nlet café = \"**hello** [[Note]]```\";\n````\n\n~~~ sh\necho yes\n~~~";
        for dark in [false, true] {
            let document = Markdown::parse(source, None, dark);
            assert_eq!(document.blocks.len(), 2);
            assert!(document.links.is_empty());
            let first = &document.blocks[0];
            assert_eq!(&source[first.language.clone()], "rust");
            assert_eq!(
                &source[first.body.clone()],
                "let café = \"**hello** [[Note]]```\";\n"
            );
            let second = &document.blocks[1];
            assert_eq!(&source[second.language.clone()], "sh");
            assert_eq!(&source[second.body.clone()], "echo yes\n");
            let p = crate::theme::palette(dark);
            let job = document.layout(source, None, 410.0, p);
            assert_eq!(job.text.chars().count(), source.chars().count());
            assert!(job.text.contains("**hello** [[Note]]"));
            assert!(!job.text.contains("````rust"));
            assert!(job.sections.iter().any(|s| s.format.color != p.ink));
        }
    }

    #[test]
    fn unfinished_block_keeps_its_last_line_and_pending_fence_literal() {
        let source = "```\nline\n```";
        let doc = Markdown::parse(source, Some(9), false);
        assert_eq!(&source[doc.blocks[0].body.clone()], "line\n```");
        let source = "~~~\nfirst\nlast 🌏";
        let doc = Markdown::parse(source, None, false);
        assert_eq!(&source[doc.blocks[0].body.clone()], "first\nlast 🌏");
    }
}
