use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

use crate::vault::{Note, Vault};

pub const AUTOSAVE: Duration = Duration::from_millis(650);

pub struct Tab {
    pub note: Note,
    pub source: bool,
    pub save_error: Option<String>,
    pub words: usize,
    edited: Option<Instant>,
}

impl Tab {
    fn new(note: Note) -> Self {
        Self {
            words: note.text.split_whitespace().count(),
            note,
            source: false,
            save_error: None,
            edited: None,
        }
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
            if let Err(error) = vault.save(&mut self.note) {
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
        if let Some(index) = self.tabs.iter().position(|tab| tab.note.path == path) {
            self.active = index;
        } else {
            self.tabs.push(Tab::new(self.vault.read(path)?));
            self.active = self.tabs.len() - 1;
        }
        Ok(())
    }

    pub fn follow(&mut self, target: &str, wiki: bool) -> io::Result<()> {
        if let Some(tab) = self.current() {
            self.open(&self.vault.resolve(&tab.note.path, target, wiki)?)?;
        }
        Ok(())
    }

    pub fn create(&mut self, name: &str, copy: bool) -> io::Result<()> {
        let content = copy.then(|| self.tabs[self.active].note.text.as_str());
        let tab = Tab::new(self.vault.create(name, content)?);
        if copy {
            self.tabs[self.active] = tab;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
        Ok(())
    }

    pub fn reload(&mut self) -> io::Result<()> {
        let tab = &mut self.tabs[self.active];
        *tab = Tab::new(self.vault.read(&tab.note.path)?);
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

    pub fn save_all(&mut self) -> io::Result<()> {
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if let Err(error) = tab.save(&self.vault) {
                self.active = index;
                return Err(error);
            }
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
}
