//! File access stays inside a single directory. The index contains paths only.
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

use percent_encoding::percent_decode_str;
use same_file::Handle;
use tempfile::NamedTempFile;

pub struct Vault {
    pub root: PathBuf,
    pub files: Vec<PathBuf>,
}

pub struct Note {
    pub path: PathBuf,
    pub text: String,
    original: blake3::Hash,
    bom: bool,
    crlf: bool,
}

impl Note {
    fn from_disk(path: &Path, raw: String) -> Self {
        let original = blake3::hash(raw.as_bytes());
        let bom = raw.starts_with('\u{feff}');
        let crlf = raw.contains("\r\n")
            && raw
                .match_indices('\n')
                .all(|(i, _)| raw[..i].ends_with('\r'));
        let mut text = raw;
        if bom {
            text.remove(0);
        }
        if crlf {
            text = text.replace("\r\n", "\n");
        }
        Self {
            path: path.to_owned(),
            text,
            original,
            bom,
            crlf,
        }
    }

    pub fn encode<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        use std::borrow::Cow;
        let mut data = if self.crlf {
            Cow::Owned(text.replace('\n', "\r\n"))
        } else {
            Cow::Borrowed(text)
        };
        if self.bom {
            data.to_mut().insert(0, '\u{feff}');
        }
        data
    }

    fn check_original(&self, mut file: &File) -> io::Result<()> {
        let mut hash = blake3::Hasher::new();
        io::copy(&mut file, &mut hash)?;
        if hash.finalize() != self.original {
            return Err(io::Error::other(
                "The file changed on disk. Save a copy or reload the disk version.",
            ));
        }
        Ok(())
    }
}

// Lock the file itself across the final content check and replacement. A
// different writer may have replaced it between open and lock acquisition,
// so also verify that the locked handle still names the current file.
fn lock_file(path: &Path) -> io::Result<Handle> {
    let file = File::open(path)?;
    file.try_lock().map_err(|error| match error {
        fs::TryLockError::WouldBlock => io::Error::new(
            io::ErrorKind::WouldBlock,
            "Another writer is saving this note. Retry or save a copy.",
        ),
        fs::TryLockError::Error(error) => error,
    })?;
    Handle::from_file(file)
}

fn check_current(path: &Path, locked: &Handle, note: Option<&Note>) -> io::Result<()> {
    if let Some(note) = note {
        note.check_original(locked.as_file())?;
    }
    check_entry(path, false)?;
    if Handle::from_path(path)? != *locked {
        return Err(io::Error::other(
            "The file was replaced on disk. Save a copy or reload the disk version.",
        ));
    }
    Ok(())
}

// Atomic replacement creates a new inode. Transfer user metadata before
// publishing it, without trying to set system-managed filesystem attributes.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn copy_metadata(source: &File, dest: &File) -> io::Result<()> {
    use rustix::fs::{
        XattrFlags, fgetxattr, fgetxattr_query, flistxattr, flistxattr_query, fsetxattr,
    };
    let size = match flistxattr_query(source) {
        Ok(0) | Err(rustix::io::Errno::NOTSUP) => return Ok(()),
        result => result?,
    };
    let mut names = vec![0; size];
    let len = flistxattr(source, names.as_mut_slice())?;
    for name in names[..len].split(|b| *b == 0).filter(|n| !n.is_empty()) {
        #[cfg(target_os = "macos")]
        if name.starts_with(b"com.apple.")
            && !name.starts_with(b"com.apple.metadata:")
            && !matches!(name, b"com.apple.FinderInfo" | b"com.apple.quarantine")
        {
            continue;
        }
        #[cfg(target_os = "linux")]
        if !name.starts_with(b"user.") {
            continue;
        }
        let mut value = vec![0; fgetxattr_query(source, name)?];
        let len = fgetxattr(source, name, value.as_mut_slice())?;
        fsetxattr(dest, name, &value[..len], XattrFlags::empty())?;
    }
    Ok(())
}

pub fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

pub fn title(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_stem().unwrap_or_default().to_string_lossy()
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
}

pub fn renamed_path(path: &Path, name: &str) -> io::Result<PathBuf> {
    let name = name.trim();
    if path.file_stem() == Some(name.as_ref()) {
        return Ok(path.to_owned());
    }
    if !valid_name(name) {
        return Err(invalid(
            "Enter a file name without folders or special characters.",
        ));
    }
    let mut next = path.with_file_name(name);
    if !is_markdown(&next) {
        next.add_extension(
            path.extension()
                .ok_or_else(|| invalid("Missing file extension."))?,
        );
    }
    Ok(next)
}

pub fn new_path(name: &str) -> io::Result<PathBuf> {
    let name = name.trim();
    if !name.split('/').all(valid_name) {
        return Err(invalid(
            "Use a name like Ideas or Projects/Ideas without special characters.",
        ));
    }
    let mut path = PathBuf::from(name);
    if !is_markdown(&path) {
        path.add_extension("md");
    }
    Ok(path)
}

// A separate existence check followed by fs::rename can overwrite a file
// created between the two operations.
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?;
    Ok(())
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    if let Err(error) = fs::remove_file(from) {
        let _ = fs::remove_file(to);
        return Err(error);
    }
    Ok(())
}

fn check_entry(path: &Path, directory: bool) -> io::Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if (directory && kind.is_dir()) || (!directory && kind.is_file()) {
        Ok(())
    } else {
        Err(invalid(format!(
            "Unexpected file type or symlink at {}",
            path.display()
        )))
    }
}

impl Vault {
    pub fn open(root: &Path) -> io::Result<Self> {
        let mut vault = Self {
            root: root.canonicalize()?,
            files: Vec::new(),
        };
        vault.refresh()?;
        Ok(vault)
    }

    pub fn refresh(&mut self) -> io::Result<()> {
        let mut files = Vec::new();
        let mut dirs = vec![PathBuf::new()];
        while let Some(dir) = dirs.pop() {
            let absolute = self.root.join(&dir);
            check_entry(&absolute, true)?;
            for entry in fs::read_dir(absolute)? {
                let entry = entry?;
                let name = entry.file_name();
                if name.as_encoded_bytes().starts_with(b".") {
                    continue;
                }
                let kind = entry.file_type()?;
                let relative = dir.join(name);
                if kind.is_dir() {
                    dirs.push(relative);
                } else if kind.is_file() && is_markdown(&relative) {
                    files.push(relative);
                }
            }
        }
        files.sort_unstable();
        self.files = files;
        Ok(())
    }

    // Recheck path components on every read and write, even for indexed paths.
    // A folder could have been replaced by a symlink since the last refresh.
    fn checked_path(&self, path: &Path, create: bool) -> io::Result<PathBuf> {
        if !is_markdown(path) {
            return Err(invalid("Choose a Markdown file inside this vault."));
        }
        self.checked_file(path, create)
    }

    fn checked_file(&self, path: &Path, create: bool) -> io::Result<PathBuf> {
        if !path.components().all(
            |c| matches!(c, Component::Normal(name) if !name.as_encoded_bytes().starts_with(b".")),
        ) {
            return Err(invalid("Choose a file inside this vault."));
        }
        check_entry(&self.root, true)?;
        let mut absolute = self.root.clone();
        for dir in path.parent().unwrap_or(Path::new("")).components() {
            absolute.push(dir);
            if create && !absolute.try_exists()? {
                fs::create_dir(&absolute)?;
            }
            check_entry(&absolute, true)?;
        }
        absolute.push(
            path.file_name()
                .ok_or_else(|| invalid("Missing note name."))?,
        );
        if !create {
            check_entry(&absolute, false)?;
        }
        Ok(absolute)
    }

    pub fn read(&self, path: &Path) -> io::Result<Note> {
        let absolute = self.checked_path(path, false)?;
        Ok(Note::from_disk(path, fs::read_to_string(absolute)?))
    }

    pub fn location(&self, note: Option<&Path>) -> io::Result<PathBuf> {
        if let Some(path) = note {
            self.checked_path(path, false)
        } else {
            check_entry(&self.root, true)?;
            Ok(self.root.clone())
        }
    }

    pub fn create(&mut self, name: &str, content: Option<&str>) -> io::Result<Note> {
        self.create_with(new_path(name)?, |_, _| {
            Ok(content.unwrap_or_default().to_owned())
        })
    }

    pub fn create_with(
        &mut self,
        path: PathBuf,
        content: impl FnOnce(&Vault, &Path) -> io::Result<String>,
    ) -> io::Result<Note> {
        let absolute = self.checked_path(&path, true)?;
        // Reject collisions before importing any attachments. The final
        // no-clobber persist still protects against concurrent creation.
        if absolute.try_exists()? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "A file with that name already exists.",
            ));
        }
        let folder = absolute.parent().unwrap();
        #[cfg(unix)]
        let mut file = {
            use std::os::unix::fs::PermissionsExt;
            tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o666))
                .tempfile_in(folder)?
        };
        #[cfg(not(unix))]
        let mut file = NamedTempFile::new_in(folder)?;
        let raw = content(self, &path)?;
        file.write_all(raw.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist_noclobber(absolute).map_err(|e| e.error)?;
        if let Err(index) = self.files.binary_search(&path) {
            self.files.insert(index, path.clone());
        }
        Ok(Note::from_disk(&path, raw))
    }

    pub fn rename(&mut self, from: &Path, to: &Path, open: Option<&Note>) -> io::Result<()> {
        if from.parent() != to.parent() || !is_markdown(to) {
            return Err(invalid("Rename the file within its current folder."));
        }
        let source = self.checked_path(from, false)?;
        let destination = self.checked_path(to, true)?;
        let locked = lock_file(&source)?;
        check_current(&source, &locked, open)?;
        rename_new(&source, &destination).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                invalid("A file with that name already exists. Choose another name.")
            } else {
                error
            }
        })?;
        if let Ok(index) = self.files.binary_search_by(|p| p.as_path().cmp(from)) {
            self.files.remove(index);
            if let Err(index) = self.files.binary_search_by(|p| p.as_path().cmp(to)) {
                self.files.insert(index, to.to_owned());
            }
        }
        Ok(())
    }

    pub fn save(&self, note: &mut Note) -> io::Result<()> {
        let absolute = self.checked_path(&note.path, false)?;
        let original = lock_file(&absolute)?;
        let permissions = original.as_file().metadata()?.permissions();
        if permissions.readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "This file is read-only.",
            ));
        }
        let data = note.encode(&note.text);
        let mut temp = NamedTempFile::new_in(absolute.parent().expect("validated file path"))?;
        temp.write_all(data.as_bytes())?;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        copy_metadata(original.as_file(), temp.as_file())?;
        temp.as_file().set_permissions(permissions)?;
        temp.as_file().sync_all()?;
        check_current(&absolute, &original, Some(note))?;
        temp.persist(absolute)?;
        note.original = blake3::hash(data.as_bytes());
        Ok(())
    }

    fn relative_target(source: &Path, target: &str, wiki: bool) -> io::Result<PathBuf> {
        let target = target.split('#').next().unwrap_or_default().trim();
        let decoded = percent_decode_str(target)
            .decode_utf8()
            .map_err(|_| invalid("The link contains invalid UTF-8."))?;
        let target = if wiki { target } else { &decoded };
        if target.is_empty() || target.contains([':', '\\', '\0']) || target.starts_with('/') {
            return Err(invalid("Only local notes inside this vault can be opened."));
        }
        let mut relative = source.parent().unwrap_or(Path::new("")).to_owned();
        for part in Path::new(target).components() {
            match part {
                Component::Normal(name) if !name.as_encoded_bytes().starts_with(b".") => {
                    relative.push(name)
                }
                Component::CurDir => {}
                Component::ParentDir if relative.pop() => {}
                _ => {
                    return Err(invalid(
                        "This link leaves the vault or points to a hidden file.",
                    ));
                }
            }
        }

        Ok(relative)
    }

    // Resolve an explicit file without indexing an entire external folder.
    pub fn linked_file(&self, source: &Path, target: &str, wiki: bool) -> io::Result<PathBuf> {
        let relative = Self::relative_target(source, target, wiki)?;
        if is_markdown(&relative) {
            return self.checked_path(&relative, false);
        }
        match self.checked_path(&relative.with_added_extension("md"), false) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.checked_path(&relative.with_added_extension("markdown"), false)
            }
            result => result,
        }
    }

    pub fn image_path(&self, source: &Path, target: &str, wiki: bool) -> io::Result<PathBuf> {
        let path = Self::relative_target(source, target, wiki)?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if !matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg") {
            return Err(invalid("Choose a PNG or JPEG image."));
        }
        let absolute = match self.checked_file(&path, false) {
            Err(e) if wiki && e.kind() == io::ErrorKind::NotFound => {
                self.checked_file(Path::new(target), false)?
            }
            other => other?,
        };
        Ok(absolute)
    }

    pub fn image_file(&self, source: &Path, target: &str, wiki: bool) -> io::Result<File> {
        File::open(self.image_path(source, target, wiki)?)
    }

    pub fn attach(&self, note: &Path, bytes: &[u8], extension: &str) -> io::Result<String> {
        self.checked_path(note, false)?;
        self.store_attachment(note, bytes, extension)
    }

    pub fn store_attachment(
        &self,
        note: &Path,
        bytes: &[u8],
        extension: &str,
    ) -> io::Result<String> {
        let digest = blake3::hash(bytes).to_hex();
        let link = format!("Attachments/{}.{}", &digest[..20], extension);
        let path = note.parent().unwrap_or(Path::new("")).join(&link);
        let absolute = self.checked_file(&path, true)?;
        let mut temp = NamedTempFile::new_in(absolute.parent().unwrap())?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        if let Err(e) = temp.persist_noclobber(&absolute) {
            if e.error.kind() != io::ErrorKind::AlreadyExists {
                return Err(e.error);
            }
            let mut existing = File::open(self.checked_file(&path, false)?)?;
            let mut hash = blake3::Hasher::new();
            io::copy(&mut existing, &mut hash)?;
            if hash.finalize().to_hex() != digest {
                return Err(invalid("An attachment with this name already exists."));
            }
        }
        Ok(link)
    }

    pub fn resolve(&self, source: &Path, target: &str, wiki: bool) -> io::Result<PathBuf> {
        let target = target.split('#').next().unwrap_or_default().trim();
        let relative = Self::relative_target(source, target, wiki)?;
        let lookup = |candidate: &Path| {
            if is_markdown(candidate) {
                self.files
                    .binary_search_by(|p| p.as_path().cmp(candidate))
                    .ok()
                    .map(|index| &self.files[index])
            } else {
                ["md", "markdown"].iter().find_map(|ext| {
                    self.files
                        .binary_search(&candidate.with_added_extension(ext))
                        .ok()
                        .map(|index| &self.files[index])
                })
            }
        };
        if let Some(path) = lookup(&relative) {
            return Ok(path.clone());
        }
        if wiki {
            let path = Path::new(target);
            if let Some(found) = lookup(path) {
                return Ok(found.clone());
            }
            if path.components().count() == 1 {
                let mut matching = self.files.iter().filter(|file| {
                    if is_markdown(path) {
                        file.file_name() == path.file_name()
                    } else {
                        file.file_stem() == path.file_name()
                    }
                });
                if let Some(found) = matching.next() {
                    if matching.next().is_some() {
                        return Err(invalid(format!(
                            "Several notes match “{target}”. Include a folder in the link."
                        )));
                    }
                    return Ok(found.clone());
                }
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("No note found for “{target}”."),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_is_lazy_and_filters_unrelated_entries() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "Hello.MD",
            ".hidden.md",
            "README",
            "note.markdown",
            "pic.png",
        ] {
            fs::write(dir.path().join(name), [0xff]).unwrap();
        }
        fs::create_dir(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join(".git/Secret.md"), "").unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        assert_eq!(
            vault.files,
            [Path::new("Hello.MD"), Path::new("note.markdown")]
        );
        assert!(vault.read(&vault.files[0]).is_err());
    }

    #[test]
    fn creates_without_overwriting_and_preserves_disk_format() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let path = Path::new("旅/Idea.md");
        let original = "\u{feff}# Idea\r\n\r\n";
        vault.create("旅/Idea", Some(original)).unwrap();
        assert!(vault.create("旅/Idea.md", None).is_err());
        assert_eq!(vault.files, [path]);
        let mut note = vault.read(path).unwrap();
        assert_eq!(note.text, "# Idea\n\n");
        note.text.push_str("日\n");
        vault.save(&mut note).unwrap();
        vault.save(&mut note).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join(path)).unwrap(),
            format!("{original}日\r\n")
        );
        assert_eq!(fs::read_dir(dir.path().join("旅")).unwrap().count(), 1);
    }

    #[test]
    fn detects_edits_and_deletions_instead_of_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let mut note = vault.create("Note", Some("first")).unwrap();
        note.text = "draft".to_owned();
        let path = dir.path().join("Note.md");
        fs::write(&path, "other").unwrap();
        assert!(vault.save(&mut note).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "other");
        fs::remove_file(&path).unwrap();
        assert!(vault.save(&mut note).is_err());
        assert!(!path.exists());
        assert_eq!(note.text, "draft");
    }

    #[test]
    fn simultaneous_saves_never_both_replace_the_same_revision() {
        use std::sync::Barrier;
        let root = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(root.path()).unwrap();
        let path = vault.create("Shared", Some("base")).unwrap().path;
        let barrier = Barrier::new(2);
        let save = |draft: &str| {
            let other = Vault::open(root.path()).unwrap();
            let mut note = other.read(&path).unwrap();
            note.text = draft.repeat(100_000);
            barrier.wait();
            (other.save(&mut note), note.text)
        };
        let (a, b) = std::thread::scope(|s| {
            let writer = s.spawn(|| save("a"));
            let second = save("b");
            (writer.join().unwrap(), second)
        });
        assert_ne!(a.0.is_ok(), b.0.is_ok());
        assert_eq!(
            vault.read(&path).unwrap().text,
            if a.0.is_ok() { a.1 } else { b.1 }
        );
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_lock_on_a_replaced_file_does_not_authorize_overwriting_its_successor() {
        let root = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(root.path()).unwrap();
        let mut note = vault.create("Shared", Some("base")).unwrap();
        let path = root.path().join(&note.path);
        let old = Handle::from_path(path.clone()).unwrap();
        note.text = "first save".into();
        vault.save(&mut note).unwrap();
        assert!(check_current(&path, &old, None).is_err());
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn atomic_save_preserves_user_metadata() {
        use rustix::fs::{XattrFlags, getxattr, setxattr};
        let root = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(root.path()).unwrap();
        let mut note = vault.create("Tagged", None).unwrap();
        let path = root.path().join(&note.path);
        let attr = if cfg!(target_os = "macos") {
            "com.apple.metadata:_kMDItemUserTags"
        } else {
            "user.tags"
        };
        let value = b"bplist00\0\x01\xff";
        match setxattr(&path, attr, value, XattrFlags::empty()) {
            Err(rustix::io::Errno::NOTSUP) => return,
            result => result.unwrap(),
        }
        note.text.push_str("edited");
        vault.save(&mut note).unwrap();
        let mut bytes = [0; 128];
        let len = getxattr(&path, attr, &mut bytes[..]).unwrap();
        assert_eq!(&bytes[..len], value);
    }

    #[test]
    fn links_are_local_and_prefer_sibling_notes() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        for name in [
            "Index",
            "Doc/Index",
            "Doc/Next up",
            "Work/A",
            "Side/A",
            "Side/B.markdown",
        ] {
            vault.create(name, None).unwrap();
        }
        let source = Path::new("Doc/Start.md");
        for (link, wiki, expected) in [
            ("Index", true, "Doc/Index.md"),
            ("Next%20up.md#part", false, "Doc/Next up.md"),
            ("../Index.md", false, "Index.md"),
            ("Side/A", true, "Side/A.md"),
            ("B", true, "Side/B.markdown"),
        ] {
            assert_eq!(
                vault.resolve(source, link, wiki).unwrap(),
                Path::new(expected)
            );
        }
        for link in [
            "A",
            "none",
            "../../Index",
            "/Index.md",
            "https://site",
            "C:\\Index",
        ] {
            assert!(vault.resolve(source, link, true).is_err(), "{link}");
        }
        assert!(vault.resolve(source, "B", false).is_err());
        assert!(
            vault
                .resolve(source, "%2e%2e/%2e%2e/Index.md", false)
                .is_err()
        );
    }

    #[test]
    fn creation_cannot_leave_vault() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        for name in [
            "",
            ".",
            "../No",
            "a/../x",
            ".git/config",
            "/x",
            "C:\\x",
            "a//b",
        ] {
            assert!(vault.create(name, None).is_err(), "{name}");
        }
        assert!(vault.files.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_skipped_and_rechecked() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let mut note = vault.create("Notes/file", None).unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("file.md"), "outside").unwrap();
        fs::rename(dir.path().join("Notes"), dir.path().join("Moved")).unwrap();
        symlink(outside.path(), dir.path().join("Notes")).unwrap();
        assert!(vault.read(&note.path).is_err());
        assert!(vault.save(&mut note).is_err());
        assert!(vault.create("Notes/New", None).is_err());
        assert!(
            vault
                .rename(&note.path, Path::new("Notes/New.md"), None)
                .is_err()
        );
        assert!(!outside.path().join("New.md").exists());
        vault.refresh().unwrap();
        assert_eq!(vault.files, [Path::new("Moved/file.md")]);
    }
}
