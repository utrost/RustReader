use crate::file_state;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Book {
    #[serde(with = "stored_path")]
    pub path: PathBuf,
    pub title: String,
    identity: String,
    state: String,
}

// Keep ordinary filenames readable in JSON and retain native filenames losslessly.
mod stored_path {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::{
        ffi::OsString,
        path::{Path, PathBuf},
    };

    pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        match path.to_str() {
            Some(text) => serializer.serialize_str(text),
            None => path.as_os_str().serialize(serializer),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Text(String),
            Native(OsString),
        }
        Ok(match Stored::deserialize(deserializer)? {
            Stored::Text(text) => text.into(),
            Stored::Native(name) => name.into(),
        })
    }
}

fn history(dir: &Path) -> PathBuf {
    dir.with_file_name("recent-books.json")
}
pub fn read(dir: &Path) -> io::Result<Vec<Book>> {
    match fs::read(history(dir)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}
impl Book {
    pub fn new(path: &Path, title: &str, identity: String, state: &Path) -> Self {
        Self {
            path: path.into(),
            title: title.into(),
            identity,
            state: state
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
        }
    }
    pub fn location(&self, dir: &Path) -> Option<String> {
        if self.state.len() != 64 || !self.state.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let bytes = fs::read(dir.join(format!("{}.json", self.state))).ok()?;
        let pos: crate::Position = serde_json::from_slice(&bytes).ok()?;
        Some(if self.path.extension()?.eq_ignore_ascii_case("epub") {
            format!("Chapter {}", pos.chapter.saturating_add(1))
        } else {
            format!("Page {}", pos.page.saturating_add(1))
        })
    }

    pub fn same_file(&self, other: &Self) -> bool {
        self.identity == other.identity
    }

    pub fn identifies(&self, id: Option<&str>) -> bool {
        id == Some(self.identity.as_str())
    }

    pub fn current(self, dir: &Path) -> Result<Self, String> {
        if self.matches(&self.path) {
            return Ok(self);
        }
        if let Some(current) = read(dir)
            .unwrap_or_default()
            .into_iter()
            .find(|b| b.state == self.state && b.matches(&b.path))
        {
            return Ok(current);
        }
        Err("The book moved or changed. Use Open book to choose its current file.".into())
    }

    pub fn matches(&self, path: &Path) -> bool {
        File::open(path)
            .and_then(|f| file_state::identity(&f))
            .is_ok_and(|id| id == self.identity)
    }
    pub fn remember(&self, dir: &Path) -> io::Result<()> {
        update(dir, |books| {
            // An older window may still hold the title and path from before a rename.
            let current = books
                .iter()
                .find(|b| (b.state == self.state || b.identity == self.identity) && *b != self)
                .filter(|b| !self.matches(&self.path) && b.matches(&b.path))
                .unwrap_or(self)
                .clone();
            books.retain(|b| b.identity != self.identity && b.state != self.state);
            books.insert(0, current);
            books.truncate(10);
            true
        })
    }
}

fn update(dir: &Path, change: impl FnOnce(&mut Vec<Book>) -> bool) -> io::Result<()> {
    let path = history(dir);
    fs::create_dir_all(dir)?;
    let _lock = file_state::lock_file(path.with_extension("lock"))?;
    let mut books = read(dir)?;
    if change(&mut books) {
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        serde_json::to_writer(&mut tmp, &books)?;
        tmp.flush()?;
        tmp.persist(path)?;
    }
    Ok(())
}

pub fn renamed(dir: &Path, source: &Path, destination: &Path, id: &str) -> io::Result<()> {
    update(dir, |books| {
        let Some(book) = books
            .iter_mut()
            .find(|b| b.identity == id && b.path == source)
        else {
            return false;
        };
        if Some(std::ffi::OsStr::new(&book.title)) == source.file_name() {
            book.title = destination
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into();
        }
        book.path = destination.into();
        true
    })
}
// Reuse a known reading position only when the opened file still has its original
// filesystem identity and sampled contents. This never searches a book folder.
pub fn route(dir: &Path, path: &Path, id: &str, tabs: &[Book]) -> io::Result<()> {
    let _lock = file_state::lock(&dir.join("recent"))?;
    let books = read(dir)?;
    let valid = |b: &&Book| b.state.len() == 64 && b.state.bytes().all(|c| c.is_ascii_hexdigit());
    let states = || books.iter().chain(tabs).filter(valid);
    if let Some(book) = states().find(|b| b.identity == id) {
        if book.path != path {
            if file_state::position(dir, &book.path) == dir.join(format!("{}.json", book.state)) {
                file_state::write_link(dir, &book.path, vec![id.into()], &book.state)?;
            }
            file_state::write_link(dir, path, vec![id.into()], &book.state)?;
        }
    } else if let Some(prior) = states().find(|b| b.path == path) {
        if !file_state::accepts(dir, path, id)
            && file_state::position(dir, path) == dir.join(format!("{}.json", prior.state))
        {
            file_state::write_link(dir, path, vec![prior.identity.clone()], &prior.state)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_rename_keeps_state_even_when_the_old_name_is_reused() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("positions");
        let a = tmp.path().join("first.pdf");
        let b = tmp.path().join("renamed.pdf");
        fs::write(&a, b"first").unwrap();
        let id = file_state::identity(&File::open(&a).unwrap()).unwrap();
        let state = file_state::position(&dir, &a);
        let first = Book::new(&a, "First", id.clone(), &state);
        first.remember(&dir).unwrap();
        fs::rename(&a, &b).unwrap();
        fs::write(&a, b"different").unwrap();
        assert!(first.clone().current(&dir).is_err());
        assert!(!first.matches(&a));
        assert!(first.matches(&b));
        let replacement = file_state::identity(&File::open(&a).unwrap()).unwrap();
        route(&dir, &a, &replacement, &[]).unwrap();
        let other = file_state::position(&dir, &a);
        assert_ne!(other, state);
        Book::new(&a, "Replacement", replacement, &other)
            .remember(&dir)
            .unwrap();
        route(&dir, &b, &id, &[]).unwrap();
        assert_eq!(file_state::position(&dir, &b), state);
        assert_ne!(file_state::position(&dir, &a), state);
        Book::new(&b, "First", id, &state).remember(&dir).unwrap();
        let stored = read(&dir).unwrap();
        assert_eq!(stored.len(), 2);
        assert_eq!(file_state::position(&dir, &a), other);
        assert_eq!(stored[0].path, b);
        assert_eq!(first.clone().current(&dir).unwrap().path, b);
        first.remember(&dir).unwrap();
        assert_eq!(read(&dir).unwrap()[0].path, b);
    }

    #[test]
    fn editor_rename_updates_recent_entry_before_any_reopen() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("positions");
        let before = tmp.path().join("old.pdf");
        let after = tmp.path().join("new.pdf");
        fs::write(&before, b"book").unwrap();
        let id = file_state::identity(&File::open(&before).unwrap()).unwrap();
        let state = file_state::position(&dir, &before);
        Book::new(&before, "old.pdf", id.clone(), &state)
            .remember(&dir)
            .unwrap();
        file_state::rename(&before, &after, &state, &id).unwrap();
        let books = read(&dir).unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].path, after);
        assert_eq!(books[0].title, "new.pdf");
    }

    #[cfg(unix)]
    #[test]
    fn native_filenames_round_trip() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("positions");
        let path = tmp
            .path()
            .join(OsString::from_vec(b"Name-\xff.pdf".to_vec()));
        let state = file_state::position(&dir, &path);
        Book::new(&path, "Title", "id".into(), &state)
            .remember(&dir)
            .unwrap();
        assert_eq!(read(&dir).unwrap()[0].path, path);
    }

    #[test]
    fn open_tab_recognizes_move_after_history_eviction() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("positions");
        let before = temp.path().join("before.pdf");
        let after = temp.path().join("after.pdf");
        fs::write(&before, b"book").unwrap();
        let id = file_state::identity(&File::open(&before).unwrap()).unwrap();
        let state = file_state::position(&dir, &before);
        let tab = Book::new(&before, "Book", id.clone(), &state);
        fs::rename(&before, &after).unwrap();
        route(&dir, &after, &id, &[tab]).unwrap();
        assert_eq!(file_state::position(&dir, &after), state);
    }

    #[test]
    fn only_ten_most_recent_entries_survive() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("positions");
        for i in 0..12 {
            let path = dir.join(format!("{i}.pdf"));
            Book::new(&path, "Book", i.to_string(), &path)
                .remember(&dir)
                .unwrap();
        }
        let items = read(&dir).unwrap();
        assert_eq!(items.len(), 10);
        assert_eq!(items[0].identity, "11");
        items[9].remember(&dir).unwrap();
        assert_eq!(read(&dir).unwrap()[0].identity, "2");
    }
}
