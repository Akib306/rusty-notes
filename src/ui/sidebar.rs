use super::*;
use egui::{FontId, Sense, pos2};

#[derive(Default)]
pub struct Sidebar {
    query: String,
    matches: Vec<usize>,
    pub focus: bool,
}

impl Sidebar {
    pub fn clear(&mut self) {
        self.query.clear();
        self.matches.clear();
    }

    pub fn refilter(&mut self, ws: &Workspace) {
        self.matches.clear();
        let needle = self.query.to_lowercase();
        if !needle.is_empty() {
            self.matches
                .extend(ws.vault.files.iter().enumerate().filter_map(|(idx, path)| {
                    path.to_string_lossy()
                        .to_lowercase()
                        .contains(&needle)
                        .then_some(idx)
                }));
        }
    }

    pub fn show(&mut self, ui: &mut Ui, ws: Option<&Workspace>, action: &mut Option<Action>) {
        Panel::left("vault")
            .resizable(true)
            .default_size(244.0)
            .size_range(205.0..=300.0)
            .frame(
                Frame::NONE
                    .fill(SURFACE)
                    .inner_margin(Margin::symmetric(15, 12)),
            )
            .show(ui, |ui| {
                row(ui, 40.0, |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                    ui.painter().rect_filled(rect, 9.0, ACCENT);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        icon::NOTEBOOK,
                        icon_font(21.0),
                        PAPER,
                    );
                    ui.add_space(1.0);
                    ui.label(strong("Rusty Notes", 16.0, INK));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if tool(ui, icon::SIDEBAR_SIMPLE, "Hide sidebar").clicked() {
                            *action = Some(Action::Sidebar);
                        }
                    });
                });
                ui.add_space(10.0);
                if let Some(ws) = ws {
                    if ui
                        .add_sized([ui.available_width(), 36.0], primary("＋  New note"))
                        .on_hover_text(format!("Create a note  {CMD}N"))
                        .clicked()
                    {
                        *action = Some(Action::Prompt(Prompt::New));
                    }
                    ui.add_space(3.0);
                    let search = ui.add(
                        TextEdit::singleline(&mut self.query)
                            .hint_text("Find a note")
                            .prefix(symbol(icon::MAGNIFYING_GLASS, 16.0, MUTED))
                            .frame(
                                Frame::NONE
                                    .fill(PAPER)
                                    .inner_margin(Margin::symmetric(9, 8))
                                    .stroke(Stroke::new(1.0, BORDER))
                                    .corner_radius(7),
                            )
                            .desired_width(f32::INFINITY),
                    );
                    if std::mem::take(&mut self.focus) {
                        search.request_focus();
                    }
                    if search.changed() {
                        self.refilter(ws);
                    }
                    if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let index = if self.query.is_empty() {
                            Some(0)
                        } else {
                            self.matches.first().copied()
                        };
                        if let Some(path) = index.and_then(|i| ws.vault.files.get(i)) {
                            *action = Some(Action::Open(path.clone()));
                        }
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.clear();
                    }
                    ui.add_space(10.0);
                    row(ui, 29.0, |ui| {
                        let name = ws
                            .vault
                            .root
                            .file_name()
                            .unwrap_or(ws.vault.root.as_os_str())
                            .to_string_lossy();
                        ui.label(symbol(icon::FOLDER_OPEN, 16.0, GRAY));
                        ui.add_sized(
                            [ui.available_width() - 39.0, 26.0],
                            egui::Label::new(strong(name, 13.0, GRAY))
                                .halign(Align::LEFT)
                                .truncate(),
                        )
                        .on_hover_text(ws.vault.root.to_string_lossy());
                        if tool(
                            ui,
                            icon::ARROW_CLOCKWISE,
                            format!("Refresh file list  {CMD}R"),
                        )
                        .clicked()
                        {
                            *action = Some(Action::Refresh);
                        }
                    });

                    let count = if self.query.is_empty() {
                        ws.vault.files.len()
                    } else {
                        self.matches.len()
                    };
                    let height = (ui.available_height() - 55.0).max(0.0);
                    ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
                        ui.set_min_height(height);
                        if count == 0 {
                            ui.label(label(
                                if self.query.is_empty() {
                                    "No Markdown files yet"
                                } else {
                                    "No matching notes"
                                },
                                13.0,
                                MUTED,
                            ));
                        } else {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show_rows(ui, 34.0, count, |ui, rows| {
                                    for idx in rows {
                                        let path = &ws.vault.files[if self.query.is_empty() {
                                            idx
                                        } else {
                                            self.matches[idx]
                                        }];
                                        let active =
                                            ws.current().is_some_and(|tab| tab.note.path == *path);
                                        let color = if active { ACCENT } else { GRAY };
                                        let (rect, response) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 34.0),
                                            Sense::click(),
                                        );
                                        if active || response.hovered() {
                                            ui.painter().rect_filled(
                                                rect,
                                                7,
                                                if active { SELECTED } else { BORDER },
                                            );
                                        }
                                        let painter = ui
                                            .painter()
                                            .with_clip_rect(rect.intersect(ui.clip_rect()));
                                        painter.text(
                                            pos2(rect.left() + 17.0, rect.center().y),
                                            egui::Align2::CENTER_CENTER,
                                            icon::FILE_TEXT,
                                            icon_font(16.0),
                                            if active { ACCENT } else { MUTED },
                                        );
                                        let name = path.with_extension("");
                                        painter.text(
                                            pos2(rect.left() + 34.0, rect.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            name.to_string_lossy(),
                                            FontId::proportional(14.0),
                                            color,
                                        );
                                        if response.on_hover_text(path.to_string_lossy()).clicked()
                                        {
                                            *action = Some(Action::Open(path.clone()));
                                        }
                                    }
                                });
                        }
                    });
                }
                ui.separator();
                if ui
                    .add(
                        Button::new((
                            symbol(icon::FOLDER_PLUS, 18.0, GRAY),
                            strong("Open vault", 14.0, GRAY),
                        ))
                        .frame_when_inactive(false)
                        .min_size(vec2(118.0, 32.0)),
                    )
                    .on_hover_text(format!("Choose a folder  {CMD}O"))
                    .clicked()
                {
                    *action = Some(Action::PickVault);
                }
            });
    }
}
