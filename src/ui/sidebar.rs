use super::*;
use egui::{
    Align2, FontId, Mesh, Rect, Sense, pos2,
    text::{LayoutJob, TextWrapping},
};
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

#[derive(Debug, PartialEq)]
enum Item {
    Folder(PathBuf),
    Note(usize),
    Separate(usize),
    Empty,
}

impl Item {
    fn open(&self, ws: &Workspace) -> Option<Action> {
        match self {
            Self::Note(i) => Some(Action::Open(ws.vault.files[*i].clone())),
            Self::Separate(i) => Some(Action::Select(*i)),
            _ => None,
        }
    }
}

// Leave a final level for files even when deep folders share a column.
const FILE_DEPTH: usize = 6;

struct Row {
    item: Item,
    depth: u8,
    continues: u8,
}

// Batch the visible connectors and lay out the common file icon once per frame.
struct TreeFrame {
    lines: Mesh,
    file_icon: Arc<egui::Galley>,
    popup_open: bool,
}

impl Row {
    fn new(item: Item, depth: usize) -> Self {
        let limit = if matches!(item, Item::Folder(_)) {
            FILE_DEPTH - 1
        } else {
            FILE_DEPTH
        };
        Self {
            item,
            depth: depth.min(limit) as u8,
            continues: 0,
        }
    }

    fn guides(&self, ui: &Ui, lines: &mut Mesh, rect: Rect, children: bool, active: bool) -> f32 {
        let p = colors(ui);
        let line = p.muted.lerp_to_gamma(p.surface, 0.50);
        let step = ((rect.width() - 90.0) / FILE_DEPTH as f32)
            .floor()
            .clamp(14.0, 22.0);
        let x = rect.left() + 12.0 + step * f32::from(self.depth);
        let y = rect.center().y;
        let bottom = rect.bottom() + ui.spacing().item_spacing.y;
        if children {
            lines.add_colored_rect(
                Rect::from_min_max(pos2(x, y + 7.0), pos2(x + 1.0, bottom)),
                line,
            );
        }
        for level in 1..=self.depth {
            let branch = rect.left() + 12.0 + step * f32::from(level - 1);
            let continues = self.continues & (1 << level) != 0;
            if continues || level == self.depth {
                let end = if continues { bottom } else { y };
                lines.add_colored_rect(
                    Rect::from_min_max(pos2(branch, rect.top()), pos2(branch + 1.0, end)),
                    line,
                );
            }
            if level == self.depth {
                let end = if matches!(self.item, Item::Folder(_)) {
                    x - 8.0
                } else {
                    x + 5.0
                };
                lines.add_colored_rect(
                    Rect::from_min_max(pos2(branch, y), pos2(end, y + 1.0)),
                    if active { p.accent } else { line },
                );
            }
        }
        x + 0.5
    }
}

struct Rename {
    path: PathBuf,
    name: String,
    focus: bool,
    error: Option<String>,
}

impl Rename {
    fn show(&mut self, ui: &mut Ui, rect: egui::Rect, action: &mut Option<Action>) -> bool {
        let p = colors(ui);
        let id = ui.make_persistent_id("rename file");
        let focus = std::mem::take(&mut self.focus);
        if focus {
            let mut state = egui::text_edit::TextEditState::default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&self.name)));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
        }
        let mut field = rect.shrink2(vec2(2.0, 1.0));
        field.max.x -= 30.0;
        let border = if self.error.is_some() {
            p.colors[3]
        } else {
            p.accent
        };
        let input = ui.place(
            field,
            TextEdit::singleline(&mut self.name)
                .id(id)
                .desired_width(field.width())
                .frame(
                    Frame::NONE
                        .fill(p.paper)
                        .inner_margin(5)
                        .corner_radius(5)
                        .stroke(Stroke::new(1.0, border)),
                ),
        );
        if input.changed() {
            self.error = None;
        }
        let button_rect =
            egui::Rect::from_center_size(rect.right_center() - vec2(15.0, 0.0), vec2(28.0, 28.0));
        let confirm = ui
            .place(
                button_rect,
                Button::new(symbol(icon::CHECK, 17.0, p.accent)).frame_when_inactive(false),
            )
            .on_hover_text("Rename file  ↵");
        if confirm.clicked()
            || ((focus || input.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter)))
        {
            *action = Some(Action::CommitRename);
            return true;
        }
        if let Some(error) = &self.error {
            egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id, field).show(|ui| {
                ui.colored_label(p.colors[3], error);
            });
        }
        input.has_focus() || confirm.is_pointer_button_down_on()
    }
}

#[derive(Default)]
pub struct Sidebar {
    query: String,
    rows: Vec<Row>,
    collapsed: HashSet<PathBuf>,
    scroll_to: Option<usize>,
    rename: Option<Rename>,
    scroll_y: f32,
    pub focus: bool,
}

impl Sidebar {
    // Existing notes can be selected without regenerating the whole tree.
    pub fn reveal(&mut self, ws: &Workspace) {
        let mut rebuild = self.rows.is_empty() || !self.query.is_empty();
        self.query.clear();
        self.rename = None;
        if let Some(tab) = ws.current() {
            if let Some(folder) = &tab.external {
                rebuild |= self.collapsed.remove(&folder.root);
            } else {
                for dir in tab.note.path.ancestors().skip(1) {
                    rebuild |= self.collapsed.remove(dir);
                }
            }
        }
        if rebuild {
            self.rebuild(ws);
        }
        self.scroll_to = ws.current().and_then(|tab| {
            let item = if tab.external.is_some() {
                Item::Separate(ws.active)
            } else {
                ws.vault
                    .files
                    .binary_search(&tab.note.path)
                    .map(Item::Note)
                    .unwrap_or(Item::Separate(ws.active))
            };
            self.rows.iter().position(|row| row.item == item)
        });
    }

    // Added/removed files can change the indices stored in the rows.
    pub fn invalidate(&mut self) {
        self.rows.clear();
        self.rename = None;
    }

    pub fn start_rename(&mut self, path: PathBuf) {
        self.rename = Some(Rename {
            name: title(&path).into_owned(),
            path,
            focus: true,
            error: None,
        });
    }

    /// Return focus to the editor only after renaming the active note.
    pub fn commit_rename(&mut self, ws: &mut Workspace) -> bool {
        let Some(rename) = &mut self.rename else {
            return false;
        };
        let active = ws.current().is_some_and(|tab| tab.key() == rename.path);
        if let Err(error) = ws.rename(&rename.path, &rename.name) {
            rename.error = Some(error.to_string());
            rename.focus = true;
            return false;
        }
        self.invalidate();
        if active {
            self.reveal(ws);
        } else {
            self.rebuild(ws);
        }
        active
    }

    pub fn rebuild(&mut self, ws: &Workspace) {
        self.rows.clear();
        let query = self.query.to_lowercase();
        // Reuse one buffer for ASCII paths while typing in the search field.
        let mut scratch = String::new();
        let mut matches = |path: &Path| {
            if query.is_empty() {
                return true;
            }
            let text = path.to_string_lossy();
            if !text.is_ascii() {
                return text.to_lowercase().contains(&query);
            }
            scratch.clear();
            scratch.push_str(&text);
            scratch.make_ascii_lowercase();
            scratch.contains(&query)
        };
        let folded = |path: &Path| query.is_empty() && self.collapsed.contains(path);
        let mut outside = BTreeMap::<&Path, Vec<usize>>::new();
        for (i, tab) in ws.tabs.iter().enumerate() {
            if let Some(folder) = &tab.external {
                if query.is_empty() || matches(&tab.key()) {
                    outside.entry(&folder.root).or_default().push(i);
                }
            } else if ws.vault.files.binary_search(&tab.note.path).is_err()
                && matches(&tab.note.path)
            {
                // Keep a draft accessible even if refresh no longer finds it on disk.
                self.rows.push(Row::new(Item::Separate(i), 0));
            }
        }
        for (dir, mut tabs) in outside {
            self.rows.push(Row::new(Item::Folder(dir.to_owned()), 0));
            if !folded(dir) {
                tabs.sort_unstable_by_key(|&i| &ws.tabs[i].note.path);
                self.rows
                    .extend(tabs.into_iter().map(|i| Row::new(Item::Separate(i), 1)));
            }
        }

        let root = PathBuf::new();
        let show_root = !folded(&root);
        self.rows.push(Row::new(Item::Folder(root), 0));
        if show_root {
            // Paths are sorted by component. Siblings share both the ancestors
            // we just emitted and the result of checking for collapsed folders.
            let mut previous = Path::new("");
            let mut depth = 1;
            let mut hidden = false;
            for (i, path) in ws.vault.files.iter().enumerate() {
                if !matches(path) {
                    continue;
                }
                let parent = path.parent().unwrap_or(Path::new(""));
                if parent != previous {
                    depth = 1;
                    hidden = false;
                    let mut dir = PathBuf::new();
                    for part in parent.components() {
                        dir.push(part);
                        if !previous.starts_with(&dir) {
                            self.rows.push(Row::new(Item::Folder(dir.clone()), depth));
                        }
                        if folded(&dir) {
                            hidden = true;
                            break;
                        }
                        depth += 1;
                    }
                    previous = parent;
                }
                if !hidden {
                    self.rows.push(Row::new(Item::Note(i), depth));
                }
            }
            if self.rows.len() == 1 {
                self.rows.push(Row::new(Item::Empty, 0));
            }
        }

        // Walk backwards once. A bit at level d means another sibling at
        // that level follows. Visible rows can then draw even offscreen parents.
        let mut branches = 0_u8;
        for row in self.rows.iter_mut().rev() {
            let bit = 1_u8 << row.depth;
            branches &= bit | (bit - 1);
            row.continues = branches;
            branches |= bit;
        }
    }

    fn tree(&mut self, ui: &mut Ui, ws: &Workspace, action: &mut Option<Action>) {
        let mut toggle = None;
        let mut scroll = ScrollArea::vertical()
            .id_salt(("note tree", self.query.is_empty()))
            .auto_shrink([false, false]);
        let stride = 32.0 + ui.spacing().item_spacing.y;
        if let Some(index) = self.scroll_to.take() {
            let top = index as f32 * stride;
            let height = ui.available_height();
            if top < self.scroll_y || top + stride > self.scroll_y + height {
                // Keep the first visible folder intact when jumping to a note.
                let max = (self.rows.len() as f32 * stride - height).max(0.0);
                let target = ((top - height * 0.5).min(max) / stride).floor() * stride;
                scroll = scroll.vertical_scroll_offset(target.max(top + stride - height).max(0.0));
            }
        }
        let result = scroll.show_rows(ui, 32.0, self.rows.len(), |ui, rows| {
            let mut frame = TreeFrame {
                lines: Mesh::default(),
                file_icon: ui.painter().layout_no_wrap(
                    icon::FILE_TEXT.to_owned(),
                    icon_font(16.0),
                    Color32::PLACEHOLDER,
                ),
                popup_open: egui::Popup::is_any_open(ui.ctx()),
            };
            frame.lines.reserve_vertices(rows.len() * 12);
            frame.lines.reserve_triangles(rows.len() * 6);
            for index in rows {
                if let Some(path) = self.show_row(ui, ws, index, &mut frame, action) {
                    toggle = Some(path);
                }
            }
            if !frame.lines.is_empty() {
                ui.painter().add(frame.lines);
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
        &mut self,
        ui: &mut Ui,
        ws: &Workspace,
        index: usize,
        frame: &mut TreeFrame,
        action: &mut Option<Action>,
    ) -> Option<PathBuf> {
        let p = colors(ui);
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 32.0));
        if !ui.is_rect_visible(rect) {
            return None;
        }
        let row = &self.rows[index];
        let (path, open) = match &row.item {
            Item::Folder(dir) => (dir.as_path().into(), None),
            Item::Separate(i) => (ws.tabs[*i].key(), Some(*i)),
            Item::Note(i) => {
                let path = &ws.vault.files[*i];
                (
                    path.as_path().into(),
                    ws.tabs
                        .iter()
                        .position(|t| t.external.is_none() && t.note.path == *path),
                )
            }
            Item::Empty => {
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
        let folder = matches!(row.item, Item::Folder(_));
        let active = open == Some(ws.active);
        let children = folder
            && self
                .rows
                .get(index + 1)
                .is_some_and(|next| next.depth > row.depth);
        if let Some(rename) = &mut self.rename
            && rename.path == path
        {
            let x = row.guides(ui, &mut frame.lines, rect, false, true);
            let mut field = rect;
            field.min.x = x + 9.0;
            if !rename.show(ui, field, action) {
                self.rename = None;
            }
            return None;
        }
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
        let menu_open = frame.popup_open && response.context_menu_opened();
        if active || hover || response.has_focus() || menu_open {
            ui.painter()
                .rect_filled(hit, 6, if active { p.selected } else { p.hover });
        }
        let mut x = row.guides(ui, &mut frame.lines, rect, children, active);
        let y = rect.center().y;
        let color = if active { p.accent } else { p.secondary };
        let folded = folder && self.query.is_empty() && self.collapsed.contains(path.as_ref());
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
        x += 16.0;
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
            _ => (icon::FILE_TEXT, if active { p.accent } else { p.muted }),
        };
        if glyph == icon::FILE_TEXT {
            ui.painter().galley(
                pos2(x, y) - frame.file_icon.size() * 0.5,
                frame.file_icon.clone(),
                tint,
            );
        } else {
            ui.painter().text(
                pos2(x, y),
                Align2::CENTER_CENTER,
                glyph,
                icon_font(16.0),
                tint,
            );
        }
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
        let response = response.on_hover_ui(|ui| {
            ui.label(full.to_string_lossy());
        });
        if (root || path.is_absolute() || !folder) && (menu_open || response.secondary_clicked()) {
            location_menu(&response, (!root).then_some(full), folder, open, action);
        }
        if response.clicked() {
            if folder {
                return Some(path.into_owned());
            }
            *action = row.item.open(ws);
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
                            .on_hover_text(format!("Open file  ⇧{CMD}O"))
                            .clicked()
                        {
                            *action = Some(Action::PickFile);
                        }
                    });
                    ui.add_space(3.0);
                    let id = ui.make_persistent_id("find note");
                    let focus = std::mem::take(&mut self.focus);
                    if focus {
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                    let search = ui.add(
                        TextEdit::singleline(&mut self.query)
                            .id(id)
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
                    if search.changed() {
                        self.rebuild(ws);
                    }
                    if (focus || search.lost_focus())
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        *action = self.rows.iter().find_map(|row| row.item.open(ws));
                    }
                    if self.rename.is_none()
                        && !self.query.is_empty()
                        && ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        self.reveal(ws);
                    }
                    ui.add_space(8.0);
                    let height = (ui.available_height() - 55.0).max(0.0);
                    ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
                        ui.set_height(height);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        self.tree(ui, ws, action);
                    });
                } else {
                    ui.add_space((ui.available_height() - 49.0).max(0.0));
                }
                ui.separator();
                row(ui, 34.0, |ui| {
                    if ui
                        .add(
                            Button::new((
                                symbol(icon::FOLDER_OPEN, 18.0, p.secondary),
                                strong("Open folder", 14.0, p.secondary),
                            ))
                            .frame_when_inactive(false)
                            .min_size(vec2(0.0, 34.0)),
                        )
                        .on_hover_text(format!("Open folder  {CMD}O"))
                        .clicked()
                    {
                        *action = Some(Action::PickVault);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (glyph, tip, next) = if ui.visuals().dark_mode {
                            (
                                icon::SUN,
                                "Switch to light mode",
                                egui::ThemePreference::Light,
                            )
                        } else {
                            (
                                icon::MOON,
                                "Switch to dark mode",
                                egui::ThemePreference::Dark,
                            )
                        };
                        if tool(ui, glyph, tip).clicked() {
                            *action = Some(Action::Appearance(next));
                        }
                    });
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Keep disk I/O out of this measurement. Only the two open notes need files.
    #[test]
    #[ignore = "run with cargo test --release sidebar_timings -- --ignored --nocapture"]
    fn sidebar_timings() {
        use std::{hint::black_box, time::Instant};

        fn measure(label: &str, mut operation: impl FnMut()) {
            for _ in 0..10 {
                operation();
            }
            let mut samples = [0; 9];
            for sample in &mut samples {
                let start = Instant::now();
                for _ in 0..100 {
                    operation();
                }
                *sample = start.elapsed().as_nanos() / 100;
            }
            samples.sort_unstable();
            eprintln!("{label} (ns/op) {samples:?}");
        }

        let root = tempfile::tempdir().unwrap();
        let mut ws = crate::session::open(root.path()).unwrap();
        ws.create("Project 00/Note 00", false).unwrap();
        ws.create("Project 99/Note 99", false).unwrap();
        ws.vault.files = (0..10_000)
            .map(|i| PathBuf::from(format!("Project {:02}/Note {:02}.md", i / 100, i % 100)))
            .collect();
        let mut sidebar = Sidebar::default();
        let ctx = Context::default();
        configure(&ctx);
        let draw = |sidebar: &mut Sidebar, ws: &Workspace| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0., 0.), vec2(1120., 770.))),
                ..Default::default()
            };
            let mut frame = ctx.run_ui(input, |ui| sidebar.show(ui, Some(ws), &mut None));
            frame.textures_delta.clear();
            black_box(ctx.tessellate(frame.shapes, frame.pixels_per_point));
        };
        measure("rebuild", || sidebar.rebuild(&ws));
        measure("draw", || draw(&mut sidebar, &ws));
        measure("switch and draw", || {
            ws.active ^= 1;
            sidebar.reveal(&ws);
            draw(&mut sidebar, &ws);
        });
        sidebar.query = "note 42".into();
        measure("filter", || sidebar.rebuild(&ws));
    }

    #[test]
    fn external_groups_use_full_paths_and_only_list_open_files() {
        use std::fs;
        let tmp = tempfile::tempdir().unwrap();
        let primary = tmp.path().join("Main");
        fs::create_dir(&primary).unwrap();
        let mut ws = crate::session::open(&primary).unwrap();
        let first = tmp.path().join("A/Notes");
        let second = tmp.path().join("B/Notes");
        for dir in [&first, &second] {
            fs::create_dir_all(dir).unwrap();
            for name in ["Alpha.md", "Résumé.md", "Unopened.md"] {
                fs::write(dir.join(name), name).unwrap();
            }
        }
        ws.open_file(&first.join("Résumé.md")).unwrap();
        ws.open_file(&second.join("Alpha.md")).unwrap();
        ws.open_file(&first.join("Alpha.md")).unwrap();
        let first = first.canonicalize().unwrap();
        let second = second.canonicalize().unwrap();
        assert_eq!(ws.location(Some(&second)).unwrap(), second);
        let mut sidebar = Sidebar::default();
        sidebar.reveal(&ws);
        use Item::{Folder, Separate};
        assert!(sidebar.rows.iter().map(|r| &r.item).eq([
            &Folder(first.clone()),
            &Separate(2),
            &Separate(0),
            &Folder(second.clone()),
            &Separate(1),
            &Folder(PathBuf::new())
        ]));
        sidebar.collapsed.insert(first.clone());
        sidebar.rebuild(&ws);
        assert!(sidebar.rows.iter().map(|r| &r.item).eq([
            &Folder(first.clone()),
            &Folder(second.clone()),
            &Separate(1),
            &Folder(PathBuf::new())
        ]));
        sidebar.query = "RÉSUMÉ".into();
        sidebar.rebuild(&ws);
        assert_eq!(sidebar.rows[1].item, Separate(0));
        ws.close(1).unwrap();
        sidebar.invalidate();
        sidebar.reveal(&ws);
        assert!(
            !sidebar
                .rows
                .iter()
                .any(|r| r.item == Folder(second.clone()))
        );
        assert_eq!(sidebar.scroll_to, Some(1));
        assert_eq!(ws.current().unwrap().key(), first.join("Alpha.md"));
    }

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
        use Item::{Folder, Note, Separate};
        let outside = other.path().canonicalize().unwrap();
        let group = || Folder(outside.clone());
        let root = || Folder(PathBuf::new());
        let a = || Folder("A".into());
        let b = || Folder("A/B".into());
        let entries = |sidebar: &Sidebar, expected: &[Item]| {
            assert!(sidebar.rows.iter().map(|row| &row.item).eq(expected));
        };
        entries(
            &sidebar,
            &[
                group(),
                Separate(4),
                root(),
                a(),
                b(),
                Note(0),
                Note(1),
                Note(2),
                Note(3),
            ],
        );
        assert_eq!(
            sidebar.rows.iter().map(|row| row.depth).collect::<Vec<_>>(),
            [0, 1, 0, 1, 2, 3, 3, 2, 1]
        );
        assert_eq!(sidebar.rows[5].continues & 0b1110, 0b1110);
        assert_eq!(sidebar.rows[6].continues & 0b1110, 0b0110);
        assert_eq!(sidebar.rows[8].continues & 0b1110, 0);
        sidebar.collapsed.insert("A/B".into());
        sidebar.rebuild(&ws);
        entries(
            &sidebar,
            &[group(), Separate(4), root(), a(), b(), Note(2), Note(3)],
        );
        sidebar.collapsed.insert(PathBuf::new());
        sidebar.rebuild(&ws);
        entries(&sidebar, &[group(), Separate(4), root()]);
        sidebar.collapsed.insert(outside.clone());
        sidebar.rebuild(&ws);
        entries(&sidebar, &[group(), root()]);
        sidebar.reveal(&ws);
        entries(&sidebar, &[group(), Separate(4), root()]);
        sidebar.query = "TWO".into();
        sidebar.rebuild(&ws);
        entries(&sidebar, &[root(), a(), b(), Note(1)]);
        ws.open(Path::new("A/B/Two.md")).unwrap();
        sidebar.reveal(&ws);
        assert!(sidebar.query.is_empty());
        assert!(sidebar.collapsed.is_empty());
        assert!(sidebar.rows.iter().any(|row| row.item == Note(1)));
    }
}
