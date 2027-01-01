use super::*;
use crate::theme::{DARK, LIGHT};
use eframe::egui::{
    Context, TextFormat,
    text::{CCursor, LayoutJob},
};

fn format_at<'a>(job: &'a LayoutJob, word: &str) -> &'a TextFormat {
    let index = job.text.find(word).unwrap();
    &job.sections
        .iter()
        .find(|s| (s.byte_range.start.0..s.byte_range.end.0).contains(&index))
        .unwrap()
        .format
}

fn visible(source: &str) -> String {
    let job = Markdown::parse(source, None, false).layout(source, None, 600.0, &LIGHT);
    assert_eq!(job.text.chars().count(), source.chars().count());
    assert_eq!(job.text.matches('\n').count(), source.matches('\n').count());
    job.text.replace(HIDDEN, "")
}

#[test]
fn closing_display_math_leaves_trailing_text_and_local_links_live() {
    let text = "$$\nx^2\n$$ **after** [[Project.dev|note]] and $y$\n";
    let doc = Markdown::parse(text, None, false);
    assert_eq!(doc.equations.len(), 2);
    assert_eq!(&text[doc.equations[0].range.clone()], "$$\nx^2\n$$");
    assert_eq!(visible(text), "\nx^2\n after note and y\n");
    assert_eq!(doc.links.len(), 1);
    assert_eq!(doc.links[0].destination, Destination::Wiki);
    assert_eq!(doc.links[0].target, "Project.dev");
}

#[test]
fn balanced_underline_and_colors_compose_in_both_themes() {
    let text =
        r#"<u>**旅** <span color="pink">petal</span></u> <span color="yellow_bg">sun</span>"#;
    assert_eq!(visible(text), "旅 petal sun");
    for p in [&LIGHT, &DARK] {
        let doc = Markdown::parse(text, None, false);
        let job = doc.layout(text, None, 600.0, p);
        assert!(!format_at(&job, "旅").coords.as_ref().is_empty());
        let pink = format_at(&job, "petal");
        assert_eq!(pink.color, p.colors[8]);
        assert_eq!(pink.underline.color, pink.color);
        assert_ne!(
            format_at(&job, "sun").background,
            eframe::egui::Color32::TRANSPARENT
        );
        let revealed = doc.layout(text, text.find("petal"), 600.0, p);
        assert!(
            revealed
                .text
                .contains(r#"<span color="pink">petal</span></u>"#)
        );
    }
    assert_eq!(visible("<b>b</b> <i>i</i> <s>s</s> ~gone~"), "b i s gone");
    for raw in [
        "<u>not closed",
        "<u>a\n\nb</u>",
        "<u><i>x</u></i>",
        "<u onclick=\"bad\">x</u>",
        "<span color=\"black\">x</span>",
        "<span color=\"red;display:none\">x</span>",
    ] {
        assert_eq!(visible(raw), raw);
    }
}

#[test]
fn tasks_and_quotes_are_recognized_only_at_literal_line_starts() {
    let source = "日\n[] **task**\n[ ] open\n[x] done\n[X] done too\n\" quote\n• bullet\n\n- [] first\n-   [x] last";
    let doc = Markdown::parse(source, None, false);
    assert_eq!(
        visible(source),
        "日\n☐ task\n☐ open\n☑ done\n☑ done too\n┃ quote\n• bullet\n\n☐ first\n☑ last"
    );
    assert_eq!(
        doc.tasks
            .iter()
            .map(|range| &source[range.clone()])
            .collect::<Vec<_>>(),
        ["[]", "[ ]", "[x]", "[X]", "[]", "[x]"]
    );
    let job = doc.layout(source, None, 500.0, &LIGHT);
    assert!(format_at(&job, "done").strikethrough.width > 0.0);
    assert_eq!(format_at(&job, "open").strikethrough.width, 0.0);
    for raw in [
        "[]no",
        "[x](Plan.md)",
        "[[x]]",
        "mid [] text",
        "\\[] item",
        "\u{60}[] literal\u{60}",
        "~~~\n[] task\n~~~",
        "![[] text](image.png)",
    ] {
        assert!(Markdown::parse(raw, None, false).tasks.is_empty(), "{raw}");
    }
}

#[test]
fn table_cells_keep_formatting_and_align_real_cursor_positions() {
    let source = "🌲\n\n| Kind | Count |\n| :--- | ---: |\n| **alpha** | 100 |\n| [[Note]] | 2 |";
    let doc = Markdown::parse(source, None, false);
    assert_eq!(
        visible(source),
        "🌲\n\n│Kind│Count│\n\n│alpha│100│\n│Note│2│"
    );
    assert_eq!(&source[doc.links[0].label.clone()], "Note");
    let ctx = Context::default();
    crate::ui::configure(&ctx);
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let (job, grids) = doc.live_layout(ui, source, None, 560.0);
        assert_eq!(grids[0].boundaries.len(), 3);
        assert!(!format_at(&job, "Kind").coords.as_ref().is_empty());
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let x = |needle: &str| {
            let index = source[..source.find(needle).unwrap()].chars().count();
            galley.pos_from_cursor(CCursor::new(index)).left()
        };
        assert!((x("alpha") - x("Note")).abs() < 1.5);
        assert!((x("100 |") + 0.1) < x("2 |"));
        let gaps: Vec<_> = galley
            .rows
            .iter()
            .filter(|r| r.glyphs.iter().any(|g| g.chr == '│'))
            .map(|row| {
                row.glyphs
                    .iter()
                    .filter(|g| g.chr == '│')
                    .map(|g| g.pos.x)
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(gaps.len(), 3);
        for row in &gaps {
            assert_eq!(row.len(), 3);
            for i in 0..3 {
                assert!((row[i] - gaps[0][i]).abs() < 1.5, "{gaps:?}");
            }
        }
        let (narrow, grids) = doc.live_layout(ui, source, None, 65.0);
        assert!(grids.is_empty());
        assert_eq!(narrow.text, galley.text());
        assert!(narrow.sections.iter().all(|s| s.leading_space == 0.0));
    });
    output.textures_delta.clear();
}

#[test]
fn drafts_and_code_do_not_activate_extensions() {
    for item in [
        "[] item",
        "[x] done",
        "\" quote",
        "<u>ü</u>",
        "$x^2$",
        "$$x$$",
        "> Fold",
    ] {
        let source = format!("# Title\n\n{item}\n\n**next**");
        let draft = Markdown::parse(&source, Some("# Title\n\n".len()), false);
        assert!(draft.tasks.is_empty() && draft.equations.is_empty());
        assert_eq!(
            draft
                .layout(&source, None, 600.0, &LIGHT)
                .text
                .replace(HIDDEN, ""),
            format!("Title\n\n{item}\n\nnext")
        );
        let code = format!("~~~\n{item}\n~~~");
        assert_eq!(visible(&code), format!("\n{item}\n"));
    }
}

#[test]
fn math_events_are_opaque_to_links_and_have_a_lossless_fallback() {
    let text = "a $x^2$ and $$y$$\n\n$$\n\\frac{a}{b}\n$$\n\n$[[No]]$ and `$z$` and $5 or $8";
    let doc = Markdown::parse(text, None, false);
    assert_eq!(doc.equations.len(), 4);
    assert!(doc.links.is_empty());
    assert_eq!(
        visible(text),
        "a x^2 and y\n\n\n\\frac{a}{b}\n\n\n[[No]] and $z$ and $5 or $8"
    );
    let caret = text.find("x^2").unwrap();
    let revealed = doc.layout(text, Some(caret), 640.0, &LIGHT);
    assert!(revealed.text.contains("$x^2$"));
}

#[test]
fn exported_callouts_keep_nested_markdown_and_ignore_unsafe_or_incomplete_tags() {
    let s = "🌍\n\n<aside>\n💡 **Idea**\n\nSee [[Plan]].\n\n</aside>\n\nAfter";
    let doc = Markdown::parse(s, None, false);
    assert_eq!(doc.callouts.len(), 1);
    assert_eq!(visible(s), "🌍\n\n\n💡 Idea\n\nSee Plan.\n\n\n\nAfter");
    assert_eq!(&s[doc.links[0].label.clone()], "Plan");
    assert_eq!(visible("<callout>\n**Text**\n</callout>"), "\nText\n");
    for raw in [
        "<aside>\nbroken",
        "<aside onclick=\"x\">\nx\n</aside>",
        "<script>\n<aside>\nx\n</aside>\n</script>",
        "~~~\n<aside>\nx\n</aside>\n~~~",
        "<aside>\nx\n</callout>",
    ] {
        assert!(
            Markdown::parse(raw, None, false).callouts.is_empty(),
            "{raw}"
        );
    }
}

#[test]
fn live_markers_have_local_glyphs_without_system_fonts() {
    let ctx = Context::default();
    crate::ui::configure(&ctx);
    let source = "[] check\n[x] done\n\" quote\n\n> More\n  nested\n\nA | B\n--- | ---\na | b";
    let doc = Markdown::parse(source, None, false);
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let (job, _) = doc.live_layout(ui, source, None, 560.0);
        ui.fonts_mut(|fonts| {
            for ch in ['☐', '☑', '┃', '▼', '│'] {
                let fmt = format_at(&job, &ch.to_string());
                assert!(fonts.has_glyph(&fmt.font_id, ch), "missing {ch}");
            }
        });
    });
    output.textures_delta.clear();
}

#[test]
fn a_multiline_formula_is_one_preview_across_task_styling() {
    use eframe::egui::{Color32, ColorImage, TextureOptions};
    let source = "- [x] $$\nα^2 + β^2\n$$\n\n$π$ and [[next]]";
    let ctx = Context::default();
    let mut doc = Markdown::parse(source, None, false);
    assert_eq!(doc.equations.len(), 2);
    for eq in &mut doc.equations {
        eq.texture = Some(ctx.load_texture(
            "equation",
            ColorImage::filled([40, 24], Color32::BLACK),
            TextureOptions::LINEAR,
        ));
    }
    let job = doc.layout(source, None, 500.0, &LIGHT);
    assert_eq!(job.text.chars().count(), source.chars().count());
    assert_eq!(job.text.matches('\n').count(), source.matches('\n').count());
    assert_eq!(
        job.sections
            .iter()
            .filter(|s| s.leading_space > 0.0)
            .count(),
        2
    );
    assert_eq!(job.text.replace(HIDDEN, ""), "☑ \n\n\n\n and next");
}

#[test]
fn guide_renders_without_rewriting_source_and_with_a_draft_on_each_line() {
    let guide = include_str!("../../assets/starter/Writing guide.md");
    let doc = Markdown::parse(guide, None, false);
    assert_eq!(doc.callouts.len(), 1);
    assert_eq!(doc.tables.len(), 1);
    assert_eq!(doc.toggles.len(), 1);
    assert_eq!(doc.tasks.len(), 2);
    assert_eq!(doc.equations.len(), 1);
    let mut start = 0;
    for line in guide.split_inclusive('\n') {
        let doc = Markdown::parse(guide, Some(start), false);
        let job = doc.layout(guide, Some(start), 600.0, &LIGHT);
        assert_eq!(job.text.chars().count(), guide.chars().count(), "{line}");
        let actual: String = job
            .text
            .chars()
            .skip(guide[..start].chars().count())
            .take(line.chars().count())
            .collect();
        assert_eq!(actual, line);
        start += line.len();
    }
}

#[test]
fn adjacent_disclosures_do_not_consume_the_next_quote_or_each_other() {
    let source = "> one\n  first\n> two\n  second\n> ordinary\n> quote";
    assert_eq!(
        visible(source),
        "▼ one\n  first\n▼ two\n  second\n┃ ordinary\n┃ quote"
    );
    let mut doc = Markdown::parse(source, None, false);
    doc.toggles[0].collapsed = true;
    let job = doc.layout(source, None, 500.0, &LIGHT);
    assert_eq!(
        job.text.replace(HIDDEN, ""),
        "▶ one\n\n▼ two\n  second\n┃ ordinary\n┃ quote"
    );
    doc.expand_at(source.find("first").unwrap(), &mut Default::default());
    assert!(!doc.toggles[0].collapsed);
}

#[test]
fn nested_image_alt_text_is_literal_and_never_opens_a_link() {
    let source = "![a ![alt](inner.jpg) $x$ https://example.org](outer.jpg)";
    let doc = Markdown::parse(source, None, false);
    assert_eq!(doc.pictures.len(), 1);
    assert!(doc.links.is_empty() && doc.equations.is_empty());
    assert_eq!(visible(source), source);
}

#[test]
fn live_combines_file_compatibility_and_editor_extensions() {
    let source = concat!(
        "> Title\n\n[] open\n\n- [x] done\n\n",
        "~literal~ ~~strike~~ <u>underline</u> &amp; &#10; 東京\n\n",
        "| A | B |\n| --- | --- |\n| a\\|b | c | extra |\n| d |\n\n",
        "[Ref][] www.example.org ![alt](local.png) [[Plan]]\n\n",
        "[Ref]: https://example.com\n",
    );
    let doc = Markdown::parse(source, None, false);
    let job = doc.layout(source, None, 640.0, &LIGHT);
    let projected = job.text.replace(HIDDEN, "");
    assert_eq!(job.text.chars().count(), source.chars().count());
    assert_eq!(job.text.matches('\n').count(), source.matches('\n').count());
    assert!(projected.starts_with("┃ Title\n\n☐ open\n\n☑ done"));
    assert!(projected.contains("literal strike underline &   東京"));
    assert!(projected.contains("│a|b│c│\n│d│"));
    assert!(projected.contains("Ref www.example.org ![alt](local.png) Plan"));
    assert!(!projected.contains("[Ref]:"));
    assert_eq!(doc.tasks.len(), 2);
    assert!(doc.toggles.is_empty());
    assert_eq!(doc.pictures.len(), 1);
    assert_eq!(doc.links[0].target, "https://example.com");
    assert_eq!(doc.links[1].target, "https://www.example.org");

    let caret = source.find("extra").unwrap();
    assert!(
        doc.layout(source, Some(caret), 640.0, &LIGHT)
            .text
            .contains("extra")
    );
    let caret = source.find("&amp;").unwrap() + 1;
    assert!(
        doc.layout(source, Some(caret), 640.0, &LIGHT)
            .text
            .contains("&amp;")
    );
}

#[test]
fn live_flattens_a_single_column_table_with_a_divider() {
    let source = "| A |\n| --- |\n| a\\|b |\n| `code` |\n";
    let doc = Markdown::parse(source, None, false);
    assert!(doc.tables.is_empty());
    assert_eq!(doc.rules.len(), 1);
    let job = doc.layout(source, None, 640.0, &LIGHT);
    assert_eq!(job.text.chars().count(), source.chars().count());
    assert_eq!(job.text.replace(HIDDEN, ""), "A\n\na|b\ncode\n");
    assert_eq!(
        format_at(&job, "code").font_id.family,
        eframe::egui::FontFamily::Monospace
    );
}

#[test]
fn live_distinguishes_equation_mode_and_preserves_multiline_cursors() {
    use eframe::egui::{Color32, ColorImage, TextureOptions};

    let source = "Before $$x^2$$ after\n\n$$\ny^2\n$$\n\nword$z$word and $\nw$\n\n[$t$](Plan.md)";
    let mut doc = Markdown::parse(source, None, false);
    let modes: Vec<_> = doc
        .equations
        .iter()
        .map(|eq| eq.target.is_display())
        .collect();
    assert_eq!(modes, [false, true, false, false]);
    let ctx = Context::default();
    for eq in &mut doc.equations {
        eq.texture = Some(ctx.load_texture(
            "equation",
            ColorImage::filled([120, 24], Color32::BLACK),
            TextureOptions::LINEAR,
        ));
    }
    for width in [53.0, 640.0] {
        let job = doc.layout(source, None, width, &LIGHT);
        assert_eq!(job.text.chars().count(), source.chars().count());
        assert_eq!(job.text.matches('\n').count(), source.matches('\n').count());
        let spaces: Vec<_> = job
            .sections
            .iter()
            .filter_map(|s| (s.leading_space > 0.0).then_some(s.leading_space))
            .collect();
        assert_eq!(spaces.len(), 4);
        if width == 640.0 {
            assert!(spaces[1] > spaces[0] * 4.0);
        }
    }
    let caret = source.find("y^2").unwrap();
    assert!(
        doc.layout(source, Some(caret), 640.0, &LIGHT)
            .text
            .contains("$$\ny^2\n$$")
    );
}
