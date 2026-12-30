use super::*;
use egui::{
    Align2, FontId, Sense, pos2,
    text::{LayoutJob, TextWrapping},
};
use std::{collections::HashSet, path::PathBuf};

#[derive(Debug, PartialEq)]
enum Row {
    Folder(PathBuf),
    Note(usize),
    Separate(usize),
    Empty,
}

impl Row {
    fn open(&self, ws: &Workspace) -> Option<Action> {
        match self {
            Self::Note(i) => Some(Action::Open(ws.vault.files[*i].clone())),
            Self::Separate(i) => Some(Action::Select(*i)),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Sidebar {
    query: String,
    rows: Vec<Row>,
    collapsed: HashSet<PathBuf>,
    scroll_to_active: bool,
    scroll_y: f32,
    pub focus: bool,
}

impl Sidebar {
    pub fn reveal(&mut self, ws: &Workspace) {
        self.query.clear();
        if let Some(tab) = ws.current().filter(|t| t.external.is_none()) {
            for dir in tab.note.path.ancestors().skip(1) {
                self.collapsed.remove(dir);
            }
        }
        self.rebuild(ws);
        self.scroll_to_active = true;
    }

    // Vault paths are sorted by component. Emit a folder just once, when we
    // enter its subtree, and keep the resulting rows virtualized while scrolling.
    pub fn rebuild(&mut self, ws: &Workspace) {
        self.rows.clear();
        let query = self.query.to_lowercase();
        let matches = |path: &Path| {
            query.is_empty() || path.to_string_lossy().to_lowercase().contains(&query)
        };
        for (i, tab) in ws.tabs.iter().enumerate() {
            if (tab.external.is_some() || ws.vault.files.binary_search(&tab.note.path).is_err())
                && matches(&tab.key())
            {
                self.rows.push(Row::Separate(i));
            }
        }
        let root = PathBuf::new();
        let folded = |path: &Path| query.is_empty() && self.collapsed.contains(path);
        self.rows.push(Row::Folder(root.clone()));
        if folded(&root) {
            return;
        }
        let mut previous = Path::new("");
        'files: for (i, path) in ws.vault.files.iter().enumerate() {
            if !matches(path) {
                continue;
            }
            let parent = path.parent().unwrap_or(Path::new(""));
            let mut dir = PathBuf::new();
            for part in parent.components() {
                dir.push(part);
                if !previous.starts_with(&dir) {
                    self.rows.push(Row::Folder(dir.clone()));
                }
                if folded(&dir) {
                    previous = parent;
                    continue 'files;
                }
            }
            previous = parent;
            self.rows.push(Row::Note(i));
        }
        if self.rows.len() == 1 {
            self.rows.push(Row::Empty);
        }
    }

    fn tree(&mut self, ui: &mut Ui, ws: &Workspace, action: &mut Option<Action>) {
        let mut toggle = None;
        let mut scroll = ScrollArea::vertical()
            .id_salt(("note tree", self.query.is_empty()))
            .auto_shrink([false, false]);
        let stride = 32.0 + ui.spacing().item_spacing.y;
        if std::mem::take(&mut self.scroll_to_active)
            && let Some(tab) = ws.current()
            && let Some(index) = self.rows.iter().position(|r| match r {
                Row::Note(i) => tab.external.is_none() && ws.vault.files[*i] == tab.note.path,
                Row::Separate(i) => *i == ws.active,
                _ => false,
            })
        {
            let top = index as f32 * stride;
            let height = ui.available_height();
            if top < self.scroll_y || top + stride > self.scroll_y + height {
                scroll = scroll.vertical_scroll_offset((top - height * 0.5).max(0.0));
            }
        }
        let result = scroll.show_rows(ui, 32.0, self.rows.len(), |ui, rows| {
            for index in rows {
                if let Some(path) = self.show_row(ui, ws, &self.rows[index], action) {
                    toggle = Some(path);
                }
            }
        });
        if self.query.is_empty() {
            self.scroll_y = result.state.clamped_offset().y;
        }
        if let Some(path) = toggle {
            self.query.clear();
            if !self.collapsed.remove(&path) {
                self.collapsed.insert(path);
            }
            self.rebuild(ws);
            ui.ctx().request_repaint();
        }
    }

    fn show_row(
        &self,
        ui: &mut Ui,
        ws: &Workspace,
        row: &Row,
        action: &mut Option<Action>,
    ) -> Option<PathBuf> {
        let p = colors(ui);
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 32.0));
        let (path, open) = match row {
            Row::Folder(dir) => (dir.as_path().into(), None),
            Row::Separate(i) => (ws.tabs[*i].key(), Some(*i)),
            Row::Note(i) => {
                let path = &ws.vault.files[*i];
                (
                    path.as_path().into(),
                    ws.tabs
                        .iter()
                        .position(|t| t.external.is_none() && t.note.path == *path),
                )
            }
            Row::Empty => {
                let text = if self.query.is_empty() {
                    "No Markdown files yet"
                } else {
                    "No matching notes"
                };
                ui.painter().text(
                    rect.left_center() + vec2(12.0, 0.0),
                    Align2::LEFT_CENTER,
                    text,
                    FontId::proportional(13.0),
                    p.muted,
                );
                return None;
            }
        };
        let root = path.as_os_str().is_empty();
        let folder = matches!(row, Row::Folder(_));
        let outside = matches!(row, Row::Separate(_));
        let active = open == Some(ws.active);
        let depth = if outside {
            0
        } else {
            path.components().count()
        };
        let indent = (depth as f32 * 16.0).min((rect.width() - 118.0).max(0.0));
        let mut hit = rect;
        if root {
            hit.max.x -= 33.0;
        }
        let response = ui.interact(
            hit,
            ui.make_persistent_id(("tree entry", &path)),
            Sense::click(),
        );
        let hover = ui.rect_contains_pointer(hit);
        if active || hover || response.has_focus() || response.context_menu_opened() {
            ui.painter()
                .rect_filled(hit, 6, if active { p.selected } else { p.hover });
        }
        let mut x = rect.left() + 13.0 + indent;
        let y = rect.center().y;
        let color = if active { p.accent } else { p.secondary };
        let folded = self.query.is_empty() && self.collapsed.contains(path.as_ref());
        if folder {
            let chevron = if folded {
                icon::CARET_RIGHT
            } else {
                icon::CARET_DOWN
            };
            ui.painter().text(
                pos2(x, y),
                Align2::CENTER_CENTER,
                chevron,
                icon_font(12.0),
                p.muted,
            );
        }
        if !outside {
            x += 16.0;
        }
        let (glyph, tint) = match open.map(|i| &ws.tabs[i]) {
            Some(t) if t.save_error.is_some() => (icon::WARNING_CIRCLE, p.colors[3]),
            Some(t) if t.dirty() => (icon::CIRCLE_DASHED, p.accent),
            _ if folder => (
                if folded {
                    icon::FOLDER
                } else {
                    icon::FOLDER_OPEN
                },
                p.muted,
            ),
            _ if outside => (icon::ARROW_SQUARE_OUT, color),
            _ => (icon::FILE_TEXT, if active { p.accent } else { p.muted }),
        };
        ui.painter().text(
            pos2(x, y),
            Align2::CENTER_CENTER,
            glyph,
            icon_font(16.0),
            tint,
        );
        x += 15.0;
        let full = if root {
            ws.vault.root.as_path()
        } else {
            path.as_ref()
        };
        let name = if folder {
            full.file_name()
                .unwrap_or(full.as_os_str())
                .to_string_lossy()
        } else {
            title(full)
        };
        let close = open.filter(|_| hover);
        let available = hit.right() - x - if close.is_some() { 29.0 } else { 6.0 };
        let mut job =
            LayoutJob::simple_singleline(name.into_owned(), FontId::proportional(14.0), color);
        job.wrap = TextWrapping::truncate_at_width(available.max(1.0));
        if folder || active {
            job.sections[0].format.coords.push("wght", 600.0);
        }
        let galley = ui.painter().layout_job(job);
        ui.painter()
            .galley(pos2(x, y - galley.size().y / 2.0), galley, color);
        let response = response.on_hover_text(full.to_string_lossy());
        if root || !folder {
            location_menu(&response, (!root).then_some(full), open, action);
        }
        if response.clicked() {
            if folder {
                return Some(path.into_owned());
            }
            *action = row.open(ws);
        }
        let control = egui::Rect::from_center_size(pos2(rect.right() - 15.0, y), vec2(28.0, 28.0));
        if root {
            let button = Button::new(symbol(icon::ARROW_CLOCKWISE, 17.0, p.secondary))
                .frame_when_inactive(false);
            if ui
                .place(control, button)
                .on_hover_text(format!("Refresh file list  {CMD}R"))
                .clicked()
            {
                *action = Some(Action::Refresh);
            }
        } else if let Some(i) = open {
            let button = Button::new(symbol(icon::X, 13.0, p.muted)).frame_when_inactive(false);
            if response.middle_clicked()
                || (hover
                    && ui
                        .place(control, button)
                        .on_hover_text("Close note")
                        .clicked())
            {
                *action = Some(Action::Close(i));
            }
        }
        None
    }

    pub fn show(&mut self, ui: &mut Ui, ws: Option<&Workspace>, action: &mut Option<Action>) {
        let p = colors(ui);
        Panel::left("vault")
            .resizable(true)
            .default_size(244.0)
            .size_range(205.0..=300.0)
            .frame(
                Frame::NONE
                    .fill(p.surface)
                    .inner_margin(Margin::symmetric(15, 8)),
            )
            .show(ui, |ui| {
                row(ui, 30.0, |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                    ui.painter().rect_filled(rect, 9.0, p.accent);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        icon::NOTEBOOK,
                        icon_font(21.0),
                        p.paper,
                    );
                    ui.add_space(1.0);
                    ui.label(strong("Rusty Notes", 16.0, p.ink));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if tool(ui, icon::SIDEBAR_SIMPLE, "Hide sidebar").clicked() {
                            *action = Some(Action::Sidebar);
                        }
                    });
                });
                ui.add_space(8.0);
                if let Some(ws) = ws {
                    if self.rows.is_empty() {
                        self.reveal(ws);
                    }
                    row(ui, 36.0, |ui| {
                        if ui
                            .add_sized(
                                [ui.available_width() - 42.0, 36.0],
                                Button::new((
                                    symbol(icon::PLUS, 16.0, p.paper),
                                    strong("New note", 14.0, p.paper),
                                ))
                                .fill(p.accent)
                                .corner_radius(7),
                            )
                            .on_hover_text(format!("Create a note  {CMD}N"))
                            .clicked()
                        {
                            *action = Some(Action::Prompt(Prompt::New));
                        }
                        if ui
                            .add_sized(
                                [36.0, 36.0],
                                Button::new(symbol(icon::FILE_ARROW_UP, 19.0, p.secondary))
                                    .fill(p.paper)
                                    .stroke(Stroke::new(1.0, p.border))
                                    .corner_radius(7),
                            )
                            .on_hover_text(format!("Open Markdown file  ⇧{CMD}O"))
                            .clicked()
                        {
                            *action = Some(Action::PickFile);
                        }
                    });
                    ui.add_space(3.0);
                    let search = ui.add(
                        TextEdit::singleline(&mut self.query)
                            .hint_text("Find a note")
                            .prefix(symbol(icon::MAGNIFYING_GLASS, 16.0, p.muted))
                            .frame(
                                Frame::NONE
                                    .fill(p.paper)
                                    .inner_margin(Margin::symmetric(9, 8))
                                    .stroke(Stroke::new(1.0, p.border))
                                    .corner_radius(7),
                            )
                            .desired_width(f32::INFINITY),
                    );
                    if std::mem::take(&mut self.focus) {
                        search.request_focus();
                    }
                    if search.changed() {
                        self.rebuild(ws);
                    }
                    if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        *action = self.rows.iter().find_map(|row| row.open(ws));
                    }
                    if !self.query.is_empty() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.reveal(ws);
                    }
                    ui.add_space(8.0);
                    let height = (ui.available_height() - 55.0).max(0.0);
                    ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
                        ui.set_height(height);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        self.tree(ui, ws, action);
                    });
                }
                ui.separator();
                row(ui, 34.0, |ui| {
                    if ui
                        .add(
                            Button::new((
                                symbol(icon::FOLDER_PLUS, 18.0, p.secondary),
                                strong("Open vault", 14.0, p.secondary),
                            ))
                            .frame_when_inactive(false)
                            .min_size(vec2(118.0, 32.0)),
                        )
                        .on_hover_text(format!("Choose a folder  {CMD}O"))
                        .clicked()
                    {
                        *action = Some(Action::PickVault);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        use egui::ThemePreference::{Dark, Light, System};
                        let current = ui.ctx().options(|o| o.theme_preference);
                        let glyph = match current {
                            System => icon::MONITOR,
                            Light => icon::SUN,
                            Dark => icon::MOON,
                        };
                        let button = tool(ui, glyph, format!("Appearance · {}", current.name()));
                        egui::Popup::menu(&button).show(|ui| {
                            ui.set_min_width(144.0);
                            for (value, title) in
                                [(System, "Use system"), (Light, "Light"), (Dark, "Dark")]
                            {
                                if ui.selectable_label(current == value, title).clicked() {
                                    *action = Some(Action::Appearance(value));
                                    ui.close();
                                }
                            }
                        });
                    });
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsing_and_searching_preserve_the_hierarchy_and_separate_files() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let file = other.path().join("One.md");
        std::fs::write(&file, "Other").unwrap();
        let mut ws = crate::session::open(root.path()).unwrap();
        for name in ["A/B/One", "A/B/Two", "A/Three", "Four"] {
            ws.create(name, false).unwrap();
        }
        ws.open_file(&file).unwrap();
        let mut sidebar = Sidebar::default();
        sidebar.rebuild(&ws);
        use Row::{Folder, Note, Separate};
        let root = || Folder(PathBuf::new());
        let a = || Folder("A".into());
        let b = || Folder("A/B".into());
        assert_eq!(
            sidebar.rows,
            [
                Separate(4),
                root(),
                a(),
                b(),
                Note(0),
                Note(1),
                Note(2),
                Note(3)
            ]
        );
        sidebar.collapsed.insert("A/B".into());
        sidebar.rebuild(&ws);
        assert_eq!(
            sidebar.rows,
            [Separate(4), root(), a(), b(), Note(2), Note(3)]
        );
        sidebar.collapsed.insert(PathBuf::new());
        sidebar.rebuild(&ws);
        assert_eq!(sidebar.rows, [Separate(4), root()]);
        sidebar.query = "TWO".into();
        sidebar.rebuild(&ws);
        assert_eq!(sidebar.rows, [root(), a(), b(), Note(1)]);
        ws.open(Path::new("A/B/Two.md")).unwrap();
        sidebar.reveal(&ws);
        assert!(sidebar.query.is_empty());
        assert!(sidebar.collapsed.is_empty());
        assert!(sidebar.rows.contains(&Note(1)));
    }
}
