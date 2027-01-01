use std::{
    borrow::Cow,
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use crate::vault::{Note, Vault, is_markdown, new_path, renamed_path};

pub const AUTOSAVE: Duration = Duration::from_millis(650);

pub struct Tab {
    /// Cursor, undo and scroll state follow the buffer across file renames.
    pub id: u64,
    pub note: Note,
    // A separately opened file uses its own parent for saves, links and images.
    // It does not add its siblings to the selected vault.
    pub external: Option<Vault>,
    pub source: bool,
    /// Byte offset of the line being typed. Independent of focus and autosave.
    pub draft_line: Option<usize>,
    /// Keep the current line rendered after a typing shortcut takes effect.
    pub rendered_line: Option<usize>,
    pub folded: std::collections::HashSet<crate::markdown::ToggleKey>,
    pub save_error: Option<String>,
    pub words: usize,
    edited: Option<Instant>,
}

impl Tab {
    fn new(note: Note) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            words: note.text.split_whitespace().count(),
            note,
            external: None,
            source: false,
            draft_line: None,
            rendered_line: None,
            folded: Default::default(),
            save_error: None,
            edited: None,
        }
    }

    /// Relative paths identify vault notes. Outside files use their full path.
    pub fn key(&self) -> Cow<'_, Path> {
        match &self.external {
            Some(folder) => Cow::Owned(folder.root.join(&self.note.path)),
            None => Cow::Borrowed(&self.note.path),
        }
    }

    pub fn folder<'a>(&'a self, vault: &'a Vault) -> &'a Vault {
        self.external.as_ref().unwrap_or(vault)
    }

    pub fn changed(&mut self) {
        self.edited = Some(Instant::now());
        self.words = self.note.text.split_whitespace().count();
    }

    pub fn dirty(&self) -> bool {
        self.edited.is_some()
    }

    fn save(&mut self, vault: &Vault) -> io::Result<()> {
        if self.dirty() {
            if let Err(error) = self.external.as_ref().unwrap_or(vault).save(&mut self.note) {
                self.save_error = Some(error.to_string());
                return Err(error);
            }
            self.edited = None;
            self.save_error = None;
        }
        Ok(())
    }
}

pub struct Workspace {
    pub vault: Vault,
    pub tabs: Vec<Tab>,
    pub active: usize,
}

impl Workspace {
    pub fn new(vault: Vault) -> Self {
        Self {
            vault,
            tabs: Vec::new(),
            active: 0,
        }
    }

    pub fn current(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn open(&mut self, path: &Path) -> io::Result<()> {
        if let Some(index) = self.tabs.iter().position(|tab| tab.key() == path) {
            self.active = index;
        } else {
            self.tabs.push(Tab::new(self.vault.read(path)?));
            self.active = self.tabs.len() - 1;
        }
        Ok(())
    }

    pub fn open_file(&mut self, path: &Path) -> io::Result<()> {
        if !is_markdown(path) || path.is_symlink() || !path.is_file() {
            return Err(io::Error::other("Choose a regular Markdown file."));
        }
        let file = path.canonicalize()?;
        if let Ok(relative) = file.strip_prefix(&self.vault.root) {
            self.open(relative)?;
            if let Err(index) = self
                .vault
                .files
                .binary_search_by(|p| p.as_path().cmp(relative))
            {
                self.vault.files.insert(index, relative.to_owned());
            }
        } else if let Some(index) = self.tabs.iter().position(|tab| tab.key() == file) {
            self.active = index;
        } else {
            let folder = Vault {
                root: file.parent().unwrap().to_owned(),
                files: Vec::new(),
            };
            let mut tab = Tab::new(folder.read(Path::new(file.file_name().unwrap()))?);
            tab.external = Some(folder);
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
        Ok(())
    }

    pub fn location(&self, path: Option<&Path>) -> io::Result<PathBuf> {
        if let Some(path) = path
            && path.is_absolute()
        {
            if let Some(folder) = self
                .tabs
                .iter()
                .filter_map(|tab| tab.external.as_ref())
                .find(|folder| folder.root == path)
            {
                return folder.location(None);
            }
            let tab = self
                .tabs
                .iter()
                .find(|tab| tab.key() == path)
                .ok_or_else(|| io::Error::other("This file is no longer open."))?;
            return tab.folder(&self.vault).location(Some(&tab.note.path));
        }
        self.vault.location(path)
    }

    pub fn follow(&mut self, target: &str, wiki: bool) -> io::Result<()> {
        if let Some(tab) = self.current() {
            if let Some(folder) = &tab.external {
                let file = folder.linked_file(&tab.note.path, target, wiki)?;
                self.open_file(&file)?;
            } else {
                self.open(&self.vault.resolve(&tab.note.path, target, wiki)?)?;
            }
        }
        Ok(())
    }

    pub fn create(&mut self, name: &str, copy: bool) -> io::Result<()> {
        let path = new_path(name)?;
        self.ensure_available(&path)?;
        let current = self.tabs.get(self.active);
        let note = self.vault.create_with(path, |vault, path| {
            if !copy {
                return Ok(String::new());
            }
            let tab = current.ok_or_else(|| io::Error::other("No note to copy."))?;
            let text = crate::images::recovered_text(tab, vault, path)?;
            Ok(tab.note.encode(&text).into_owned())
        })?;
        let tab = Tab::new(note);
        if copy {
            self.tabs[self.active] = tab;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
        Ok(())
    }

    fn ensure_available(&self, path: &Path) -> io::Result<()> {
        if self.tabs.iter().any(|tab| {
            let key = tab.key();
            key == path
                || (cfg!(any(target_os = "macos", windows))
                    && key.to_string_lossy().to_lowercase()
                        == path.to_string_lossy().to_lowercase()
                    && !self.vault.root.join(&key).exists())
        }) {
            return Err(io::Error::other("A note with that name is already open."));
        }
        Ok(())
    }

    pub fn rename(&mut self, path: &Path, name: &str) -> io::Result<()> {
        let next = renamed_path(path, name)?;
        if next == path {
            return Ok(());
        }
        self.ensure_available(&next)?;
        let open = self.tabs.iter_mut().find(|tab| tab.key() == path);
        if path.is_absolute() {
            let tab = open.ok_or_else(|| io::Error::other("This file is no longer open."))?;
            let file = Path::new(next.file_name().unwrap());
            tab.external
                .as_mut()
                .unwrap()
                .rename(&tab.note.path, file, Some(&tab.note))?;
            tab.note.path = file.to_owned();
        } else {
            self.vault
                .rename(path, &next, open.as_ref().map(|tab| &tab.note))?;
            if let Some(tab) = open {
                tab.note.path = next;
            }
        }
        Ok(())
    }

    pub fn reload(&mut self) -> io::Result<()> {
        let tab = &mut self.tabs[self.active];
        let note = tab.folder(&self.vault).read(&tab.note.path)?;
        *tab = Tab {
            id: tab.id,
            external: tab.external.take(),
            ..Tab::new(note)
        };
        Ok(())
    }

    pub fn close(&mut self, index: usize) -> io::Result<()> {
        if let Err(error) = self.tabs[index].save(&self.vault) {
            self.active = index;
            return Err(error);
        }
        self.tabs.remove(index);
        if self.active > index || self.active == self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        Ok(())
    }

    // Keep writing independent drafts after a conflict. Leave the active
    // buffer alone until the current frame's input has been delivered.
    pub fn flush_on_close(&mut self) -> Option<usize> {
        for tab in &mut self.tabs {
            // A previous pass may already have reported the conflict.
            if tab.save_error.is_none() {
                let _ = tab.save(&self.vault);
            }
        }
        self.tabs.iter().position(Tab::dirty)
    }

    pub fn save_all(&mut self) -> io::Result<()> {
        let mut failure = None;
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if let Err(error) = tab.save(&self.vault) {
                failure.get_or_insert((index, error));
            }
        }
        if let Some((index, error)) = failure {
            self.active = index;
            return Err(error);
        }
        Ok(())
    }

    // Schedule a single wake-up for the next pending write. Failed saves wait
    // for explicit action so a persistent error cannot cause a retry loop.
    pub fn autosave(&mut self, now: Instant) -> Option<Duration> {
        self.tabs
            .iter_mut()
            .filter_map(|tab| {
                let deadline = tab.edited? + AUTOSAVE;
                if tab.save_error.is_some() {
                    return None;
                }
                if deadline <= now {
                    let _ = tab.save(&self.vault);
                    None
                } else {
                    Some(deadline - now)
                }
            })
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn rename_keeps_the_buffer_saves_and_sorted_paths_in_the_same_folder() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(root.path()).unwrap());
        ws.create("Ideas/First.markdown", false).unwrap();
        ws.create("Ideas/Middle", false).unwrap();
        let first = Path::new("Ideas/First.markdown");
        let last = Path::new("Ideas/最後.markdown");
        let tab = &mut ws.tabs[0];
        let id = tab.id;
        tab.note.text.push_str("# First\n\ndraft");
        tab.changed();
        ws.rename(first, "最後").unwrap();
        assert_eq!(ws.active, 1);
        assert_eq!(ws.tabs[0].id, id);
        assert!(ws.tabs[0].dirty());
        assert!(!root.path().join(first).exists());
        assert_eq!(ws.vault.files, [Path::new("Ideas/Middle.md"), last]);
        ws.follow("最後", true).unwrap();
        assert_eq!(ws.active, 0);
        ws.save_all().unwrap();
        assert_eq!(
            fs::read_to_string(root.path().join(last)).unwrap(),
            "# First\n\ndraft"
        );

        ws.close(1).unwrap();
        ws.rename(Path::new("Ideas/Middle.md"), "New title.md")
            .unwrap();
        assert_eq!(ws.tabs.len(), 1);
        assert_eq!(ws.vault.files, [Path::new("Ideas/New title.md"), last]);
        let file = outside.path().join("New title.md");
        fs::write(&file, "\u{feff}other\r\n").unwrap();
        ws.open_file(&file).unwrap();
        let old_key = ws.current().unwrap().key().into_owned();
        ws.rename(&old_key, "Elsewhere").unwrap();
        let renamed = outside.path().join("Elsewhere.md");
        assert_eq!(ws.current().unwrap().key(), renamed.canonicalize().unwrap());
        assert!(!file.exists());
        ws.tabs[1].note.text.push_str("more\n");
        ws.tabs[1].changed();
        ws.save_all().unwrap();
        assert_eq!(
            fs::read_to_string(renamed).unwrap(),
            "\u{feff}other\r\nmore\r\n"
        );
        assert_eq!(ws.vault.files.len(), 2);
    }

    #[test]
    fn rename_rejects_moves_collisions_and_external_edits_without_losing_data() {
        let root = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(root.path()).unwrap());
        ws.create("Folder/Note", false).unwrap();
        let old = Path::new("Folder/Note.md");
        let other = root.path().join("Folder/Other.md");
        fs::write(&other, "existing").unwrap();
        ws.rename(old, "Note").unwrap();
        for name in ["", ".", ".hidden", "../Up", "sub/Note", "A\\B", "Other"] {
            assert!(ws.rename(old, name).is_err(), "{name}");
        }
        assert_eq!(fs::read_to_string(other).unwrap(), "existing");
        assert_eq!(fs::read_to_string(root.path().join(old)).unwrap(), "");
        fs::write(root.path().join(old), "outside change").unwrap();
        assert!(ws.rename(old, "Renamed").is_err());
        assert_eq!(ws.vault.files, [old]);
        assert_eq!(ws.current().unwrap().key(), old);
        assert_eq!(
            fs::read_to_string(root.path().join(old)).unwrap(),
            "outside change"
        );
    }

    #[test]
    fn separate_files_keep_their_own_paths_saves_links_and_reloads() {
        let vault = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(vault.path()).unwrap());
        ws.create("Same", false).unwrap();
        let other = outside.path().join("Same.md");
        let next = outside.path().join("Next.md");
        fs::write(&other, "[[Next]]").unwrap();
        fs::write(&next, "sibling").unwrap();
        ws.open_file(&other).unwrap();
        ws.open_file(&other).unwrap();
        assert_eq!(ws.tabs.len(), 2);
        assert_eq!(ws.vault.files, [Path::new("Same.md")]);
        let key = ws.current().unwrap().key().into_owned();
        assert_eq!(key, other.canonicalize().unwrap());
        assert_eq!(ws.location(Some(&key)).unwrap(), key);
        assert_ne!(ws.tabs[0].key(), ws.tabs[1].key());
        ws.tabs[1].note.text.push_str(" changed");
        ws.tabs[1].changed();
        ws.follow("Next", true).unwrap();
        assert_eq!(ws.current().unwrap().note.text, "sibling");
        assert!(ws.follow("../Same", true).is_err());
        ws.save_all().unwrap();
        assert_eq!(fs::read_to_string(&other).unwrap(), "[[Next]] changed");
        assert_eq!(
            fs::read_to_string(vault.path().join("Same.md")).unwrap(),
            ""
        );
        fs::write(&next, "new").unwrap();
        ws.reload().unwrap();
        assert_eq!(ws.current().unwrap().note.text, "new");
        assert_eq!(ws.current().unwrap().key(), next.canonicalize().unwrap());
        ws.open_file(&vault.path().join("Same.md")).unwrap();
        assert_eq!(ws.active, 0);
        fs::write(vault.path().join("Added.md"), "new file").unwrap();
        ws.open_file(&vault.path().join("Added.md")).unwrap();
        assert_eq!(
            ws.vault.files,
            [Path::new("Added.md"), Path::new("Same.md")]
        );
        assert!(ws.current().unwrap().external.is_none());
        ws.close(1).unwrap();
        assert!(ws.location(Some(&key)).is_err());
    }

    #[test]
    fn following_links_reuses_tabs_without_losing_edits() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("Alpha", false).unwrap();
        ws.create("Beta", false).unwrap();
        ws.close(1).unwrap();
        ws.tabs[0].note.text.push_str("[[Beta]]");
        ws.tabs[0].changed();
        ws.follow("Beta", true).unwrap();
        assert_eq!(ws.active, 1);
        assert_eq!(ws.tabs.len(), 2);
        assert!(ws.autosave(Instant::now()).is_some());
        ws.follow("Alpha.md", false).unwrap();
        assert_eq!(ws.active, 0);
        assert_eq!(ws.tabs.len(), 2);
        assert!(ws.autosave(Instant::now() + AUTOSAVE).is_none());
        assert!(!ws.tabs[0].dirty());
        assert!(
            fs::read_to_string(dir.path().join("Alpha.md"))
                .unwrap()
                .ends_with("[[Beta]]")
        );
        ws.close(0).unwrap();
        assert_eq!(ws.current().unwrap().note.path, Path::new("Beta.md"));
        ws.close(0).unwrap();
        assert!(ws.current().is_none());
    }

    #[test]
    fn failed_close_keeps_draft_until_copy_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(dir.path()).unwrap());
        ws.create("One", false).unwrap();
        ws.tabs[0].note.text = "draft".into();
        ws.tabs[0].changed();
        fs::write(dir.path().join("One.md"), "outside edit").unwrap();
        ws.create("Two", false).unwrap();
        assert!(ws.close(0).is_err());
        assert_eq!(ws.active, 0);
        assert!(ws.tabs[0].dirty());
        assert!(ws.save_all().is_err());
        assert!(ws.create("Two", true).is_err());
        ws.create("Recovered", true).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("Recovered.md")).unwrap(),
            "draft"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("One.md")).unwrap(),
            "outside edit"
        );
        ws.save_all().unwrap();
    }

    #[test]
    fn missing_notes_still_reserve_their_paths_for_creation_copy_and_rename() {
        let root = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(root.path()).unwrap());
        ws.create("Old", false).unwrap();
        ws.tabs[0].note.text = "old draft".into();
        ws.tabs[0].changed();
        let path = root.path().join("Old.md");
        fs::remove_file(&path).unwrap();
        ws.vault.refresh().unwrap();
        ws.create("New", false).unwrap();
        ws.tabs[1].note.text = "other draft".into();
        ws.tabs[1].changed();
        assert!(ws.create(" Old ", false).is_err());
        assert!(ws.create("Old.md", true).is_err());
        assert!(ws.rename(Path::new("New.md"), "Old").is_err());
        assert!(ws.save_all().is_err());
        assert!(!path.exists());
        assert_eq!(ws.tabs.len(), 2);
        assert_eq!(ws.tabs[0].note.text, "old draft");
        assert!(ws.tabs[0].dirty());
        assert_eq!(
            fs::read_to_string(root.path().join("New.md")).unwrap(),
            "other draft"
        );
    }

    #[test]
    fn recovery_rebases_local_images_without_changing_literals_or_disk_format() {
        let root = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(root.path()).unwrap());
        let text = concat!(
            "\u{feff}![a](Attachments/pic.png \"caption\")\r\n",
            "![[Attachments/pic.png|alias]] ![alt][ref]\r\n",
            "![a [nested](https://example.org)](Attachments/pic.png)\r\n",
            "\r\n[ref]: <a b.jpg>\r\n\r\n",
            "`![ignore](Attachments/pic.png)` ![remote](https://example.org/a.png)\r\n"
        );
        let note = ws.vault.create("Old notes/One", Some(text)).unwrap();
        let dir = root.path().join("Old notes");
        fs::create_dir(dir.join("Attachments")).unwrap();
        fs::write(dir.join("Attachments/pic.png"), "test").unwrap();
        fs::write(dir.join("a b.jpg"), "test").unwrap();
        ws.open(&note.path).unwrap();
        fs::remove_file(dir.join("One.md")).unwrap();
        ws.create("Recovered/Two", true).unwrap();
        let raw = fs::read_to_string(root.path().join("Recovered/Two.md")).unwrap();
        assert_eq!(
            raw,
            text.replacen("(Attachments/", "(../Old%20notes/Attachments/", 2)
                .replace("[[Attachments/", "[[../Old notes/Attachments/")
                .replace("<a b.jpg>", "<../Old%20notes/a%20b.jpg>")
        );
        assert!(!root.path().join("Recovered/Attachments").exists());
    }

    #[test]
    fn recovery_imports_only_referenced_external_images_and_deduplicates_them() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let mut ws = Workspace::new(Vault::open(root.path()).unwrap());
        let file = outside.path().join("One.md");
        let text = "![a](a.png) ![[a.png]] ![missing](absent.png)\n\n```\n![x](b.png)\n```";
        let image = include_bytes!("../assets/icon-128.png");
        fs::write(outside.path().join("a.png"), image).unwrap();
        fs::write(outside.path().join("b.png"), image).unwrap();
        fs::write(&file, text).unwrap();
        ws.open_file(&file).unwrap();
        fs::write(root.path().join("Taken.md"), "unchanged").unwrap();
        assert!(ws.create("Taken", true).is_err());
        assert!(!root.path().join("Attachments").exists());
        ws.create("Backup/Two", true).unwrap();
        let mut files = fs::read_dir(root.path().join("Backup/Attachments")).unwrap();
        let copy = files.next().unwrap().unwrap();
        assert!(files.next().is_none());
        assert_eq!(fs::read(copy.path()).unwrap(), image);
        let target = format!("Attachments/{}", copy.file_name().to_string_lossy());
        assert_eq!(ws.tabs[0].note.text, text.replace("a.png", &target));
        assert_eq!(fs::read_to_string(file).unwrap(), text);
    }
}
