//! Application-owned state lives outside user-selected vaults.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

use eframe::egui::ThemePreference;

use crate::{
    vault::{Vault, is_markdown},
    workspace::Workspace,
};

fn config_file(name: &str) -> io::Result<PathBuf> {
    dirs::config_dir()
        .map(|dir| dir.join("rusty-notes").join(name))
        .ok_or_else(|| io::Error::other("Could not locate the configuration directory."))
}

pub fn appearance() -> ThemePreference {
    match config_file("appearance")
        .and_then(fs::read_to_string)
        .as_deref()
    {
        Ok("dark") => ThemePreference::Dark,
        Ok("light") => ThemePreference::Light,
        _ => ThemePreference::System,
    }
}

pub fn remember_appearance(theme: ThemePreference) -> io::Result<()> {
    let path = config_file("appearance")?;
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, theme.name())
}

pub fn remember(root: &Path) -> io::Result<()> {
    let path = config_file("last-vault")?;
    fs::create_dir_all(path.parent().unwrap())?;
    let Some(name) = root.to_str() else {
        return Err(io::Error::other(
            "Opened the vault, but its path cannot be remembered as UTF-8.",
        ));
    };
    fs::write(path, name)
}

pub fn start(path: Option<PathBuf>) -> io::Result<Workspace> {
    if let Some(path) = path {
        return open(&path);
    }
    if let Ok(last) = fs::read_to_string(config_file("last-vault")?)
        && Path::new(&last).is_dir()
    {
        return open(Path::new(&last));
    }
    let root = dirs::data_local_dir()
        .ok_or_else(|| io::Error::other("Choose a folder to begin."))?
        .join("rusty-notes/My notes");
    starter(&root)
}

fn starter(root: &Path) -> io::Result<Workspace> {
    if !root.try_exists()? {
        fs::create_dir_all(root)?;
        let mut vault = Vault::open(root)?;
        vault.create(
            "Welcome",
            Some(include_str!("../assets/starter/Welcome.md")),
        )?;
        vault.create(
            "Writing guide",
            Some(include_str!("../assets/starter/Writing guide.md")),
        )?;
    }
    open(root)
}

pub fn open(path: &Path) -> io::Result<Workspace> {
    if path.is_file() {
        if !is_markdown(path) || path.is_symlink() {
            return Err(io::Error::other(
                "Choose a folder or a regular Markdown file.",
            ));
        }
        let file = path.canonicalize()?;
        let mut ws = Workspace::new(Vault::open(file.parent().unwrap())?);
        ws.open(Path::new(file.file_name().unwrap()))?;
        return Ok(ws);
    }
    let mut ws = Workspace::new(Vault::open(path)?);
    let welcome = Path::new("Welcome.md");
    let files = &ws.vault.files;
    let first = files
        .iter()
        .find(|path| *path == welcome)
        .or_else(|| files.first());
    if let Some(first) = first.cloned() {
        // A single unreadable file must not make the rest of a vault inaccessible.
        let _ = ws.open(&first);
    }
    Ok(ws)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_notes_link_and_are_only_created_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("starter");
        let mut ws = starter(&root).unwrap();
        assert_eq!(ws.current().unwrap().note.path, Path::new("Welcome.md"));
        ws.follow("Writing guide", true).unwrap();
        ws.follow("Welcome.md", false).unwrap();
        assert_eq!(ws.tabs.len(), 2);
        fs::write(root.join("Welcome.md"), "mine").unwrap();
        fs::remove_file(root.join("Writing guide.md")).unwrap();
        let reopened = starter(&root).unwrap();
        assert_eq!(reopened.current().unwrap().note.text, "mine");
        assert_eq!(reopened.vault.files.len(), 1);
    }

    #[test]
    fn existing_vault_stays_empty_and_file_argument_opens_its_siblings() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path()).unwrap();
        assert!(ws.tabs.is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        ws.create("A", false).unwrap();
        ws.create("B", false).unwrap();
        let mut ws = open(&dir.path().join("B.md")).unwrap();
        assert_eq!(ws.current().unwrap().note.path, Path::new("B.md"));
        ws.follow("A", true).unwrap();
    }
}
