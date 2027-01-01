use std::{io, path::PathBuf, time::Instant};

use eframe::egui::{self, Context, Key, Modifiers, ViewportCommand};

use crate::{
    editor::{self, Editor, Format},
    markdown::{Destination, Link},
    session, ui,
    workspace::Workspace,
};

pub enum Action {
    PickVault,
    PickFile,
    Sidebar,
    Appearance(egui::ThemePreference),
    Find,
    Refresh,
    Open(PathBuf),
    StartRename(Option<PathBuf>),
    CommitRename,
    #[cfg(target_os = "macos")]
    Reveal(Option<PathBuf>),
    CopyPath(Option<PathBuf>),
    Follow(Link),
    Select(usize),
    Close(usize),
    Save,
    Source,
    Format(Format),
    TableTab {
        backwards: bool,
    },
    InsertImage,
    DropFiles(Vec<PathBuf>),
    PasteImage(std::sync::Arc<egui::ColorImage>),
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
    pending_input: Vec<egui::Event>,
    close_after_input: bool,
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
            pending_input: Vec::new(),
            close_after_input: false,
            error,
        }
    }

    fn action(&mut self, ctx: &Context, action: Action) -> io::Result<()> {
        self.error = None;
        if matches!(
            action,
            Action::Find | Action::Prompt(_) | Action::StartRename(_)
        ) {
            self.editor.focus = false;
            ctx.memory_mut(|m| m.stop_text_input());
        }
        match action {
            Action::PickVault => {
                if let Some(ws) = &mut self.workspace {
                    ws.save_all()?;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Open folder")
                    .pick_folder()
                {
                    let next = session::open(&path)?;
                    if let Some(ws) = &self.workspace {
                        for tab in &ws.tabs {
                            editor::forget(ctx, tab.id);
                        }
                    }
                    let remembered = session::remember(&next.vault.root);
                    let mut editor = std::mem::take(&mut self.editor);
                    editor.reset();
                    *self = Self {
                        editor,
                        ..Self::new(Ok(next))
                    };
                    remembered?;
                }
            }
            Action::Appearance(theme) => {
                ctx.set_theme(theme);
                session::remember_appearance(theme)?;
            }
            Action::Sidebar => self.show_sidebar = !self.show_sidebar,
            Action::Find => {
                self.show_sidebar = true;
                self.sidebar.focus = true;
            }
            Action::Dismiss => {}
            Action::Prompt(kind) => {
                let target = self
                    .workspace
                    .as_ref()
                    .and_then(Workspace::current)
                    .map(|t| t.id);
                self.dialog = Some(ui::Dialog::new(kind, target));
            }
            _ => {
                let Some(ws) = &mut self.workspace else {
                    return Ok(());
                };
                match action {
                    Action::PickFile => {
                        if let Some(file) = rfd::FileDialog::new()
                            .set_title("Open file")
                            .add_filter("Markdown", &["md", "markdown"])
                            .pick_file()
                        {
                            ws.open_file(&file)?;
                            self.sidebar.invalidate();
                            self.editor.focus = true;
                        }
                    }
                    Action::Refresh => {
                        ws.vault.refresh()?;
                        self.editor.reset();
                        self.sidebar.rebuild(ws);
                    }
                    Action::Open(path) => {
                        ws.open(&path)?;
                        self.sidebar.reveal(ws);
                        self.editor.focus = true;
                    }
                    Action::StartRename(Some(path)) => self.sidebar.start_rename(path),
                    Action::StartRename(None) => {
                        if let Some(tab) = ws.current() {
                            self.show_sidebar = true;
                            self.sidebar.reveal(ws);
                            self.sidebar.start_rename(tab.key().into_owned());
                        }
                    }
                    Action::CommitRename => self.editor.focus = self.sidebar.commit_rename(ws),
                    #[cfg(target_os = "macos")]
                    Action::Reveal(path) => {
                        crate::macos::reveal(&ws.location(path.as_deref())?)?;
                    }
                    Action::CopyPath(path) => {
                        let absolute = ws.location(path.as_deref())?;
                        ctx.copy_text(absolute.to_string_lossy().into_owned());
                    }
                    Action::Follow(link) => {
                        if link.destination == Destination::Web {
                            #[cfg(target_os = "macos")]
                            return crate::macos::open_web(&link.target);
                            #[cfg(not(target_os = "macos"))]
                            return Err(io::Error::other("Browser links require macOS."));
                        }
                        let external = ws.current().is_some_and(|t| t.external.is_some());
                        ws.follow(&link.target, link.destination == Destination::Wiki)?;
                        if external {
                            self.sidebar.invalidate();
                        } else {
                            self.sidebar.reveal(ws);
                        }
                        self.editor.focus = true;
                    }
                    Action::Select(index) => {
                        ws.active = index;
                        self.sidebar.reveal(ws);
                        self.editor.focus = true;
                    }
                    Action::Close(index) => {
                        let tab_id = ws.tabs[index].id;
                        let closing_active = index == ws.active;
                        ws.close(index)?;
                        self.sidebar.invalidate();
                        if ws.current().is_none() {
                            self.show_sidebar = true;
                        }
                        if closing_active {
                            self.editor.reset();
                        }
                        editor::forget(ctx, tab_id);
                    }
                    Action::Save => ws.save_all()?,
                    Action::Source => {
                        if let Some(tab) = ws.tabs.get_mut(ws.active) {
                            tab.source = !tab.source;
                            tab.draft_line = None;
                            tab.rendered_line = None;
                            self.editor.focus = true;
                        }
                    }
                    Action::InsertImage => {
                        if let Some(files) = rfd::FileDialog::new()
                            .set_title("Insert images")
                            .add_filter("Images", &["png", "jpg", "jpeg"])
                            .pick_files()
                        {
                            self.action(ctx, Action::DropFiles(files))?;
                        }
                    }
                    Action::DropFiles(files) => {
                        for file in files {
                            if crate::vault::is_markdown(&file) {
                                ws.open_file(&file)?;
                                self.sidebar.invalidate();
                                self.editor.focus = true;
                            } else if let Some(tab) = ws.tabs.get_mut(ws.active) {
                                let markup = crate::images::import(
                                    tab.folder(&ws.vault),
                                    &tab.note.path,
                                    &file,
                                )?;
                                editor::insert_image(ctx, tab, &markup);
                            }
                        }
                    }
                    Action::PasteImage(image) => {
                        if let Some(tab) = ws.tabs.get_mut(ws.active) {
                            let markup = crate::images::paste(
                                tab.folder(&ws.vault),
                                &tab.note.path,
                                &image,
                            )?;
                            editor::insert_image(ctx, tab, &markup);
                        }
                    }
                    Action::TableTab { backwards } => {
                        if let Some(tab) = ws.tabs.get_mut(ws.active) {
                            self.editor.table_tab(ctx, tab, backwards);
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

    fn submit(&mut self, ctx: &Context, dialog: &ui::Dialog) -> io::Result<()> {
        let Some(ws) = &mut self.workspace else {
            return Ok(());
        };
        let kind = dialog.kind;
        if kind != Prompt::New
            && (dialog.target.is_none() || ws.current().map(|tab| tab.id) != dialog.target)
        {
            return Err(io::Error::other(
                "The original note is no longer selected. Cancel and reopen this dialog.",
            ));
        }
        match kind {
            Prompt::New | Prompt::SaveCopy => {
                ws.create(&dialog.name, kind == Prompt::SaveCopy)?;
                self.sidebar.invalidate();
                self.sidebar.reveal(ws);
            }
            Prompt::Reload => ws.reload()?,
        }
        if kind != Prompt::New
            && let Some(tab_id) = dialog.target
        {
            editor::forget(ctx, tab_id);
        }
        self.editor.reset();
        self.editor.focus = kind != Prompt::Reload;
        Ok(())
    }

    fn shortcut(&mut self, ctx: &Context) -> Option<Action> {
        let editing = self.editor.focused(ctx);
        let ws = self.workspace.as_ref();
        let naming = self.dialog.is_some();
        let table_tab = editing
            && !naming
            && ctx.input(|i| i.key_pressed(Key::Tab))
            && ws
                .and_then(Workspace::current)
                .is_some_and(|tab| self.editor.in_table(ctx, tab));
        if table_tab {
            // egui has already scheduled a widget focus change for Tab.
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        ctx.input_mut(|input| {
            for (index, event) in input.events.iter().enumerate() {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    continue;
                };
                if *key == Key::Enter && !editing && !self.editor.focus {
                    // A single-line field stops consuming events at Return.
                    // Send subsequent typing to the newly selected note.
                    self.pending_input = input.events.split_off(index + 1);
                    return None;
                }
                if naming {
                    continue;
                }
                if editing
                    && matches!(key, Key::ArrowDown | Key::ArrowUp)
                    && modifiers.is_none()
                    && self.editor.has_fences()
                {
                    // Live may skip a hidden fence after this movement.
                    self.pending_input = input.events.split_off(index + 1);
                    return None;
                }
                let action = if table_tab
                    && *key == Key::Tab
                    && (modifiers.is_none() || modifiers.shift_only())
                {
                    Action::TableTab {
                        backwards: modifiers.shift,
                    }
                } else if *key == Key::F2
                    && modifiers.is_none()
                    && ws.and_then(Workspace::current).is_some()
                {
                    Action::StartRename(None)
                } else if modifiers.matches_logically(Modifiers::COMMAND) {
                    match key {
                        Key::O if modifiers.shift && ws.is_some() => Action::PickFile,
                        Key::O => Action::PickVault,
                        Key::N if ws.is_some() => Action::Prompt(Prompt::New),
                        Key::P if ws.is_some() => Action::Find,
                        Key::R if ws.is_some() => Action::Refresh,
                        _ if ws.and_then(Workspace::current).is_none() => continue,
                        Key::W => Action::Close(ws.unwrap().active),
                        Key::S => Action::Save,
                        Key::E => Action::Source,
                        Key::B if editing => Action::Format(Format::Bold),
                        Key::I if editing => Action::Format(Format::Italic),
                        Key::U if editing => Action::Format(Format::Underline),
                        Key::K if editing => Action::Format(Format::Link),
                        _ => continue,
                    }
                } else {
                    continue;
                };
                // Widgets consume a whole pass of input at once. Let the old
                // field process the prefix, then deliver the suffix in order
                // after the command has installed its new focus/selection.
                self.pending_input = input.events.split_off(index + 1);
                input.events.pop();
                return Some(action);
            }
            None
        })
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let closing = std::mem::take(&mut self.close_after_input)
            || ctx.input(|i| i.viewport().close_requested());
        // The previous modal may still own this pass even after submission.
        if self.editor.focus && ctx.memory(|m| m.top_modal_layer().is_some()) {
            ctx.input_mut(|i| self.pending_input.append(&mut i.events));
        } else if !self.pending_input.is_empty() {
            ctx.input_mut(|i| {
                self.pending_input.append(&mut i.events);
                i.events = std::mem::take(&mut self.pending_input);
            });
        }
        let mut action = self.shortcut(&ctx);
        if self.dialog.is_none() && action.is_none() {
            let focused = self.editor.focused(&ctx);
            action = ctx.input(|i| {
                if !i.raw.dropped_files.is_empty() {
                    let files = i
                        .raw
                        .dropped_files
                        .iter()
                        .map(|f| f.path().to_path_buf())
                        .collect();
                    return Some(Action::DropFiles(files));
                }
                i.events.iter().find_map(|event| match event {
                    egui::Event::PasteImage(image) if focused => {
                        Some(Action::PasteImage(image.clone()))
                    }
                    _ => None,
                })
            });
        }
        if self.show_sidebar {
            self.sidebar.show(ui, self.workspace.as_ref(), &mut action);
        }
        let tab = self.workspace.as_ref().and_then(Workspace::current);
        if tab.is_some() || !self.show_sidebar {
            ui::toolbar(ui, tab, !self.show_sidebar, &mut action);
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
                    if let Err(error) = self.submit(&ctx, &dialog) {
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
        if !self.pending_input.is_empty() {
            ctx.request_discard("Deliver input after shortcut");
            ctx.request_repaint();
        }

        // egui only delivers the viewport event on the first pass. Wait for
        // the final pass so a late key, paste or click is saved too.
        if closing {
            if ctx.will_discard() {
                self.close_after_input = true;
                return;
            }
            if !self.pending_input.is_empty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            if let Some(ws) = &mut self.workspace
                && let Some(index) = ws.flush_on_close()
            {
                if self.dialog.is_none() {
                    ws.active = index;
                    self.sidebar.reveal(ws);
                }
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.request_repaint();
            }
        }
    }
}

impl eframe::App for App {
    #[cfg(target_os = "macos")]
    fn raw_input_hook(&mut self, _ctx: &Context, input: &mut egui::RawInput) {
        for event in &mut input.events {
            if let egui::Event::PointerButton {
                button, modifiers, ..
            } = event
                && modifiers.ctrl
                && *button == egui::PointerButton::Primary
            {
                *button = egui::PointerButton::Secondary;
            }
        }
    }

    // eframe calls logic even when minimized. Autosave must keep working
    // without drawing the editor, and status labels see the result immediately.
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.editor.reap_discarded_previews();
        if let Some(ws) = &mut self.workspace {
            if let Some(delay) = ws.autosave(Instant::now()) {
                ctx.request_repaint_after(delay);
            }
            // Minimized windows can receive Close without any UI pass. Do
            // not redirect input or an open confirmation to another tab.
            if ctx.input(|i| i.viewport().close_requested()) && ws.flush_on_close().is_some() {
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

    fn frame(app: &mut App, ctx: &Context, events: Vec<Event>) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(700., 490.))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.draw(ui));
        output.textures_delta.clear();
        output
    }

    fn label_position(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
        output
            .shapes
            .iter()
            .find_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape
                    && text.galley.text() == label
                {
                    return Some(text.pos + text.galley.size() * 0.5);
                }
                None
            })
            .unwrap_or_else(|| panic!("Missing {label}"))
    }

    fn click(
        app: &mut App,
        ctx: &Context,
        pos: egui::Pos2,
        button: egui::PointerButton,
    ) -> egui::FullOutput {
        let event = |pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(app, ctx, vec![Event::PointerMoved(pos), event(true)]);
        frame(app, ctx, vec![event(false)])
    }

    fn copied(output: &egui::FullOutput) -> Option<&str> {
        output
            .platform_output
            .commands
            .iter()
            .find_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text.as_str()),
                _ => None,
            })
    }

    fn open_editor(text: &str) -> (tempfile::TempDir, Context, App) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("One.md");
        fs::write(&path, text).unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(&path));
        app.editor.focus = true;
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![]);
        (dir, ctx, app)
    }

    fn close_requested(app: &mut App, ctx: &Context, events: Vec<Event>) -> bool {
        use eframe::App as _;
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(700., 490.))),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let mut frame = eframe::Frame::_new_kittest();
        let mut out = ctx.run_ui(input, |ui| {
            app.logic(ui.ctx(), &mut frame);
            app.ui(ui, &mut frame);
        });
        out.textures_delta.clear();
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::CancelClose)
    }

    #[test]
    fn final_edits_are_saved_or_cancel_window_close_in_both_views() {
        for source in [false, true] {
            for conflict in [false, true] {
                let (dir, ctx, mut app) = open_editor("base");
                let path = dir.path().join("One.md");
                if source {
                    app.action(&ctx, Action::Source).unwrap();
                }
                if conflict {
                    fs::write(&path, "outside").unwrap();
                }
                assert_eq!(
                    close_requested(&mut app, &ctx, vec![Event::Paste(" edit".into())]),
                    conflict
                );
                let ws = app.workspace.as_ref().unwrap();
                assert_eq!(ws.tabs[0].note.text, "base edit");
                assert_eq!(ws.tabs[0].dirty(), conflict);
                assert_eq!(ws.tabs[0].save_error.is_some(), conflict);
                assert_eq!(
                    fs::read_to_string(path).unwrap(),
                    if conflict { "outside" } else { "base edit" }
                );
            }
        }
    }

    #[test]
    fn canceled_quit_does_not_retarget_a_recovery_dialog() {
        for kind in [Prompt::Reload, Prompt::SaveCopy] {
            let (dir, ctx, mut app) = open_editor("One");
            let ws = app.workspace.as_mut().unwrap();
            ws.create("Two", false).unwrap();
            for (i, tab) in ws.tabs.iter_mut().enumerate() {
                fs::write(dir.path().join(&tab.note.path), format!("disk {i}")).unwrap();
                tab.note.text = format!("draft {i}");
                tab.changed();
            }
            ws.autosave(Instant::now() + crate::workspace::AUTOSAVE);
            app.action(&ctx, Action::Prompt(kind)).unwrap();
            frame(&mut app, &ctx, vec![]);
            assert!(close_requested(&mut app, &ctx, vec![]));
            assert_eq!(app.workspace.as_ref().unwrap().active, 1);
            if kind == Prompt::SaveCopy {
                frame(&mut app, &ctx, vec![Event::Text("Recovered".into())]);
            }
            let out = frame(&mut app, &ctx, vec![]);
            let button = if kind == Prompt::Reload {
                "Reload"
            } else {
                "Save copy"
            };
            click(
                &mut app,
                &ctx,
                label_position(&out, button),
                egui::PointerButton::Primary,
            );
            assert!(app.dialog.is_none());
            let ws = app.workspace.as_ref().unwrap();
            assert!(ws.tabs[0].dirty());
            assert_eq!(ws.tabs[0].note.text, "draft 0");
            assert!(!ws.tabs[1].dirty());
            if kind == Prompt::SaveCopy {
                assert_eq!(
                    fs::read_to_string(dir.path().join("Recovered.md")).unwrap(),
                    "draft 1"
                );
            } else {
                assert_eq!(ws.tabs[1].note.text, "disk 1");
            }
        }
    }

    #[test]
    fn batched_down_and_typing_leave_the_last_fence_intact() {
        let (_dir, ctx, mut app) = open_editor("```\ncode\n```");
        frame(&mut app, &ctx, vec![press(Key::ArrowUp, Modifiers::NONE)]);
        frame(
            &mut app,
            &ctx,
            vec![
                press(Key::ArrowDown, Modifiers::NONE),
                Event::Text("x".into()),
            ],
        );
        assert_eq!(
            app.workspace.as_ref().unwrap().tabs[0].note.text,
            "```\ncode\n```\nx"
        );
    }

    #[test]
    fn close_after_a_batched_shortcut_cannot_drop_the_remaining_events() {
        let (dir, ctx, mut app) = open_editor("start");
        assert!(!close_requested(
            &mut app,
            &ctx,
            vec![press(Key::S, Modifiers::COMMAND), Event::Text("!".into())]
        ));
        assert_eq!(
            fs::read_to_string(dir.path().join("One.md")).unwrap(),
            "start!"
        );
    }

    #[test]
    fn a_whole_name_return_and_typing_can_arrive_together() {
        for key in [Key::N, Key::P, Key::F2] {
            let (dir, ctx, mut app) = open_editor("old");
            if key == Key::P {
                fs::write(dir.path().join("Two.md"), "found").unwrap();
                app.action(&ctx, Action::Refresh).unwrap();
            }
            let modifiers = if key == Key::F2 {
                Modifiers::NONE
            } else {
                Modifiers::COMMAND
            };
            frame(
                &mut app,
                &ctx,
                vec![
                    press(key, modifiers),
                    Event::Text("Two".into()),
                    press(Key::Enter, Modifiers::NONE),
                    Event::Text("!".into()),
                ],
            );
            frame(&mut app, &ctx, vec![]);
            frame(&mut app, &ctx, vec![]);
            app.workspace.as_mut().unwrap().save_all().unwrap();
            let expected = match key {
                Key::N => "!",
                Key::P => "found!",
                _ => "old!",
            };
            assert_eq!(
                fs::read_to_string(dir.path().join("Two.md")).unwrap(),
                expected,
                "{key:?}"
            );
        }
    }

    #[test]
    fn batched_typing_goes_to_the_field_focused_at_each_event() {
        for key in [Key::N, Key::P, Key::F2] {
            let (dir, ctx, mut app) = open_editor("old");
            fs::write(dir.path().join("Fast find.md"), "match").unwrap();
            app.action(&ctx, Action::Refresh).unwrap();
            let modifiers = if key == Key::F2 {
                Modifiers::NONE
            } else {
                Modifiers::COMMAND
            };
            frame(
                &mut app,
                &ctx,
                vec![
                    Event::Text("!".into()),
                    press(key, modifiers),
                    Event::Text("Fast".into()),
                ],
            );
            frame(&mut app, &ctx, vec![]);
            for key in [Key::B, Key::I, Key::U, Key::K] {
                frame(&mut app, &ctx, vec![press(key, Modifiers::COMMAND)]);
            }
            frame(
                &mut app,
                &ctx,
                vec![Event::Text(
                    if key == Key::P { " find" } else { " note" }.into(),
                )],
            );
            frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
            let ws = app.workspace.as_mut().unwrap();
            ws.save_all().unwrap();
            let expected = if key == Key::F2 {
                "Fast note.md"
            } else {
                "One.md"
            };
            assert_eq!(
                fs::read_to_string(dir.path().join(expected)).unwrap(),
                "old!",
                "{key:?}"
            );
            if key == Key::P {
                assert_eq!(ws.current().unwrap().note.text, "match");
            } else {
                assert_eq!(
                    ws.current().unwrap().note.path.to_str(),
                    Some("Fast note.md"),
                    "{key:?}"
                );
            }
        }
    }

    fn select_word(
        app: &mut App,
        ctx: &Context,
        output: &egui::FullOutput,
        needle: &str,
        reverse: bool,
    ) {
        let shape = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains(needle) => Some(t),
                _ => None,
            })
            .unwrap();
        let point = |i| {
            shape.pos
                + shape
                    .galley
                    .pos_from_cursor(egui::text::CCursor::new(i))
                    .center()
                    .to_vec2()
        };
        let pointer = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let index = shape
            .galley
            .text()
            .split_once(needle)
            .unwrap()
            .0
            .chars()
            .count();
        let start = point(index) + vec2(1., 0.);
        let end = point(index + needle.chars().count()) - vec2(1., 0.);
        let (start, end) = if reverse { (end, start) } else { (start, end) };
        frame(
            app,
            ctx,
            vec![Event::PointerMoved(start), pointer(start, true)],
        );
        frame(app, ctx, vec![Event::PointerMoved(end)]);
        frame(app, ctx, vec![pointer(end, false)]);
    }

    fn choose_color(app: &mut App, ctx: &Context, name: &str, highlight: bool) {
        let out = frame(app, ctx, vec![]);
        click(
            app,
            ctx,
            label_position(&out, egui_phosphor::regular::TEXT_A_UNDERLINE),
            egui::PointerButton::Primary,
        );
        frame(app, ctx, vec![]);
        let menu = frame(app, ctx, vec![]);
        let pos = menu
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .nth(usize::from(highlight))
            .unwrap();
        click(app, ctx, pos, egui::PointerButton::Primary);
    }

    #[test]
    fn table_picker_keeps_the_note_and_selects_the_first_heading_in_both_views() {
        use egui_phosphor::regular as icon;
        for source in [false, true] {
            let (dir, ctx, mut app) = open_editor("🌲 sample text\nnext");
            if source {
                app.action(&ctx, Action::Source).unwrap();
            }
            let out = frame(&mut app, &ctx, vec![]);
            select_word(&mut app, &ctx, &out, "sample", false);
            click(
                &mut app,
                &ctx,
                label_position(&out, icon::TABLE),
                egui::PointerButton::Primary,
            );
            frame(&mut app, &ctx, vec![]);
            let menu = frame(&mut app, &ctx, vec![]);
            let cell = menu
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect.size() == vec2(24., 20.) => {
                        Some(r.rect.center())
                    }
                    _ => None,
                })
                .nth(13)
                .unwrap();
            let hover = frame(&mut app, &ctx, vec![Event::PointerMoved(cell)]);
            label_position(&hover, "2 columns × 3 rows");
            click(&mut app, &ctx, cell, egui::PointerButton::Primary);
            assert_eq!(
                copied(&frame(&mut app, &ctx, vec![Event::Copy])),
                Some("Column 1")
            );
            let typed = frame(&mut app, &ctx, vec![Event::Text("Name".into())]);
            if !source {
                assert!(typed.shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text().replace('\u{2060}', "").contains("│Name│Column 2│"))));
            }
            frame(&mut app, &ctx, vec![press(Key::S, Modifiers::COMMAND)]);
            assert_eq!(
                fs::read_to_string(dir.path().join("One.md")).unwrap(),
                "🌲 sample text\n\n| Name | Column 2 |\n| --- | --- |\n|  |  |\n|  |  |\n\nnext"
            );
        }
    }

    #[test]
    fn undo_table_insertion_keeps_recent_typing() {
        let (_dir, ctx, mut app) = open_editor("");
        frame(&mut app, &ctx, vec![Event::Text("Notes".into())]);
        app.action(
            &ctx,
            Action::Format(Format::Table {
                columns: 2,
                rows: 2,
            }),
        )
        .unwrap();
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![press(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(
            app.workspace.as_ref().unwrap().current().unwrap().note.text,
            "Notes"
        );
    }

    #[test]
    fn table_tab_navigates_the_grid_and_extends_it_without_losing_fast_input() {
        let (dir, ctx, mut app) =
            open_editor("🌲\n\n| Item | Price |\n| --- | --- |\n|  |  |\n\nnext");
        let out = frame(&mut app, &ctx, vec![]);
        select_word(&mut app, &ctx, &out, "Item", false);
        let tab = || press(Key::Tab, Modifiers::NONE);
        frame(&mut app, &ctx, vec![tab()]);
        assert_eq!(
            copied(&frame(&mut app, &ctx, vec![Event::Copy])),
            Some("Price")
        );
        frame(&mut app, &ctx, vec![press(Key::Tab, Modifiers::SHIFT)]);
        assert_eq!(
            copied(&frame(&mut app, &ctx, vec![Event::Copy])),
            Some("Item")
        );
        assert!(!app.workspace.as_ref().unwrap().current().unwrap().dirty());
        frame(
            &mut app,
            &ctx,
            vec![
                Event::Text("Product".into()),
                tab(),
                Event::Text("Cost".into()),
                tab(),
                Event::Text("🍎".into()),
                tab(),
                Event::Text("1".into()),
                tab(),
                Event::Text("Pear".into()),
            ],
        );
        for _ in 0..6 {
            frame(&mut app, &ctx, vec![]);
        }
        frame(&mut app, &ctx, vec![press(Key::S, Modifiers::COMMAND)]);
        assert_eq!(
            fs::read_to_string(dir.path().join("One.md")).unwrap(),
            "🌲\n\n| Product | Cost |\n| --- | --- |\n| 🍎 | 1 |\n| Pear |  |\n\nnext"
        );
    }

    #[test]
    fn color_and_highlight_follow_the_selection_independently() {
        for source in [false, true] {
            let (dir, ctx, mut app) = open_editor("🌿 before sample after");
            if source {
                app.action(&ctx, Action::Source).unwrap();
            }
            let out = frame(&mut app, &ctx, vec![]);
            select_word(&mut app, &ctx, &out, "sample", true);
            for (color, highlight, expected) in [
                ("red", false, r#"<span style="color: red">sample</span>"#),
                (
                    "yellow",
                    true,
                    r#"<span style="color: red"><span color="yellow_bg">sample</span></span>"#,
                ),
                (
                    "blue",
                    false,
                    r#"<span style="color: blue"><span color="yellow_bg">sample</span></span>"#,
                ),
                ("default", false, r#"<span color="yellow_bg">sample</span>"#),
                ("default", true, "sample"),
            ] {
                choose_color(&mut app, &ctx, color, highlight);
                frame(&mut app, &ctx, vec![press(Key::S, Modifiers::COMMAND)]);
                assert_eq!(
                    fs::read_to_string(dir.path().join("One.md")).unwrap(),
                    format!("🌿 before {expected} after")
                );
                assert_eq!(
                    copied(&frame(&mut app, &ctx, vec![Event::Copy])),
                    Some("sample")
                );
            }
        }
    }

    #[test]
    fn dragging_across_a_rendered_color_replaces_its_tags() {
        let (_dir, ctx, mut app) = open_editor(r#"before <span color="green">sample</span> after"#);
        let out = frame(&mut app, &ctx, vec![]);
        select_word(&mut app, &ctx, &out, "sample", false);
        choose_color(&mut app, &ctx, "red", false);
        assert_eq!(
            app.workspace.as_ref().unwrap().current().unwrap().note.text,
            r#"before <span style="color: red">sample</span> after"#
        );
    }

    #[test]
    fn toolbar_and_popup_apply_to_the_drag_selection() {
        use egui_phosphor::regular as icon;
        for (button, expected) in [
            (icon::TEXT_B, "**sample** text"),
            (icon::TEXT_UNDERLINE, "<u>sample</u> text"),
            (icon::CODE_BLOCK, "```\nsample\n```\n text"),
            (
                icon::TEXT_A_UNDERLINE,
                "<span style=\"color: red\">sample</span> text",
            ),
        ] {
            let (dir, ctx, mut app) = open_editor("sample text");
            let out = frame(&mut app, &ctx, vec![]);
            select_word(&mut app, &ctx, &out, "sample", false);
            assert_eq!(
                copied(&frame(&mut app, &ctx, vec![Event::Copy])),
                Some("sample")
            );
            click(
                &mut app,
                &ctx,
                label_position(&out, button),
                egui::PointerButton::Primary,
            );
            if button == icon::TEXT_A_UNDERLINE {
                frame(&mut app, &ctx, vec![]);
                let menu = frame(&mut app, &ctx, vec![]);
                click(
                    &mut app,
                    &ctx,
                    label_position(&menu, "red"),
                    egui::PointerButton::Primary,
                );
            }
            frame(&mut app, &ctx, vec![press(Key::S, Modifiers::COMMAND)]);
            assert_eq!(
                fs::read_to_string(dir.path().join("One.md")).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn formatting_round_trips_right_to_left_and_mixed_text() {
        for source in [false, true] {
            for text in ["سلام", "אבג", "a سلام 🌍", "abc שלום def", "e\u{301} 🇨🇦"]
            {
                let (_dir, ctx, mut app) = open_editor(text);
                if source {
                    app.action(&ctx, Action::Source).unwrap();
                    frame(&mut app, &ctx, vec![]);
                }
                for key in [Key::A, Key::B, Key::B] {
                    let out = frame(&mut app, &ctx, vec![press(key, Modifiers::COMMAND)]);
                    for shape in &out.shapes {
                        if let egui::Shape::Text(t) = &shape.shape
                            && t.galley.text().contains(text)
                        {
                            assert_eq!(
                                t.galley.end().index.0,
                                t.galley.text().chars().count(),
                                "{text}"
                            );
                        }
                    }
                    frame(&mut app, &ctx, vec![]);
                    if key == Key::A {
                        assert_eq!(
                            copied(&frame(&mut app, &ctx, vec![Event::Copy])),
                            Some(text)
                        );
                    }
                }
                assert_eq!(app.workspace.as_ref().unwrap().tabs[0].note.text, text);
            }
        }
    }

    #[test]
    #[ignore = "large document benchmark"]
    fn decoration_timings() {
        for (label, unit, count) in [
            (
                "prose",
                "This is an example of a line in a long file.\n\n",
                46000,
            ),
            (
                "tables",
                "| Date | Notes |\n| --- | --- |\n| Day | Meeting |\n\n",
                2000,
            ),
            ("rows", "| 1 | 2 |\n", 10000),
            ("fences", "```\ncode\n```\n\n", 8000),
            ("callouts", "<aside>\nhello\n</aside>\n\n", 8000),
            ("rules", "---\n\n", 16000),
        ] {
            let mut text = unit.repeat(count);
            if label == "rows" {
                text.insert_str(0, "| a | b |\n|---|---|\n");
            }
            let (_dir, ctx, mut app) = open_editor(&text);
            let mut idle = Vec::new();
            let mut edits = Vec::new();
            for _ in 0..5 {
                let start = Instant::now();
                frame(&mut app, &ctx, vec![]);
                idle.push(start.elapsed());
                let start = Instant::now();
                frame(&mut app, &ctx, vec![Event::Text("x".into())]);
                edits.push(start.elapsed());
            }
            assert_eq!(app.workspace.unwrap().tabs[0].note.text, text + "xxxxx");
            idle.sort_unstable();
            edits.sort_unstable();
            eprintln!(
                "{label} × {count}: idle {:.2?}, edit {:.2?}",
                idle[2], edits[2]
            );
        }
    }

    #[test]
    fn toolbar_keeps_table_color_and_view_controls_separate_at_minimum_width() {
        use egui_phosphor::regular as icon;
        let (_dir, ctx, mut app) = open_editor("text");
        let tab = &mut app.workspace.as_mut().unwrap().tabs[0];
        tab.words = 1_000_000;
        // The smallest window with the sidebar at its widest setting.
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 490.))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| ui::toolbar(ui, Some(tab), false, &mut None));
        output.textures_delta.clear();
        let table = label_position(&output, icon::TABLE);
        let color = label_position(&output, icon::TEXT_A_UNDERLINE);
        let source = label_position(&output, icon::CODE_SIMPLE);
        let save = label_position(&output, icon::CHECK_CIRCLE);
        for pair in [table, color, source, save].windows(2) {
            assert!(pair[1].x - pair[0].x >= 25.0, "{pair:?}");
        }
    }

    #[test]
    fn toolbar_contains_word_count_and_save_without_a_tab_strip_or_footer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Example.md");
        fs::write(&path, "Two words").unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(&path));
        frame(&mut app, &ctx, vec![]);
        let output = frame(&mut app, &ctx, vec![]);
        let count = label_position(&output, "2 words");
        let format = label_position(&output, egui_phosphor::regular::TEXT_B);
        assert!((count.y - format.y).abs() < 3.0 && count.y < 49.0);
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert!(!labels.contains(&"Example.md") && !labels.contains(&"Saved locally"));
        assert_eq!(labels.iter().filter(|s| **s == "Example").count(), 1);
        let tab = &mut app.workspace.as_mut().unwrap().tabs[0];
        tab.note.text.push_str(" more");
        tab.changed();
        let output = frame(&mut app, &ctx, vec![]);
        let save = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.text() == egui_phosphor::regular::CIRCLE_DASHED
                        && t.pos.x > 600.0 =>
                {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap();
        click(&mut app, &ctx, save, egui::PointerButton::Primary);
        assert_eq!(fs::read_to_string(&path).unwrap(), "Two words more");
    }

    #[test]
    fn sidebar_switches_between_nested_and_dropped_notes_and_collapses_folders() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let path = outside.path().join("Separate.md");
        fs::write(&path, "outside").unwrap();
        fs::create_dir_all(dir.path().join("Ideas/Plans")).unwrap();
        fs::write(dir.path().join("Ideas/Plans/Trip.md"), "inside").unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(dir.path()));
        app.action(&ctx, Action::DropFiles(vec![path.clone()]))
            .unwrap();
        frame(&mut app, &ctx, vec![]);
        let output = frame(&mut app, &ctx, vec![]);
        let separate = label_position(&output, "Separate");
        let ideas = label_position(&output, "Ideas");
        let plans = label_position(&output, "Plans");
        let trip = label_position(&output, "Trip");
        assert!(separate.y < ideas.y && ideas.x < plans.x && plans.x < trip.x);
        click(&mut app, &ctx, ideas, egui::PointerButton::Primary);
        let folded = frame(&mut app, &ctx, vec![]);
        assert!(
            !folded
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Trip"))
        );
        click(&mut app, &ctx, ideas, egui::PointerButton::Primary);
        frame(&mut app, &ctx, vec![]);
        click(&mut app, &ctx, trip, egui::PointerButton::Primary);
        assert_eq!(
            app.workspace.as_ref().unwrap().current().unwrap().note.text,
            "inside"
        );
        click(&mut app, &ctx, separate, egui::PointerButton::Primary);
        assert_eq!(
            app.workspace.as_ref().unwrap().current().unwrap().note.text,
            "outside"
        );
        frame(&mut app, &ctx, vec![press(Key::W, Modifiers::COMMAND)]);
        let ws = app.workspace.as_ref().unwrap();
        assert_eq!(ws.tabs.len(), 1);
        assert_eq!(ws.current().unwrap().note.text, "inside");
        assert_eq!(fs::read_to_string(path).unwrap(), "outside");
    }

    #[test]
    fn rename_in_the_sidebar_selects_the_stem_and_allows_retry_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("My notes");
        fs::create_dir_all(root.join("Work")).unwrap();
        fs::write(root.join("Welcome.md"), "# Welcome").unwrap();
        fs::write(root.join("Work/Plan.markdown"), "draft").unwrap();
        fs::write(root.join("Work/Taken.markdown"), "existing").unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(&root));
        frame(&mut app, &ctx, vec![]);
        let start = |app: &mut App, name| {
            let output = frame(app, &ctx, vec![]);
            click(
                app,
                &ctx,
                label_position(&output, name),
                egui::PointerButton::Secondary,
            );
            let menu = frame(app, &ctx, vec![]);
            click(
                app,
                &ctx,
                label_position(&menu, "Rename"),
                egui::PointerButton::Primary,
            );
            frame(app, &ctx, vec![]);
        };
        start(&mut app, "Plan");
        frame(&mut app, &ctx, vec![Event::Text("Taken".into())]);
        frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
        frame(&mut app, &ctx, vec![]);
        let error = frame(&mut app, &ctx, vec![]);
        label_position(
            &error,
            "A file with that name already exists. Choose another name.",
        );
        frame(&mut app, &ctx, vec![Event::Text("Roadmap".into())]);
        frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
        assert!(!root.join("Work/Plan.markdown").exists());
        assert_eq!(
            fs::read_to_string(root.join("Work/Roadmap.markdown")).unwrap(),
            "draft"
        );
        assert_eq!(
            fs::read_to_string(root.join("Work/Taken.markdown")).unwrap(),
            "existing"
        );
        assert_eq!(app.workspace.as_ref().unwrap().tabs.len(), 1);
        start(&mut app, "Welcome");
        frame(&mut app, &ctx, vec![Event::Text("Unwanted".into())]);
        frame(&mut app, &ctx, vec![press(Key::Escape, Modifiers::NONE)]);
        let output = frame(&mut app, &ctx, vec![]);
        label_position(&output, "Welcome");
        assert_eq!(
            fs::read_to_string(root.join("Welcome.md")).unwrap(),
            "# Welcome"
        );
    }

    #[test]
    fn f2_renames_a_dropped_file_and_returns_to_the_same_draft() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let original = other.path().join("Note.md");
        fs::write(&original, "First").unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(dir.path()));
        app.action(&ctx, Action::DropFiles(vec![original.clone()]))
            .unwrap();
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![Event::Text(" draft".into())]);
        app.show_sidebar = false;
        frame(&mut app, &ctx, vec![press(Key::F2, Modifiers::NONE)]);
        frame(&mut app, &ctx, vec![]);
        let output = frame(&mut app, &ctx, vec![Event::Text("New".into())]);
        let check = label_position(&output, egui_phosphor::regular::CHECK);
        click(&mut app, &ctx, check, egui::PointerButton::Primary);
        let output = frame(&mut app, &ctx, vec![]);
        label_position(&output, "New");
        assert!(!original.exists());
        frame(&mut app, &ctx, vec![Event::Text("!".into())]);
        frame(&mut app, &ctx, vec![press(Key::S, Modifiers::COMMAND)]);
        assert_eq!(
            fs::read_to_string(other.path().join("New.md")).unwrap(),
            "First draft!"
        );
        assert!(app.workspace.as_ref().unwrap().vault.files.is_empty());
    }

    #[test]
    fn open_file_button_explains_its_action_next_to_new_note() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(session::open(dir.path()));
        let ctx = Context::default();
        ui::configure(&ctx);
        ctx.all_styles_mut(|style| {
            style.interaction.tooltip_delay = 0.0;
            style.interaction.show_tooltips_only_when_still = false;
        });
        frame(&mut app, &ctx, vec![]);
        let output = frame(&mut app, &ctx, vec![]);
        let new_note = label_position(&output, "New note");
        let open_file = label_position(&output, egui_phosphor::regular::FILE_ARROW_UP);
        assert!(open_file.x > new_note.x && (open_file.y - new_note.y).abs() < 2.0);
        frame(&mut app, &ctx, vec![Event::PointerMoved(open_file)]);
        frame(&mut app, &ctx, vec![]);
        let output = frame(&mut app, &ctx, vec![]);
        assert!(output.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().starts_with("Open file"))
        }));
    }

    #[test]
    fn appearance_button_toggles_the_effective_theme_in_one_click() {
        use egui::ThemePreference::{Dark, Light};
        use egui_phosphor::regular::{MOON, SUN};
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut sidebar = ui::Sidebar::default();
        let mut draw = |events| {
            let mut action = None;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(700., 490.))),
                    events,
                    ..Default::default()
                },
                |ui| sidebar.show(ui, None, &mut action),
            );
            output.textures_delta.clear();
            (output, action)
        };
        ctx.set_theme(Light);
        for (icon, expected) in [(MOON, Dark), (SUN, Light)] {
            draw(vec![]);
            let (output, _) = draw(vec![]);
            let pos = label_position(&output, icon);
            assert!(pos.x > label_position(&output, "Open folder").x && pos.y > 430.0);
            let press = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            draw(vec![Event::PointerMoved(pos), press(true)]);
            let (_, action) = draw(vec![press(false)]);
            let Some(Action::Appearance(theme)) = action else {
                panic!("No theme change")
            };
            assert_eq!(theme, expected);
            ctx.set_theme(theme);
        }
    }

    #[test]
    fn right_click_targets_the_vault_or_specific_inactive_note() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("My vault");
        fs::create_dir_all(root.join("Ideas")).unwrap();
        fs::write(root.join("Welcome.md"), "# Welcome").unwrap();
        fs::write(root.join("Ideas/Two.md"), "# Two").unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(&root));
        frame(&mut app, &ctx, vec![]);
        for (label, path) in [
            ("My vault", root.clone()),
            ("Two", root.join("Ideas/Two.md")),
        ] {
            let output = frame(&mut app, &ctx, vec![]);
            let pos = label_position(&output, label);
            click(&mut app, &ctx, pos, egui::PointerButton::Secondary);
            let menu = frame(&mut app, &ctx, vec![]);
            #[cfg(target_os = "macos")]
            label_position(&menu, "Show in Finder");
            let result = click(
                &mut app,
                &ctx,
                label_position(&menu, "Copy Path"),
                egui::PointerButton::Primary,
            );
            assert_eq!(copied(&result), path.canonicalize().unwrap().to_str());
            assert_eq!(app.workspace.as_ref().unwrap().tabs.len(), 1);
        }
    }

    #[test]
    fn code_controls_copy_the_body_and_update_only_the_language() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Sample.md");
        fs::write(&path, "# 🌏\n\n```rust\nlet x = 1;\n```").unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(&path));
        frame(&mut app, &ctx, vec![]);
        let output = frame(&mut app, &ctx, vec![]);
        let result = click(
            &mut app,
            &ctx,
            label_position(&output, "Copy"),
            egui::PointerButton::Primary,
        );
        assert_eq!(copied(&result), Some("let x = 1;"));
        assert!(!app.workspace.as_ref().unwrap().current().unwrap().dirty());
        click(
            &mut app,
            &ctx,
            label_position(&output, "Rust"),
            egui::PointerButton::Primary,
        );
        let menu = frame(&mut app, &ctx, vec![]);
        click(
            &mut app,
            &ctx,
            label_position(&menu, "C++"),
            egui::PointerButton::Primary,
        );
        let tab = app.workspace.as_ref().unwrap().current().unwrap();
        assert!(tab.dirty());
        assert_eq!(tab.note.text, "# 🌏\n\n```cpp\nlet x = 1;\n```");
    }

    #[test]
    fn image_paste_is_stored_only_when_the_editor_has_focus() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(dir.path()));
        let mut dialog = ui::Dialog::new(Prompt::New, None);
        dialog.name = "Note".into();
        app.submit(&ctx, &dialog).unwrap();
        frame(&mut app, &ctx, vec![]);
        let image =
            Event::PasteImage(egui::ColorImage::filled([10, 10], egui::Color32::RED).into());
        frame(&mut app, &ctx, vec![image.clone()]);
        let text = app
            .workspace
            .as_ref()
            .unwrap()
            .current()
            .unwrap()
            .note
            .text
            .clone();
        assert!(text.starts_with("![Image](Attachments/"));
        assert_eq!(
            fs::read_dir(dir.path().join("Attachments"))
                .unwrap()
                .count(),
            1
        );
        frame(&mut app, &ctx, vec![press(Key::P, Modifiers::COMMAND)]);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![image]);
        assert_eq!(
            app.workspace.as_ref().unwrap().current().unwrap().note.text,
            text
        );
    }

    #[test]
    fn create_type_toggle_source_and_close_through_the_window() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("Projects")).unwrap();
        fs::write(dir.path().join("Projects/Archive.md"), "").unwrap();
        let ctx = Context::default();
        ui::configure(&ctx);
        let mut app = App::new(session::open(dir.path()));
        frame(&mut app, &ctx, vec![]);
        let initial = frame(&mut app, &ctx, vec![]);
        click(
            &mut app,
            &ctx,
            label_position(&initial, "Projects"),
            egui::PointerButton::Primary,
        );
        frame(&mut app, &ctx, vec![press(Key::N, Modifiers::COMMAND)]);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![Event::Text("Projects/Ideas".into())]);
        frame(&mut app, &ctx, vec![press(Key::Enter, Modifiers::NONE)]);
        assert!(app.dialog.is_none());
        let file = dir.path().join("Projects/Ideas.md");
        assert_eq!(fs::read(&file).unwrap(), b"");
        let blank = frame(&mut app, &ctx, vec![]);
        let name = label_position(&blank, "Ideas");
        let placeholder = label_position(&blank, "Start writing…");
        assert!(name.x < placeholder.x);
        frame(&mut app, &ctx, vec![Event::Text("**quick**".into())]);
        frame(&mut app, &ctx, vec![press(Key::E, Modifiers::COMMAND)]);
        let tab = app.workspace.as_ref().unwrap().current().unwrap();
        assert!(tab.source);
        assert!(tab.dirty());
        frame(&mut app, &ctx, vec![press(Key::W, Modifiers::COMMAND)]);
        let ws = app.workspace.as_ref().unwrap();
        assert_eq!(ws.tabs.len(), 1);
        assert_eq!(
            ws.current().unwrap().note.path,
            std::path::Path::new("Projects/Archive.md")
        );
        assert_eq!(fs::read_to_string(file).unwrap(), "**quick**");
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
