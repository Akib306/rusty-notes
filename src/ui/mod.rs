mod sidebar;

use eframe::egui::{
    self, Align, Button, Color32, Context, FontId, Frame, Id, Layout, Margin, Panel, Response,
    RichText, ScrollArea, Stroke, TextEdit, Ui, vec2,
};
use egui_phosphor::regular as icon;
pub use sidebar::Sidebar;

use crate::{
    app::{Action, Prompt},
    editor::{Editor, Format},
    markdown::{ACCENT, COLORS, INK, MUTED},
    vault::title,
    workspace::{Tab, Workspace},
};

const PAPER: Color32 = Color32::WHITE;
const SURFACE: Color32 = Color32::from_rgb(247, 247, 250);
const SELECTED: Color32 = Color32::from_rgb(234, 231, 253);
const BORDER: Color32 = Color32::from_rgb(227, 227, 234);
const GRAY: Color32 = Color32::from_rgb(78, 81, 98);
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
    // Inter and Phosphor both include glyphs in Unicode's private use area.
    // Keep icon lookup independent of the text fallback order.
    egui_phosphor::add_font_bytes_as_family(
        &mut fonts,
        "phosphor",
        egui_phosphor::Variant::Regular.font_bytes(),
    );
    fonts.families.insert(
        egui::FontFamily::Name("phosphor".into()),
        vec!["phosphor".into()],
    );
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = vec2(6.0, 6.0);
        style.spacing.button_padding = vec2(7.0, 5.0);
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(14.0));
        let visuals = &mut style.visuals;
        visuals.panel_fill = PAPER;
        visuals.window_fill = PAPER;
        visuals.selection.bg_fill = Color32::from_rgb(215, 208, 255);
        visuals.selection.stroke = Stroke::new(1.5, ACCENT);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK);
        let widgets = &mut visuals.widgets;
        for w in [
            &mut widgets.active,
            &mut widgets.inactive,
            &mut widgets.hovered,
        ] {
            w.bg_stroke = Stroke::NONE;
            w.corner_radius = 6.into();
            w.expansion = 0.0;
            w.fg_stroke = Stroke::new(1.0, GRAY);
        }
        widgets.inactive.weak_bg_fill = SURFACE;
        widgets.hovered.weak_bg_fill = Color32::from_rgb(234, 235, 241);
        widgets.active.weak_bg_fill = SELECTED;
    });
}

fn icon_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("phosphor".into()))
}

fn symbol(glyph: &str, size: f32, color: Color32) -> RichText {
    RichText::new(glyph).font(icon_font(size)).color(color)
}

fn label(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).size(size).color(color)
}

fn strong(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    label(text, size, color).variation("wght", 620.0)
}

fn primary(text: impl Into<String>) -> Button<'static> {
    Button::new(strong(text, 14.0, PAPER))
        .fill(ACCENT)
        .corner_radius(7)
        .min_size(vec2(104.0, 34.0))
}

fn tool(ui: &mut Ui, glyph: &str, tip: impl Into<String>) -> Response {
    ui.add(
        Button::new(symbol(glyph, 18.0, GRAY))
            .min_size(vec2(30.0, 30.0))
            .frame_when_inactive(false),
    )
    .on_hover_text(tip.into())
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

pub fn tabs(ui: &mut Ui, ws: Option<&Workspace>, collapsed: bool, action: &mut Option<Action>) {
    Panel::top("tabs")
        .exact_size(46.0)
        .frame(
            Frame::NONE
                .fill(SURFACE)
                .inner_margin(Margin::symmetric(12, 0)),
        )
        .show(ui, |ui| {
            row(ui, 46.0, |ui| {
                if collapsed && tool(ui, icon::SIDEBAR_SIMPLE, "Show sidebar").clicked() {
                    *action = Some(Action::Sidebar);
                }
                let Some(ws) = ws else {
                    return;
                };
                ScrollArea::horizontal()
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            for (index, tab) in ws.tabs.iter().enumerate() {
                                let active = index == ws.active;
                                let name = title(&tab.note.path);
                                let text: String = if name.chars().count() > 23 {
                                    format!("{}…", name.chars().take(22).collect::<String>())
                                } else {
                                    name.into_owned()
                                };
                                let color = if active { INK } else { GRAY };
                                let mark = if tab.save_error.is_some() {
                                    icon::WARNING_CIRCLE
                                } else if tab.dirty() {
                                    icon::CIRCLE
                                } else {
                                    icon::FILE_TEXT
                                };
                                let frame = Frame::NONE
                                    .fill(if active { PAPER } else { Color32::TRANSPARENT })
                                    .corner_radius(7)
                                    .inner_margin(Margin::symmetric(4, 1));
                                let group = frame.show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.x = 1.0;
                                    let response = ui
                                        .add(
                                            Button::new((
                                                symbol(
                                                    mark,
                                                    16.0,
                                                    if active { ACCENT } else { MUTED },
                                                ),
                                                strong(text, 13.0, color),
                                            ))
                                            .frame_when_inactive(false)
                                            .min_size(vec2(80.0, 30.0)),
                                        )
                                        .on_hover_text(tab.note.path.to_string_lossy());
                                    if response.clicked() {
                                        *action = Some(Action::Select(index));
                                    }
                                    if ui
                                        .add(
                                            Button::new(symbol(icon::X, 13.0, MUTED))
                                                .frame_when_inactive(false),
                                        )
                                        .on_hover_text("Close note")
                                        .clicked()
                                        || response.middle_clicked()
                                    {
                                        *action = Some(Action::Close(index));
                                    }
                                });
                                if active
                                    && ui.data_mut(|d| d.get_temp::<usize>(ui.scope_id()))
                                        != Some(index)
                                {
                                    group.response.scroll_to_me(None);
                                    ui.data_mut(|d| d.insert_temp(ui.scope_id(), index));
                                }
                            }
                            if tool(ui, icon::PLUS, format!("New note  {CMD}N")).clicked() {
                                *action = Some(Action::Prompt(Prompt::New));
                            }
                        });
                    });
            });
        });
}

pub fn toolbar(ui: &mut Ui, tab: &Tab, action: &mut Option<Action>) {
    Panel::top("format tools")
        .exact_size(49.0)
        .frame(
            Frame::NONE
                .fill(PAPER)
                .inner_margin(Margin::symmetric(16, 0)),
        )
        .show(ui, |ui| {
            row(ui, 49.0, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (glyph, hint, op) in [
                    (icon::TEXT_B, format!("Bold  {CMD}B"), Format::Bold),
                    (icon::TEXT_ITALIC, format!("Italic  {CMD}I"), Format::Italic),
                    (
                        icon::TEXT_STRIKETHROUGH,
                        "Strikethrough".into(),
                        Format::Strike,
                    ),
                    (icon::CODE, "Inline code".into(), Format::Code),
                    (icon::LINK, format!("Link to a note  {CMD}K"), Format::Link),
                ] {
                    if tool(ui, glyph, hint).clicked() {
                        *action = Some(Action::Format(op));
                    }
                }
                let button = tool(ui, icon::TEXT_A_UNDERLINE, "Text color");
                egui::Popup::menu(&button).show(|ui| {
                    ui.set_min_width(122.0);
                    for (name, color) in std::iter::once(("default", INK)).chain(COLORS) {
                        if ui
                            .add(
                                Button::new((
                                    symbol(icon::TEXT_AA, 17.0, color),
                                    label(name, 14.0, INK),
                                ))
                                .frame_when_inactive(false),
                            )
                            .clicked()
                        {
                            *action = Some(Action::Format(Format::Color(
                                (name != "default").then_some(name),
                            )));
                            ui.close();
                        }
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (source, glyph, name) in [
                        (true, icon::CODE_SIMPLE, "Source"),
                        (false, icon::BOOK_OPEN, "Live"),
                    ] {
                        let selected = tab.source == source;
                        let color = if selected { ACCENT } else { MUTED };
                        let mut button =
                            Button::new((symbol(glyph, 15.0, color), strong(name, 13.0, color)))
                                .min_size(vec2(66.0, 29.0))
                                .frame_when_inactive(false);
                        if selected {
                            button = button.fill(SELECTED).frame_when_inactive(true);
                        }
                        if ui
                            .add(button)
                            .on_hover_text(format!("Toggle source  {CMD}E"))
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

pub fn status(ui: &mut Ui, tab: &Tab) {
    Panel::bottom("status")
        .exact_size(34.0)
        .frame(
            Frame::NONE
                .fill(PAPER)
                .inner_margin(Margin::symmetric(20, 0)),
        )
        .show(ui, |ui| {
            row(ui, 34.0, |ui| {
                let (glyph, state, color) = if tab.save_error.is_some() {
                    (icon::WARNING_CIRCLE, "Save failed", COLORS[3].1)
                } else if tab.dirty() {
                    (icon::CIRCLE_DASHED, "Unsaved changes", MUTED)
                } else {
                    (icon::CHECK_CIRCLE, "Saved locally", COLORS[1].1)
                };
                ui.label(symbol(glyph, 15.0, color));
                ui.label(label(state, 12.0, MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let count = if tab.words == 1 {
                        "1 word".into()
                    } else {
                        format!("{} words", tab.words)
                    };
                    ui.label(label(count, 12.0, MUTED));
                    ui.label(label("·", 13.0, MUTED));
                    ui.add(
                        egui::Label::new(label(tab.note.path.to_string_lossy(), 12.0, MUTED))
                            .truncate(),
                    );
                });
            });
        });
}

pub fn notice(ui: &mut Ui, message: &str, conflict: bool, action: &mut Option<Action>) {
    Panel::top("notice")
        .frame(
            Frame::NONE
                .fill(Color32::from_rgb(255, 246, 233))
                .inner_margin(12),
        )
        .show(ui, |ui| {
            ui.label(label(message, 14.0, Color32::from_rgb(137, 65, 18)));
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
    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(PAPER))
        .show(ui, |ui| {
            let connected = ws.is_some();
            if let Some(tab) = ws.and_then(|ws| ws.tabs.get_mut(ws.active)) {
                ScrollArea::vertical()
                    .id_salt(("scroll", &tab.note.path))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let margin = ((ui.available_width() - 710.0) / 2.0).max(26.0) as i8;
                        Frame::NONE
                            .inner_margin(Margin::symmetric(margin, 39))
                            .show(ui, |ui| {
                                if let Some(link) = editor.show(ui, tab) {
                                    *action = Some(Action::Follow(link));
                                }
                            });
                    });
            } else {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.3);
                    ui.label(symbol(icon::NOTE_PENCIL, 44.0, ACCENT));
                    ui.label(strong(
                        if connected {
                            "Ready to write"
                        } else {
                            "Open a vault"
                        },
                        25.0,
                        INK,
                    ));
                    ui.label(label(
                        if connected {
                            "Choose a note from the sidebar or create one."
                        } else {
                            "Choose a folder for your Markdown notes."
                        },
                        14.0,
                        MUTED,
                    ));
                    ui.add_space(12.0);
                    if connected && ui.add(primary("New note")).clicked() {
                        *action = Some(Action::Prompt(Prompt::New));
                    }
                    if ui.button("Open vault").clicked() {
                        *action = Some(Action::PickVault);
                    }
                });
            }
        });
}

pub struct Dialog {
    pub kind: Prompt,
    pub name: String,
    pub error: Option<String>,
    focus: bool,
}

impl Dialog {
    pub fn new(kind: Prompt) -> Self {
        Self {
            kind,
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
                ui.set_width(338.0);
                ui.label(strong(heading, 21.0, INK));
                ui.add_space(6.0);
                if self.kind == Prompt::Reload {
                    ui.label("This discards unsaved edits and reopens the file from disk.");
                } else {
                    let input = ui.add(
                        TextEdit::singleline(&mut self.name)
                            .hint_text("Note name")
                            .desired_width(f32::INFINITY)
                            .frame(
                                Frame::NONE
                                    .fill(SURFACE)
                                    .inner_margin(10)
                                    .stroke(Stroke::new(1.0, BORDER))
                                    .corner_radius(6),
                            ),
                    );
                    if std::mem::take(&mut self.focus) {
                        input.request_focus();
                    }
                    if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        answer = Some(true);
                    }
                    ui.label(label(
                        "Use a slash for folders, like Projects/Ideas.",
                        13.0,
                        MUTED,
                    ));
                }
                if let Some(message) = &self.error {
                    ui.colored_label(COLORS[3].1, message);
                }
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            self.kind == Prompt::Reload || !self.name.trim().is_empty(),
                            primary(submit),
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
