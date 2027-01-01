mod sidebar;

use std::path::Path;

use eframe::egui::{
    self, Align, Button, Color32, Context, FontId, Frame, Id, Layout, Margin, Panel, Response,
    RichText, ScrollArea, Stroke, TextEdit, Ui, vec2,
};
use egui_phosphor::regular as icon;
pub use sidebar::Sidebar;

use crate::{
    app::{Action, Prompt},
    editor::{Editor, Format},
    theme::{self, COLOR_NAMES, Palette, colors},
    vault::title,
    workspace::{Tab, Workspace},
};

const CMD: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl+"
};

pub fn configure(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".into(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Inter.ttf")).into(),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".into());
    // Use the existing math face as a local fallback for checkbox symbols
    // on systems that lack a suitable symbol font.
    fonts.font_data.insert(
        "STIX Two Math".into(),
        egui::FontData::from_static(latex_rust::STIX_TWO_MATH_OTF).into(),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .push("STIX Two Math".into());
    // Icons are centered in their own boxes. The fallback-font baseline
    // adjustment in egui_phosphor would shift them down beside Inter.
    fonts.font_data.insert(
        "phosphor".into(),
        egui::FontData::from_static(egui_phosphor::Variant::Regular.font_bytes()).into(),
    );
    fonts.families.insert(
        egui::FontFamily::Name("phosphor".into()),
        vec!["phosphor".into()],
    );
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|style| {
        let p = theme::palette(style.visuals.dark_mode);
        style.spacing.item_spacing = vec2(6.0, 6.0);
        style.spacing.button_padding = vec2(7.0, 5.0);
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(14.0));
        let visuals = &mut style.visuals;
        visuals.panel_fill = p.paper;
        visuals.window_fill = p.paper;
        visuals.selection.bg_fill = p.selection;
        visuals.weak_text_color = Some(p.muted);
        visuals.text_cursor.stroke = Stroke::new(1.5, p.accent);
        visuals.window_stroke = Stroke::new(1.0, p.border);
        visuals.extreme_bg_color = p.surface;
        visuals.faint_bg_color = p.surface;
        visuals.hyperlink_color = p.accent;
        visuals.selection.stroke = Stroke::new(1.5, p.accent);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.ink);
        let widgets = &mut visuals.widgets;
        for w in [
            &mut widgets.active,
            &mut widgets.inactive,
            &mut widgets.hovered,
        ] {
            w.bg_stroke = Stroke::NONE;
            w.corner_radius = 6.into();
            w.expansion = 0.0;
            w.fg_stroke = Stroke::new(1.0, p.secondary);
        }
        widgets.inactive.weak_bg_fill = p.surface;
        widgets.hovered.weak_bg_fill = p.hover;
        widgets.active.weak_bg_fill = p.selected;
    });
}

fn icon_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("phosphor".into()))
}

pub(crate) fn symbol(glyph: &str, size: f32, color: Color32) -> RichText {
    RichText::new(glyph).font(icon_font(size)).color(color)
}

fn label(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).size(size).color(color)
}

fn strong(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    label(text, size, color).variation("wght", 620.0)
}

fn primary(p: &Palette, text: impl Into<String>) -> Button<'static> {
    Button::new(strong(text, 14.0, p.paper))
        .fill(p.accent)
        .corner_radius(7)
        .min_size(vec2(104.0, 34.0))
}

fn tool(ui: &mut Ui, glyph: &str, tip: impl Into<String>) -> Response {
    let p = colors(ui);
    ui.add(
        Button::new(symbol(glyph, 18.0, p.secondary))
            .min_size(vec2(26.0, 30.0))
            .frame_when_inactive(false),
    )
    .on_hover_text(tip.into())
}

fn location_menu(
    response: &Response,
    path: Option<&Path>,
    folder: bool,
    open: Option<usize>,
    action: &mut Option<Action>,
) {
    response.context_menu(|ui| {
        let p = colors(ui);
        ui.set_min_width(158.0);
        if !folder
            && let Some(path) = path
            && ui
                .button((symbol(icon::PENCIL_SIMPLE, 17.0, p.secondary), "Rename"))
                .clicked()
        {
            *action = Some(Action::StartRename(Some(path.to_owned())));
            ui.close();
        }
        #[cfg(target_os = "macos")]
        if ui
            .button((
                symbol(icon::FOLDER_OPEN, 17.0, p.secondary),
                "Show in Finder",
            ))
            .clicked()
        {
            *action = Some(Action::Reveal(path.map(Path::to_owned)));
            ui.close();
        }
        if ui
            .button((symbol(icon::COPY, 17.0, p.secondary), "Copy Path"))
            .clicked()
        {
            *action = Some(Action::CopyPath(path.map(Path::to_owned)));
            ui.close();
        }
        if let Some(index) = open
            && ui
                .button((symbol(icon::X, 17.0, p.secondary), "Close note"))
                .clicked()
        {
            *action = Some(Action::Close(index));
            ui.close();
        }
    });
}

fn row(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_height(height);
            add(ui);
        },
    );
}

fn color_menu(ui: &mut Ui, action: &mut Option<Action>) {
    let p = colors(ui);
    let button = tool(ui, icon::TEXT_A_UNDERLINE, "Text color and highlight");
    egui::Popup::menu(&button).show(|ui| {
        egui::Grid::new("color choices")
            .spacing(vec2(8.0, 2.0))
            .show(ui, |ui| {
                ui.label(strong("Text", 12.0, p.muted));
                ui.label(strong("Highlight", 12.0, p.muted));
                ui.end_row();
                for index in std::iter::once(None).chain((0..COLOR_NAMES.len()).map(Some)) {
                    let choice = index.map(|i| COLOR_NAMES[i]);
                    let name = choice.unwrap_or("default");
                    let ink = index.map_or(p.ink, |i| p.colors[i]);
                    let bg = index.map_or(p.paper, |i| p.highlight(i));
                    let text =
                        Button::new((symbol(icon::TEXT_AA, 16.0, ink), label(name, 14.0, p.ink)))
                            .frame_when_inactive(false);
                    let highlight = Button::new(label(name, 14.0, p.ink))
                        .fill(bg)
                        .min_size(vec2(82.0, 24.0));
                    for (button, op) in [
                        (text, Format::Color(choice)),
                        (highlight, Format::Highlight(choice)),
                    ] {
                        if ui.add(button).clicked() {
                            *action = Some(Action::Format(op));
                            ui.close();
                        }
                    }
                    ui.end_row();
                }
            });
    });
}

fn table_menu(ui: &mut Ui, action: &mut Option<Action>) {
    let button = tool(ui, icon::TABLE, "Insert table");
    egui::Popup::menu(&button).show(|ui| {
        let p = colors(ui);
        ui.label(strong("Insert table", 14.0, p.ink));
        let cell = vec2(28.0, 24.0);
        let (grid, response) = ui.allocate_exact_size(cell * vec2(6.0, 8.0), egui::Sense::click());
        // Live flattens single-column tables. Start with a header and
        // at least one editable body row.
        let (columns, rows) = response.hover_pos().map_or((3, 3), |pos| {
            let hit = (pos - grid.min) / cell;
            (
                (hit.x as usize + 1).clamp(2, 6),
                (hit.y as usize + 1).clamp(2, 8),
            )
        });
        for row in 0..8 {
            for col in 0..6 {
                let origin = grid.min + cell * vec2(col as f32, row as f32);
                let rect = egui::Rect::from_min_size(origin, cell).shrink(2.0);
                let (fill, stroke) = if col < columns && row < rows {
                    (if row == 0 { p.accent } else { p.selected }, p.accent)
                } else {
                    (p.surface, p.border)
                };
                ui.painter().rect(
                    rect,
                    3,
                    fill,
                    Stroke::new(1.0, stroke),
                    egui::StrokeKind::Inside,
                );
            }
        }
        let size = format!("{columns} columns × {rows} rows");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &size));
        ui.label(strong(size, 13.0, p.accent));
        ui.label(label("Includes a header row", 12.0, p.muted));
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            *action = Some(Action::Format(Format::Table { columns, rows }));
            ui.close();
        }
    });
}

pub fn toolbar(ui: &mut Ui, tab: Option<&Tab>, collapsed: bool, action: &mut Option<Action>) {
    let p = colors(ui);
    Panel::top("format tools")
        .exact_size(49.0)
        .frame(
            Frame::NONE
                .fill(p.paper)
                .inner_margin(Margin::symmetric(16, 0)),
        )
        .show(ui, |ui| {
            row(ui, 49.0, |ui| {
                let narrow = ui.available_width() < 490.0;
                ui.spacing_mut().item_spacing.x = if narrow { 0.0 } else { 2.0 };
                if narrow {
                    ui.spacing_mut().button_padding.x = 3.0;
                }
                if collapsed && tool(ui, icon::SIDEBAR_SIMPLE, "Show sidebar").clicked() {
                    *action = Some(Action::Sidebar);
                }
                let Some(tab) = tab else { return };
                for (glyph, hint, op) in [
                    (icon::TEXT_B, format!("Bold  {CMD}B"), Format::Bold),
                    (icon::TEXT_ITALIC, format!("Italic  {CMD}I"), Format::Italic),
                    (
                        icon::TEXT_UNDERLINE,
                        format!("Underline  {CMD}U"),
                        Format::Underline,
                    ),
                    (
                        icon::TEXT_STRIKETHROUGH,
                        "Strikethrough".into(),
                        Format::Strike,
                    ),
                    (icon::CODE, "Inline code".into(), Format::Code),
                    (icon::CODE_BLOCK, "Code block".into(), Format::CodeBlock),
                    (
                        icon::LINK,
                        format!("Link to a note or website  {CMD}K"),
                        Format::Link,
                    ),
                ] {
                    if tool(ui, glyph, hint).clicked() {
                        *action = Some(Action::Format(op));
                    }
                }
                if tool(ui, icon::IMAGE, "Insert image").clicked() {
                    *action = Some(Action::InsertImage);
                }
                table_menu(ui, action);
                color_menu(ui, action);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (glyph, state, color) = if tab.save_error.is_some() {
                        (icon::WARNING_CIRCLE, "Save failed", p.colors[3])
                    } else if tab.dirty() {
                        (icon::CIRCLE_DASHED, "Unsaved changes", p.muted)
                    } else {
                        (icon::CHECK_CIRCLE, "Saved locally", p.colors[1])
                    };
                    let count = if tab.words == 1 {
                        "1 word".into()
                    } else {
                        format!("{} words", tab.words)
                    };
                    if ui
                        .add(
                            Button::new(symbol(glyph, 17.0, color))
                                .min_size(vec2(27.0, 30.0))
                                .frame_when_inactive(false),
                        )
                        .on_hover_text(format!("{state} · {count} · Save now  {CMD}S"))
                        .clicked()
                    {
                        *action = Some(Action::Save);
                    }
                    // Reserve space for the view switch even with a wide
                    // sidebar and a long word count.
                    let gap = if narrow { 5.0 } else { 12.0 };
                    let count =
                        ui.painter()
                            .layout_no_wrap(count, FontId::proportional(12.0), p.muted);
                    if ui.available_width() >= count.size().x + gap + 36.0 {
                        ui.label(count);
                        ui.add_space(gap);
                    }
                    if ui.available_width() < 72.0 {
                        let (glyph, title) = if tab.source {
                            (icon::BOOK_OPEN, "Live")
                        } else {
                            (icon::CODE_SIMPLE, "Source")
                        };
                        if tool(ui, glyph, format!("Switch to {title}  {CMD}E")).clicked() {
                            *action = Some(Action::Source);
                        }
                        return;
                    }
                    let compact = ui.available_width() < 159.0;
                    for (source, glyph, name) in [
                        (true, icon::CODE_SIMPLE, "Source"),
                        (false, icon::BOOK_OPEN, "Live"),
                    ] {
                        let selected = tab.source == source;
                        let color = if selected { p.accent } else { p.muted };
                        let mut button = if compact {
                            Button::new(symbol(glyph, 17.0, color)).min_size(vec2(32.0, 30.0))
                        } else {
                            Button::new((symbol(glyph, 15.0, color), strong(name, 13.0, color)))
                                .min_size(vec2(66.0, 30.0))
                        }
                        .frame_when_inactive(false);
                        if selected {
                            button = button.fill(p.selected).frame_when_inactive(true);
                        }
                        if ui
                            .add(button)
                            .on_hover_text(format!("{name} view"))
                            .clicked()
                            && !selected
                        {
                            *action = Some(Action::Source);
                        }
                    }
                });
            });
        });
}

pub fn notice(ui: &mut Ui, message: &str, conflict: bool, action: &mut Option<Action>) {
    let p = colors(ui);
    Panel::top("notice")
        .frame(Frame::NONE.fill(p.notice_bg).inner_margin(12))
        .show(ui, |ui| {
            ui.label(label(message, 14.0, p.notice));
            ui.horizontal(|ui| {
                if conflict {
                    if ui.button("Save a copy").clicked() {
                        *action = Some(Action::Prompt(Prompt::SaveCopy));
                    }
                    if ui.button("Reload from disk").clicked() {
                        *action = Some(Action::Prompt(Prompt::Reload));
                    }
                    if ui.button("Retry").clicked() {
                        *action = Some(Action::Save);
                    }
                } else if ui.button("Dismiss").clicked() {
                    *action = Some(Action::Dismiss);
                }
            });
        });
}

pub fn document(
    ui: &mut Ui,
    ws: Option<&mut Workspace>,
    editor: &mut Editor,
    action: &mut Option<Action>,
) {
    let p = colors(ui);
    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(p.paper))
        .show(ui, |ui| {
            let connected = ws.is_some();
            if let Some(ws) = ws
                && let Some(tab) = ws.tabs.get_mut(ws.active)
            {
                ScrollArea::vertical()
                    .id_salt(("scroll", tab.id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let margin = ((ui.available_width() - 710.0) / 2.0).max(26.0);
                        let rect = ui.available_rect_before_wrap().shrink2(vec2(margin, 0.0));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            Frame::NONE
                                .inner_margin(Margin::symmetric(0, 33))
                                .show(ui, |ui| {
                                    if let Some(link) = editor.show(ui, tab, &ws.vault) {
                                        *action = Some(Action::Follow(link));
                                    }
                                });
                        });
                    });
            } else {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.3);
                    ui.label(symbol(icon::NOTE_PENCIL, 44.0, p.accent));
                    ui.label(strong(
                        if connected {
                            "Ready to write"
                        } else {
                            "Open a folder"
                        },
                        25.0,
                        p.ink,
                    ));
                    ui.label(label(
                        if connected {
                            "Choose a note from the sidebar or create one."
                        } else {
                            "Choose a folder for your Markdown notes."
                        },
                        14.0,
                        p.muted,
                    ));
                    ui.add_space(12.0);
                    if connected && ui.add(primary(p, "New note")).clicked() {
                        *action = Some(Action::Prompt(Prompt::New));
                    }
                    if ui.button("Open folder").clicked() {
                        *action = Some(Action::PickVault);
                    }
                });
            }
        });
}

pub struct Dialog {
    pub kind: Prompt,
    pub target: Option<u64>,
    pub name: String,
    pub error: Option<String>,
    focus: bool,
}

impl Dialog {
    pub fn new(kind: Prompt, target: Option<u64>) -> Self {
        Self {
            kind,
            target,
            name: String::new(),
            error: None,
            focus: true,
        }
    }

    pub fn show(&mut self, ctx: &Context) -> Option<bool> {
        let (heading, submit) = match self.kind {
            Prompt::New => ("New note", "Create note"),
            Prompt::SaveCopy => ("Save a copy", "Save copy"),
            Prompt::Reload => ("Reload this note?", "Reload"),
        };
        let mut answer = None;
        let modal = egui::Modal::new(Id::unique("note dialog"))
            .frame(
                Frame::popup(&ctx.global_style())
                    .inner_margin(22)
                    .corner_radius(14),
            )
            .show(ctx, |ui| {
                let p = colors(ui);
                ui.set_width(338.0);
                ui.label(strong(heading, 21.0, p.ink));
                ui.add_space(6.0);
                if self.kind == Prompt::Reload {
                    ui.label("This discards unsaved edits and reopens the file from disk.");
                } else {
                    let id = ui.make_persistent_id("note name");
                    let focus = std::mem::take(&mut self.focus);
                    if focus {
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                    let input = ui.add(
                        TextEdit::singleline(&mut self.name)
                            .id(id)
                            .hint_text("File name")
                            .desired_width(f32::INFINITY)
                            .frame(
                                Frame::NONE
                                    .fill(p.surface)
                                    .inner_margin(10)
                                    .stroke(Stroke::new(1.0, p.border))
                                    .corner_radius(6),
                            ),
                    );
                    if (focus || input.lost_focus())
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        answer = Some(true);
                    } else if focus {
                        // A modal's initial sizing pass can surrender focus
                        // after processing the first batch of input.
                        input.request_focus();
                    }
                    ui.label(label(
                        "Use a slash for folders, like Projects/Ideas.",
                        13.0,
                        p.muted,
                    ));
                }
                if let Some(message) = &self.error {
                    ui.colored_label(p.colors[3], message);
                }
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            self.kind == Prompt::Reload || !self.name.trim().is_empty(),
                            primary(p, submit),
                        )
                        .clicked()
                    {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
        answer.or_else(|| modal.should_close().then_some(false))
    }
}
