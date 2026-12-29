use std::{io, path::PathBuf, time::Instant};

use eframe::egui::{self, Context, Key, Modifiers, ViewportCommand};

use crate::{
    editor::{self, Editor, Format},
    markdown::Link,
    session, ui,
    workspace::Workspace,
};

pub enum Action {
    PickVault,
    Sidebar,
    Find,
    Refresh,
    Open(PathBuf),
    Follow(Link),
    Select(usize),
    Close(usize),
    Save,
    Source,
    Format(Format),
    Prompt(Prompt),
    Dismiss,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Prompt {
    New,
    SaveCopy,
    Reload,
}

pub struct App {
    workspace: Option<Workspace>,
    editor: Editor,
    sidebar: ui::Sidebar,
    show_sidebar: bool,
    dialog: Option<ui::Dialog>,
    error: Option<String>,
}

impl App {
    pub fn new(result: io::Result<Workspace>) -> Self {
        let (workspace, error) = match result {
            Ok(ws) => (Some(ws), None),
            Err(error) => (None, Some(error.to_string())),
        };
        Self {
            workspace,
            editor: Editor::default(),
            sidebar: ui::Sidebar::default(),
            show_sidebar: true,
            dialog: None,
            error,
        }
    }

    fn action(&mut self, ctx: &Context, action: Action) -> io::Result<()> {
        self.error = None;
        match action {
            Action::PickVault => {
                if let Some(ws) = &mut self.workspace {
                    ws.save_all()?;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Open a Markdown vault")
                    .pick_folder()
                {
                    let next = session::open(&path)?;
                    if let Some(ws) = &self.workspace {
                        for tab in &ws.tabs {
                            editor::forget(ctx, &tab.note.path);
                        }
                    }
                    let remembered = session::remember(&next.vault.root);
                    *self = Self::new(Ok(next));
                    remembered?;
                }
            }
            Action::Sidebar => self.show_sidebar = !self.show_sidebar,
            Action::Find => {
                self.show_sidebar = true;
                self.sidebar.focus = true;
            }
            Action::Dismiss => {}
            Action::Prompt(kind) => self.dialog = Some(ui::Dialog::new(kind)),
            _ => {
                let Some(ws) = &mut self.workspace else {
                    return Ok(());
                };
                match action {
                    Action::Refresh => {
                        ws.vault.refresh()?;
                        self.sidebar.refilter(ws);
                    }
                    Action::Open(path) => {
                        ws.open(&path)?;
                        self.editor.focus = true;
                    }
                    Action::Follow(link) => {
                        ws.follow(&link.target, link.wiki)?;
                        self.editor.focus = true;
                    }
                    Action::Select(index) => {
                        ws.active = index;
                        self.editor.focus = true;
                    }
                    Action::Close(index) => {
                        let path = ws.tabs[index].note.path.clone();
                        let closing_active = index == ws.active;
                        ws.close(index)?;
                        if closing_active {
                            self.editor = Editor::default();
                        }
                        editor::forget(ctx, &path);
                    }
                    Action::Save => ws.save_all()?,
                    Action::Source => {
                        if let Some(tab) = ws.tabs.get_mut(ws.active) {
                            tab.source = !tab.source;
                            self.editor.focus = true;
                        }
                    }
                    Action::Format(format) => {
                        if let Some(tab) = ws.tabs.get_mut(ws.active) {
                            editor::format_selection(ctx, tab, format);
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }

    fn submit(&mut self, ctx: &Context, kind: Prompt, name: &str) -> io::Result<()> {
        let Some(ws) = &mut self.workspace else {
            return Ok(());
        };
        let previous = ws.current().map(|tab| tab.note.path.clone());
        match kind {
            Prompt::New | Prompt::SaveCopy => {
                ws.create(name, kind == Prompt::SaveCopy)?;
                self.sidebar.clear();
            }
            Prompt::Reload => ws.reload()?,
        }
        if kind != Prompt::New
            && let Some(path) = previous
        {
            editor::forget(ctx, &path);
        }
        self.editor = Editor::default();
        self.editor.focus = kind != Prompt::Reload;
        Ok(())
    }

    fn shortcut(&self, ctx: &Context) -> Option<Action> {
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        if pressed(Key::O) {
            return Some(Action::PickVault);
        }
        let ws = self.workspace.as_ref()?;
        if pressed(Key::N) {
            return Some(Action::Prompt(Prompt::New));
        }
        if pressed(Key::P) {
            return Some(Action::Find);
        }
        if pressed(Key::R) {
            return Some(Action::Refresh);
        }
        ws.current()?;
        if pressed(Key::W) {
            return Some(Action::Close(ws.active));
        }
        if pressed(Key::S) {
            return Some(Action::Save);
        }
        if pressed(Key::E) {
            return Some(Action::Source);
        }
        for (key, format) in [
            (Key::B, Format::Bold),
            (Key::I, Format::Italic),
            (Key::K, Format::Link),
        ] {
            if pressed(key) {
                return Some(Action::Format(format));
            }
        }
        None
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut action = if self.dialog.is_none() {
            self.shortcut(&ctx)
        } else {
            None
        };
        if self.show_sidebar {
            self.sidebar.show(ui, self.workspace.as_ref(), &mut action);
        }
        ui::tabs(ui, self.workspace.as_ref(), !self.show_sidebar, &mut action);
        let tab = self.workspace.as_ref().and_then(Workspace::current);
        if let Some(tab) = tab {
            ui::toolbar(ui, tab, &mut action);
            ui::status(ui, tab);
        }
        if let Some(message) = tab.and_then(|tab| tab.save_error.as_deref()) {
            ui::notice(ui, message, true, &mut action);
        } else if let Some(message) = &self.error {
            ui::notice(ui, message, false, &mut action);
        }
        ui::document(ui, self.workspace.as_mut(), &mut self.editor, &mut action);

        if let Some(mut dialog) = self.dialog.take() {
            match dialog.show(&ctx) {
                Some(true) => {
                    ctx.request_repaint();
                    if let Err(error) = self.submit(&ctx, dialog.kind, &dialog.name) {
                        dialog.error = Some(error.to_string());
                        self.dialog = Some(dialog);
                    }
                }
                Some(false) => {}
                None => self.dialog = Some(dialog),
            }
        } else if let Some(action) = action {
            if let Err(error) = self.action(&ctx, action) {
                self.error = Some(error.to_string());
            }
            ctx.request_repaint();
        }
    }
}

impl eframe::App for App {
    // eframe calls logic even when minimized. Autosave must keep working
    // without drawing the editor, and status labels see the result immediately.
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if let Some(ws) = &mut self.workspace {
            if let Some(delay) = ws.autosave(Instant::now()) {
                ctx.request_repaint_after(delay);
            }
            if ctx.input(|i| i.viewport().close_requested())
                && let Err(error) = ws.save_all()
            {
                self.error = Some(error.to_string());
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self) {
        if let Some(ws) = &mut self.workspace
            && let Err(error) = ws.save_all()
        {
            eprintln!("Could not save all notes on exit: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, RawInput, Rect, pos2, vec2};
    use std::fs;

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn frame(app: &mut App, ctx: &Context, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(700., 490.))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.draw(ui));
        output.textures_delta.clear();
    }

    #[test]
    fn create_type_toggle_source_and_close_through_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(dir.path()));
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![press(Key::N, Modifiers::COMMAND)]);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![Event::Text("Ideas".into())]);
        frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
        assert!(app.dialog.is_none());
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![Event::Text("**quick**".into())]);
        frame(&mut app, &ctx, vec![press(Key::E, Modifiers::COMMAND)]);
        let tab = app.workspace.as_ref().unwrap().current().unwrap();
        assert!(tab.source);
        assert!(tab.dirty());
        frame(&mut app, &ctx, vec![press(Key::W, Modifiers::COMMAND)]);
        assert!(app.workspace.as_ref().unwrap().tabs.is_empty());
        assert_eq!(
            fs::read_to_string(dir.path().join("Ideas.md")).unwrap(),
            "# Ideas\n\n**quick**"
        );
    }

    #[test]
    fn clicking_in_the_live_document_opens_and_reuses_a_sibling_tab() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("One.md"), "# One\n\nSee [[Two|next note]]").unwrap();
        fs::write(
            dir.path().join("Two.md"),
            "# Two\n\nSee [first note](One.md)",
        )
        .unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(dir.path()));
        frame(&mut app, &ctx, vec![]);

        for (label, expected) in [("next note", 1), ("first note", 0)] {
            let mut output = ctx.run_ui(RawInput::default(), |ui| app.draw(ui));
            output.textures_delta.clear();
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| {
                    let egui::Shape::Text(shape) = &shape.shape else {
                        return None;
                    };
                    let (before, _) = shape.galley.text().split_once(label)?;
                    let cursor = egui::text::CCursor::new(before.chars().count() + 3);
                    Some(shape.pos + shape.galley.pos_from_cursor(cursor).center().to_vec2())
                })
                .expect("rendered link");
            let click = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(&mut app, &ctx, vec![Event::PointerMoved(pos), click(true)]);
            frame(&mut app, &ctx, vec![click(false)]);
            let ws = app.workspace.as_ref().unwrap();
            assert_eq!(ws.active, expected);
            assert_eq!(ws.tabs.len(), 2);
            assert!(ws.tabs.iter().all(|tab| !tab.dirty()));
        }
    }

    #[test]
    fn quick_open_filters_and_respects_the_current_vault() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("One.md"), "One").unwrap();
        fs::write(dir.path().join("Two.md"), "Two").unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(dir.path()));
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![press(Key::P, Modifiers::COMMAND)]);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![Event::Text("tw".into())]);
        frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
        let ws = app.workspace.as_ref().unwrap();
        assert_eq!(ws.current().unwrap().note.text, "Two");
        assert_eq!(ws.tabs.len(), 2);
    }
}
