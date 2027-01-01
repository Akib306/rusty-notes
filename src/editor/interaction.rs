use super::*;
use crate::markdown;
use crate::{vault::Vault, workspace::Workspace};
use egui::{Event, RawInput, Shape};

fn render(
    ctx: &Context,
    editor: &mut Editor,
    tab: &mut Tab,
    vault: &Vault,
    events: Vec<Event>,
) -> (egui::epaint::TextShape, Option<Link>) {
    render_input(
        ctx,
        editor,
        tab,
        vault,
        RawInput {
            events,
            ..Default::default()
        },
    )
}

fn render_input(
    ctx: &Context,
    editor: &mut Editor,
    tab: &mut Tab,
    vault: &Vault,
    input: RawInput,
) -> (egui::epaint::TextShape, Option<Link>) {
    let mut link = None;
    let mut output = ctx.run_ui(input, |ui| {
        link = editor.show(ui, tab, vault);
    });
    output.textures_delta.clear();
    let shape = output
        .shapes
        .into_iter()
        .find_map(|s| match s.shape {
            Shape::Text(shape) => Some(shape),
            _ => None,
        })
        .unwrap();
    (shape, link)
}

#[test]
fn typing_stays_raw_until_enter_and_source_is_lossless() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Test", false).unwrap();
    let tab = &mut ws.tabs[0];
    tab.note.text = "# Test\n\n".into();
    let ctx = Context::default();
    let mut editor = Editor {
        focus: true,
        ..Default::default()
    };
    render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    for input in ["**", "🌍", "**"] {
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text(input.into())],
        );
    }
    let (draft, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    assert_eq!(tab.note.text, "# Test\n\n**🌍**");
    assert!(tab.dirty());
    assert_eq!(
        draft.galley.text().replace('\u{2060}', ""),
        "Test\n\n**🌍**"
    );
    let enter = Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    let (live, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![enter]);
    assert_eq!(live.galley.text().replace('\u{2060}', ""), "Test\n\n🌍\n");
    assert_eq!(live.galley.end().index.0, tab.note.text.chars().count());
    let x = |i: usize| live.galley.pos_from_cursor(CCursor::new(i)).left();
    assert!(
        (x(0) - x(2)).abs() < 1.0,
        "hidden heading shifted by {} points",
        x(2) - x(0)
    );
    tab.source = true;
    let (raw, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    assert_eq!(raw.galley.text(), tab.note.text);
}

#[test]
fn block_shortcuts_use_a_typed_space_and_keep_the_rest_of_the_line_rendered() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    for (i, (prefix, projected)) in [
        ("#", ""),
        ("##", ""),
        ("###", ""),
        ("-", "• "),
        ("*", "• "),
        ("+", "• "),
        ("•", "• "),
        ("1.", "1. "),
        ("[]", "☐ "),
        ("\"", "┃ "),
        (">", "▼ "),
    ]
    .into_iter()
    .enumerate()
    {
        ws.create(&format!("Shortcut {i}"), false).unwrap();
        let tab = &mut ws.tabs[ws.active];
        let ctx = Context::default();
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        let (raw, _) = render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text(prefix.into())],
        );
        assert_eq!(raw.galley.text(), prefix);
        let (live, _) = render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text(" ".into())],
        );
        assert_eq!(
            live.galley.text().replace('\u{2060}', ""),
            projected,
            "{prefix}"
        );
        assert!(tab.draft_line.is_none(), "{prefix}");
        let (typed, _) = render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text("雪".into())],
        );
        assert_eq!(
            typed.galley.text().replace('\u{2060}', ""),
            format!("{projected}雪"),
            "{prefix}"
        );
        let markup = if prefix == ">" {
            markdown::TOGGLE_MARKER.to_owned()
        } else {
            format!("{prefix} ")
        };
        tab.source = true;
        let (source, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        assert_eq!(source.galley.text(), format!("{markup}雪"));
    }
}

#[test]
fn inline_shortcuts_wait_for_the_final_delimiter() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    for (i, (prefix, close, projected)) in [
        ("**雪*", "*", "雪"),
        ("*雪", "*", "雪"),
        ("_雪", "_", "雪"),
        ("~雪", "~", "雪"),
        ("`雪", "`", "雪"),
        ("<u>雪</u", ">", "雪"),
        ("a $$x$", "$", "a x"),
        ("[[Plan|雪]", "]", "雪"),
        ("[雪](Plan.md", ")", "雪"),
        ("https://example.org", " ", "https://example.org "),
    ]
    .into_iter()
    .enumerate()
    {
        ws.create(&format!("Inline {i}"), false).unwrap();
        let tab = &mut ws.tabs[ws.active];
        let ctx = Context::default();
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        let (raw, _) = render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text(prefix.into())],
        );
        assert_eq!(raw.galley.text(), prefix);
        let (live, _) = render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text(close.into())],
        );
        assert_eq!(
            live.galley.text().replace('\u{2060}', ""),
            projected,
            "{prefix}"
        );
        assert!(tab.draft_line.is_none(), "{prefix}");
        assert_eq!(tab.note.text, format!("{prefix}{close}"));
    }
}

#[test]
fn divider_commits_on_third_dash_and_paste_skips_typing_shortcuts() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Shortcut", false).unwrap();
    let tab = &mut ws.tabs[0];
    let ctx = Context::default();
    let mut editor = Editor {
        focus: true,
        ..Default::default()
    };
    tab.note.text = "Paragraph\n".into();
    render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    for _ in 0..3 {
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text("-".into())],
        );
    }
    assert_eq!(tab.note.text, "Paragraph\n\n---");
    assert_eq!(editor.document.rules.len(), 1);
    assert!(tab.draft_line.is_none());

    ws.create("Pasted", false).unwrap();
    let tab = &mut ws.tabs[ws.active];
    editor.focus = true;
    let (raw, _) = render(
        &ctx,
        &mut editor,
        tab,
        &ws.vault,
        vec![Event::Paste("> ".into())],
    );
    assert_eq!(raw.galley.text(), "> ");
    assert_eq!(tab.note.text, "> ");
    assert!(editor.document.toggles.is_empty());
}

#[test]
fn a_saved_toggle_can_indent_its_first_child() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Toggle", false).unwrap();
    let tab = &mut ws.tabs[0];
    tab.note.text = format!("{}Packing list\n", markdown::TOGGLE_MARKER);
    let ctx = Context::default();
    let mut editor = Editor {
        focus: true,
        ..Default::default()
    };
    let (opened, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    assert_eq!(
        opened.galley.text().replace('\u{2060}', ""),
        "▼ Packing list\n"
    );
    render(
        &ctx,
        &mut editor,
        tab,
        &ws.vault,
        vec![Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    render(
        &ctx,
        &mut editor,
        tab,
        &ws.vault,
        vec![Event::Text("Notebook".into())],
    );
    render(
        &ctx,
        &mut editor,
        tab,
        &ws.vault,
        vec![Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    assert!(tab.note.text.contains("\n\tNotebook"));
    assert_eq!(editor.document.toggles.len(), 1);
    assert_eq!(
        &tab.note.text[editor.document.toggles[0].body.clone()],
        "\tNotebook\n"
    );
}

#[test]
fn live_layout_tracks_caret_text_and_display_scale() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Test", false).unwrap();
    let tab = &mut ws.tabs[0];
    tab.note.text = "**word**".into();
    let ctx = Context::default();
    let mut editor = Editor {
        focus: true,
        ..Default::default()
    };
    let input = |scale| {
        let mut input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(700.0, 490.0),
            )),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        input
    };
    let (hidden, _) = render_input(&ctx, &mut editor, tab, &ws.vault, input(1.0));
    assert_eq!(hidden.galley.text().replace('\u{2060}', ""), "word");

    let mut state = state(&ctx, tab);
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(4))));
    state.store(&ctx, editor_id(tab.id));
    let (revealed, _) = render_input(&ctx, &mut editor, tab, &ws.vault, input(1.0));
    assert_eq!(revealed.galley.text(), "**word**");

    tab.note.text = "**edit**".into();
    let (edited, _) = render_input(&ctx, &mut editor, tab, &ws.vault, input(1.0));
    assert_eq!(edited.galley.text(), "**edit**");
    let (scaled, _) = render_input(&ctx, &mut editor, tab, &ws.vault, input(2.0));
    assert_eq!(
        scaled.galley.job.wrap.max_width,
        edited.galley.job.wrap.max_width
    );
    assert_eq!(scaled.galley.pixels_per_point, 2.0);
    assert_eq!(scaled.galley.text(), "**edit**");
}

#[test]
fn previews_stay_warm_in_source_and_clear_on_tab_switch() {
    use std::{
        thread,
        time::{Duration, Instant},
    };

    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Picture", false).unwrap();
    ws.create("Blank", false).unwrap();
    image::RgbaImage::new(4, 3)
        .save(dir.path().join("picture.png"))
        .unwrap();
    ws.tabs[0].note.text = "![Picture](picture.png)".into();
    let ctx = Context::default();
    let mut editor = Editor::default();
    let timeout = Instant::now() + Duration::from_secs(3);
    let texture = loop {
        render(&ctx, &mut editor, &mut ws.tabs[0], &ws.vault, vec![]);
        if let Some(texture) = &editor.document.pictures[0].texture {
            break texture.id();
        }
        assert!(Instant::now() < timeout, "image preview took too long");
        thread::sleep(Duration::from_millis(2));
    };

    for source in [true, false] {
        ws.tabs[0].source = source;
        render(&ctx, &mut editor, &mut ws.tabs[0], &ws.vault, vec![]);
        assert_eq!(
            editor.document.pictures[0].texture.as_ref().unwrap().id(),
            texture
        );
    }
    render(&ctx, &mut editor, &mut ws.tabs[1], &ws.vault, vec![]);
    assert!(editor.document.pictures.is_empty());
    assert!(editor.layout.is_none());
}

#[test]
fn tab_indents_on_the_first_live_frame_after_a_source_edit() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Test", false).unwrap();
    let tab = &mut ws.tabs[0];
    tab.note.text = "```\ncode\n```\n".into();
    tab.source = true;
    let ctx = Context::default();
    let mut editor = Editor {
        focus: true,
        ..Default::default()
    };
    render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    let mut state = state(&ctx, tab);
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(8))));
    state.store(&ctx, editor_id(tab.id));
    render(
        &ctx,
        &mut editor,
        tab,
        &ws.vault,
        vec![Event::Text("!".into())],
    );

    tab.source = false;
    render(
        &ctx,
        &mut editor,
        tab,
        &ws.vault,
        vec![Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    assert_eq!(tab.note.text, "```\ncode!\t\n```\n");
}

#[test]
#[ignore = "editor benchmark"]
fn editor_timings() {
    use std::{hint::black_box, time::Instant};

    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Benchmark", false).unwrap();
    let tab = &mut ws.tabs[0];
    let ctx = Context::default();
    let mut editor = Editor {
        focus: true,
        ..Default::default()
    };
    tab.note.text = "## Notes\n\nA **bold** idea with _emphasis_, `code`, and a [[Plan|link]].\n\n"
        .repeat(1200);
    for source in [false, true] {
        tab.source = source;
        for _ in 0..10 {
            black_box(render(&ctx, &mut editor, tab, &ws.vault, vec![]));
        }
        let mut times = [0; 7];
        for time in &mut times {
            let start = Instant::now();
            for _ in 0..30 {
                black_box(render(&ctx, &mut editor, tab, &ws.vault, vec![]));
            }
            *time = start.elapsed().as_nanos() / 30;
        }
        times.sort_unstable();
        eprintln!(
            "source={source}, {} bytes, ns/frame {times:?}",
            tab.note.text.len()
        );
    }
}

#[test]
fn scrolling_to_the_end_keeps_decorations_aligned_and_bounds_table_drawing() {
    let root = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(root.path()).unwrap());
    ws.create("Scroll", false).unwrap();
    let tab = &mut ws.tabs[0];
    let ctx = Context::default();
    crate::ui::configure(&ctx);
    let mut editor = Editor::default();
    let prefix = "日本語 🌍 ".repeat(100);
    tab.note.text = format!(
        "{prefix}\n\n| A | B |\n|---|---|\n{}\n---\n\n<aside>\nLast callout\n</aside>\n\n```rust\nlast block\n```\n",
        "| 日 | 2 |\n".repeat(500)
    );
    for width in [420.0, 700.0] {
        let mut scroll = |offset| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 400.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::ScrollArea::vertical()
                        .vertical_scroll_offset(offset)
                        .show(ui, |ui| {
                            editor.show(ui, tab, &ws.vault);
                        });
                },
            );
            out.textures_delta.clear();
            out
        };
        let top = scroll(0.0);
        let has_copy = |out: &egui::FullOutput| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == "Copy"))
        };
        assert!(!has_copy(&top));
        let height = top
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text().contains("Last callout") => {
                    Some(t.galley.size().y)
                }
                _ => None,
            })
            .unwrap();
        let bottom = scroll(height - 395.0);
        assert!(has_copy(&bottom));
        let painted = bottom
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Vec(v) => Some(v.len()),
                _ => None,
            })
            .max()
            .unwrap();
        assert!((5..40).contains(&painted), "{painted} background shapes");
        assert_eq!(editor.grids.len(), 1);
    }
}

#[test]
fn leaving_a_final_fence_only_adds_a_newline_when_typing() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    for (i, fence) in ["```", "~~~~"].into_iter().enumerate() {
        ws.create(&format!("Fence {i}"), false).unwrap();
        let tab = &mut ws.tabs[ws.active];
        let original = format!("{fence}\n世界\n{fence}");
        tab.note.text = original.clone();
        let ctx = Context::default();
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        let mut saved = state(&ctx, tab);
        saved
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(fence.len() + 2))));
        saved.store(&ctx, editor_id(tab.id));
        render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Key {
                key: egui::Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert_eq!(tab.note.text, original);
        assert!(!tab.dirty());
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text("After".into())],
        );
        assert_eq!(tab.note.text, format!("{original}\nAfter"));
        assert!(tab.dirty());
    }
}

#[test]
fn third_backtick_places_cursor_inside_a_complete_block() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("🌲", false).unwrap();
    let tab = &mut ws.tabs[0];
    let ctx = Context::default();
    let mut editor = Editor {
        focus: true,
        ..Default::default()
    };
    render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    for _ in 0..3 {
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text("`".into())],
        );
    }
    assert_eq!(tab.note.text, "```\n\n```\n");
    assert_eq!(editor.document.blocks.len(), 1);
    assert!(tab.draft_line.is_none());
    render(
        &ctx,
        &mut editor,
        tab,
        &ws.vault,
        vec![Event::Text("**literal**".into())],
    );
    assert_eq!(tab.note.text, "```\n**literal**\n```\n");
    render(
        &ctx,
        &mut editor,
        tab,
        &ws.vault,
        vec![Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    render(
        &ctx,
        &mut editor,
        tab,
        &ws.vault,
        vec![Event::Text("After".into())],
    );
    assert!(tab.note.text.ends_with("\n```\nAfter"), "{}", tab.note.text);
    assert!(tab.dirty());
}

#[test]
fn fence_shortcut_does_not_pair_inline_closing_existing_pasted_or_source_text() {
    for raw in [
        "text ```",
        "    ```",
        "```rust\nx\n```",
        "~~~~\n```",
        "```\nhello\n```",
    ] {
        let mut text = raw.to_owned();
        let pos = if raw == "```\nhello\n```" {
            3
        } else {
            text.chars().count()
        };
        assert!(pair_fence(&mut text, CCursor::new(pos)).is_none(), "{raw}");
    }
    let mut text = "  ```\nnext".to_owned();
    let cursor = pair_fence(&mut text, CCursor::new(5)).unwrap();
    assert_eq!(text, "  ```\n  \n  ```\nnext");
    assert_eq!(cursor.index.0, 8);

    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    let ctx = Context::default();
    for (source, input) in [
        (false, Event::Paste("```".into())),
        (true, Event::Text("```".into())),
    ] {
        ws.create(if source { "Source" } else { "Paste" }, false)
            .unwrap();
        let tab = &mut ws.tabs[ws.active];
        tab.source = source;
        let mut editor = Editor {
            focus: true,
            ..Default::default()
        };
        render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        render(&ctx, &mut editor, tab, &ws.vault, vec![input]);
        assert_eq!(tab.note.text, "```");
    }
}

#[test]
fn blinking_caret_follows_the_font_instead_of_row_padding() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Test", false).unwrap();
    let tab = &mut ws.tabs[0];
    let ctx = Context::default();
    crate::ui::configure(&ctx);
    let mut editor = Editor {
        focus: true,
        ..Default::default()
    };
    tab.note.text = "# Heading\nBody\n```\ncode\n```\n".into();
    render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    let stroke = ctx.global_style().visuals.text_cursor.stroke;
    for (index, min, max) in [
        (4, 28., 36.),
        (12, 14., 19.),
        (21, 12., 18.),
        (tab.note.text.chars().count(), 14., 19.),
    ] {
        let mut state = state(&ctx, tab);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(index))));
        state.store(&ctx, editor_id(tab.id));
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            editor.show(ui, tab, &ws.vault);
        });
        output.textures_delta.clear();
        let height = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::LineSegment { points, stroke: s } if *s == stroke => {
                    Some(points[1].y - points[0].y)
                }
                _ => None,
            })
            .expect("focused text caret");
        assert!(
            (min..=max).contains(&height),
            "caret at {index} is {height} points high"
        );
    }
}

#[test]
fn typing_a_fence_commits_on_return_and_keeps_code_literal() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Test", false).unwrap();
    let tab = &mut ws.tabs[0];
    let ctx = Context::default();
    let mut editor = Editor {
        focus: true,
        ..Default::default()
    };
    render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    let enter = Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    for line in ["```rust", "// **literal** 🌲 [[Note]]", "```", "**after**"] {
        let (raw, _) = render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text(line.into())],
        );
        assert!(raw.galley.text().ends_with(line), "typing {line}");
        let (live, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![enter.clone()]);
        assert_eq!(live.galley.end().index.0, tab.note.text.chars().count());
        assert_eq!(editor.document.blocks.len(), 1);
        assert!(editor.document.links.is_empty());
        if line == "**after**" {
            assert_eq!(
                live.galley.text().replace('\u{2060}', ""),
                "\n// **literal** 🌲 [[Note]]\n\nafter\n"
            );
        }
    }
}

#[test]
fn tasks_toggle_in_place_and_plain_urls_click_through_as_web_destinations() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Test", false).unwrap();
    let tab = &mut ws.tabs[0];
    tab.note.text = "🌲\n\n- [ ] Trip\n\nhttps://example.org".into();
    let ctx = Context::default();
    let mut editor = Editor::default();
    for (label, expected) in [("☐", "[x]"), ("☑", "[ ]"), ("https", "[ ]")] {
        let (shape, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        let index = shape
            .galley
            .text()
            .split_once(label)
            .unwrap()
            .0
            .chars()
            .count();
        let cursor = shape.galley.pos_from_cursor(CCursor::new(index));
        let pos = shape.pos + cursor.center().to_vec2() + egui::vec2(3.0, 0.0);
        let click = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::PointerMoved(pos), click(true)],
        );
        let (_, link) = render(&ctx, &mut editor, tab, &ws.vault, vec![click(false)]);
        assert!(tab.note.text.contains(expected), "{}", tab.note.text);
        if label == "https" {
            let link = link.unwrap();
            assert_eq!(link.destination, markdown::Destination::Web);
            assert_eq!(link.target, "https://example.org");
        } else {
            assert!(link.is_none());
            assert!(tab.dirty());
        }
    }
}

#[test]
fn clicks_hit_the_rendered_label_after_unicode_and_hidden_syntax() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Test", false).unwrap();
    let tab = &mut ws.tabs[0];
    tab.note.text = "π **go** [[Target|read me]]".to_owned();
    let ctx = Context::default();
    let mut editor = Editor::default();
    let (shape, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    let at = tab
        .note
        .text
        .split("read me")
        .next()
        .unwrap()
        .chars()
        .count()
        + 2;
    let pos = shape.pos
        + shape
            .galley
            .pos_from_cursor(CCursor::new(at))
            .center()
            .to_vec2();
    let button = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    render(
        &ctx,
        &mut editor,
        tab,
        &ws.vault,
        vec![Event::PointerMoved(pos), button(true)],
    );
    let (_, link) = render(&ctx, &mut editor, tab, &ws.vault, vec![button(false)]);
    assert_eq!(link.unwrap().target, "Target");
}

fn click(
    ctx: &Context,
    editor: &mut Editor,
    tab: &mut Tab,
    vault: &Vault,
    pos: egui::Pos2,
) -> Option<Link> {
    let button = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    render(
        ctx,
        editor,
        tab,
        vault,
        vec![Event::PointerMoved(pos), button(true)],
    );
    render(ctx, editor, tab, vault, vec![button(false)]).1
}

#[test]
fn typing_in_empty_table_cells_keeps_the_grid_visible() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Table", false).unwrap();
    let tab = &mut ws.tabs[0];
    let ctx = Context::default();
    crate::ui::configure(&ctx);
    let mut editor = Editor::default();
    format_selection(
        &ctx,
        tab,
        Format::Table {
            columns: 3,
            rows: 2,
        },
    );
    for col in 0..3 {
        let (shape, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        let edges = &editor.grids[0].boundaries;
        let x = (edges[col] + edges[col + 1]) * 0.5;
        let y = shape.galley.rows[2].rect().center().y;
        click(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            shape.pos + egui::vec2(x, y),
        );
        let input = Event::Text((col + 1).to_string());
        render(&ctx, &mut editor, tab, &ws.vault, vec![input]);
        assert!(tab.draft_line.is_none());
    }
    assert_eq!(tab.note.text.lines().nth(2).unwrap(), "| 1 | 2 | 3 |");
}

#[test]
fn folded_groups_follow_their_note_through_unrelated_edits_and_reparses() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Groups", false).unwrap();
    let tab = &mut ws.tabs[0];
    tab.note.text =
        "before\n\n> [!toggle] Title\n  hidden\n\n> [!toggle] Title\n  visible\n\nafter".into();
    let ctx = Context::default();
    let mut editor = Editor::default();
    let (shape, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    let pos = shape.pos
        + shape
            .galley
            .pos_from_cursor(CCursor::new(8))
            .center()
            .to_vec2()
        + egui::vec2(3., 0.);
    click(&ctx, &mut editor, tab, &ws.vault, pos);
    for index in [0, tab.note.text.chars().count()] {
        let mut saved = state(&ctx, tab);
        saved
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(index))));
        saved.store(&ctx, editor_id(tab.id));
        editor.focus = true;
        render(
            &ctx,
            &mut editor,
            tab,
            &ws.vault,
            vec![Event::Text("日".into())],
        );
        editor.reset();
        let (shape, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        assert!(!shape.galley.text().contains("hidden"));
        assert!(shape.galley.text().contains("visible"));
        assert!(tab.note.text.contains("hidden"));
    }
}

#[test]
fn disclosure_hides_indented_lines_without_mutating_source_or_later_links() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Toggle", false).unwrap();
    let tab = &mut ws.tabs[0];
    let source = "🌍\n\n> Plan\n  **hidden**\n  - [x] nested\n\n[[Next]]\n\n> regular quote";
    tab.note.text = source.into();
    let ctx = Context::default();
    let mut editor = Editor::default();
    for expected in ["▼", "▶", "▼"] {
        let (shape, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        let galley = &shape.galley;
        assert_eq!(galley.end().index.0, source.chars().count());
        assert!(galley.text().contains("┃ regular quote"));
        assert_eq!(galley.text().contains("hidden"), expected == "▼");
        assert_eq!(galley.rows[3].height() == 0.0, expected == "▶");
        let label = if expected == "▶" { "Next" } else { expected };
        let index = galley.text().split_once(label).unwrap().0.chars().count();
        let pos = shape.pos
            + galley
                .pos_from_cursor(CCursor::new(index))
                .center()
                .to_vec2()
            + egui::vec2(3.0, 0.0);
        let result = click(&ctx, &mut editor, tab, &ws.vault, pos);
        if expected == "▶" {
            assert_eq!(result.unwrap().target, "Next");
            let arrow = shape.pos
                + galley.pos_from_cursor(CCursor::new(3)).center().to_vec2()
                + egui::vec2(3.0, 0.0);
            click(&ctx, &mut editor, tab, &ws.vault, arrow);
        }
        assert_eq!(tab.note.text, source);
        assert!(!tab.dirty());
    }
    tab.source = true;
    assert_eq!(
        render(&ctx, &mut editor, tab, &ws.vault, vec![])
            .0
            .galley
            .text(),
        source
    );
}

#[test]
fn clicking_short_task_grows_marker_once_and_preserves_unicode_neighbors() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Tasks", false).unwrap();
    let tab = &mut ws.tabs[0];
    tab.note.text = "日\n[] 🎯 **go**\n[[next]]".into();
    let ctx = Context::default();
    let mut editor = Editor::default();
    for expected in ["[x]", "[ ]"] {
        let (shape, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        let pos = shape.pos
            + shape
                .galley
                .pos_from_cursor(CCursor::new(2))
                .center()
                .to_vec2()
            + egui::vec2(3.0, 0.0);
        click(&ctx, &mut editor, tab, &ws.vault, pos);
        assert_eq!(tab.note.text, format!("日\n{expected} 🎯 **go**\n[[next]]"));
        assert!(tab.dirty());
    }
}

#[test]
fn formula_preview_reserves_space_reveals_source_and_preserves_following_text() {
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
    ws.create("Equations", false).unwrap();
    let tab = &mut ws.tabs[0];
    let source = "日 $x^2$ end\n\n$$\n\\frac{1}{2}\n$$\n\n**next**";
    tab.note.text = source.into();
    let ctx = Context::default();
    let mut editor = Editor {
        focus: true,
        ..Default::default()
    };
    let timeout = Instant::now() + Duration::from_secs(4);
    let shape = loop {
        let (shape, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
        assert_eq!(editor.document.equations.len(), 2);
        if editor
            .document
            .equations
            .iter()
            .all(|eq| eq.texture.is_some())
        {
            break shape;
        }
        assert!(Instant::now() < timeout, "missing equation preview");
        std::thread::sleep(Duration::from_millis(2));
    };
    let galley = &shape.galley;
    assert_eq!(
        galley.text().replace('\u{2060}', ""),
        "日  end\n\n\n\n\n\nnext"
    );
    assert_eq!(galley.end().index.0, source.chars().count());
    let before = galley.pos_from_cursor(CCursor::new(2));
    let after = galley.pos_from_cursor(CCursor::new(7));
    assert!(after.left() - before.left() > 12.0);
    let pos = shape.pos
        + egui::vec2(
            before.left() * 0.25 + after.left() * 0.75,
            before.center().y,
        );
    click(&ctx, &mut editor, tab, &ws.vault, pos);
    let (revealed, _) = render(&ctx, &mut editor, tab, &ws.vault, vec![]);
    assert!(revealed.galley.text().contains("$x^2$"));
    assert_eq!(tab.note.text, source);
    assert!(!tab.dirty());
}
