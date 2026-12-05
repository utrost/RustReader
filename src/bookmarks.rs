use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Place {
    Passage {
        spine: String,
        offset: usize,
        figure: Option<usize>,
    },
    Page(usize),
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub name: String,
    pub place: Place,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reference: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boxes: Vec<[f32; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing_boxes: Option<Vec<[f32; 4]>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fragments: Vec<reader_core::extraction::quote::Fragment>,
}

impl Bookmark {
    pub fn new(name: String, place: Place) -> Self {
        Self {
            name,
            place,
            quote: String::new(),
            note: String::new(),
            reference: String::new(),
            boxes: Vec::new(),
            facing_boxes: None,
            fragments: Vec::new(),
        }
    }

    pub fn quotation(place: Place, quote: String) -> Self {
        let label = quote
            .trim()
            .lines()
            .next()
            .unwrap_or("Highlight")
            .chars()
            .take(55)
            .collect();
        Self {
            quote,
            ..Self::new(label, place)
        }
    }

    pub fn page_boxes(&self, page: usize) -> &[[f32; 4]] {
        let Place::Page(first) = self.place else {
            return &[];
        };
        if page == first {
            &self.boxes
        } else if first.checked_add(1) == Some(page) {
            self.facing_boxes.as_deref().unwrap_or_default()
        } else {
            &[]
        }
    }

    pub fn facing_page(&self) -> Option<usize> {
        match self.place {
            Place::Page(first) if self.facing_boxes.is_some() => first.checked_add(1),
            _ => None,
        }
    }

    pub fn annotated(&self) -> bool {
        !self.quote.is_empty() || !self.note.is_empty()
    }

    pub fn range(&self, spine: &str, text: &str) -> Option<std::ops::Range<usize>> {
        let Place::Passage {
            spine: id, offset, ..
        } = &self.place
        else {
            return None;
        };
        if !self.fragments.is_empty() {
            let part = self.fragments.iter().find(|f| f.spine == spine)?;
            let excerpt = self.quote.get(part.quote.clone())?;
            let range = part.offset..part.offset.checked_add(excerpt.len())?;
            return (text.get(range.clone()) == Some(excerpt)).then_some(range);
        }
        if id != spine || self.quote.is_empty() {
            return None;
        }
        let range = *offset..offset.checked_add(self.quote.len())?;
        (text.get(range.clone()) == Some(self.quote.as_str())).then_some(range)
    }
}

pub struct Entry {
    pub path: PathBuf,
    pub bookmark: Bookmark,
}

#[derive(Default)]
struct Listing {
    entries: Vec<Entry>,
    unreadable: usize,
}

pub struct Bookmarks {
    directory: PathBuf,
    pub entries: Vec<Entry>,
    pub unreadable: usize,
    reading: Option<mpsc::Receiver<io::Result<Listing>>>,
    changed_during_read: bool,
}

impl Bookmarks {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            entries: Vec::new(),
            unreadable: 0,
            reading: None,
            changed_during_read: false,
        }
    }

    pub fn loading(&self) -> bool {
        self.reading.is_some()
    }

    pub fn refresh(&mut self, ctx: &Context) {
        if self.loading() {
            return;
        }
        let directory = self.directory.clone();
        let wake = ctx.clone();
        let (send, recv) = mpsc::channel();
        self.reading = Some(recv);
        self.changed_during_read = false;
        std::thread::spawn(move || {
            let _ = send.send(Self::read(&directory));
            wake.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &Context) -> io::Result<()> {
        let Some(job) = &self.reading else {
            return Ok(());
        };
        let result = match job.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(io::Error::other("Bookmark reader stopped"))
            }
        };
        self.reading = None;
        if self.changed_during_read {
            self.refresh(ctx);
        } else {
            let listing = result?;
            self.entries = listing.entries;
            self.unreadable = listing.unreadable;
        }
        Ok(())
    }

    fn read(directory: &Path) -> io::Result<Listing> {
        let files = match fs::read_dir(directory) {
            Ok(files) => files,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Listing::default()),
            Err(e) => return Err(e),
        };
        let mut listing = Listing::default();
        for file in files {
            let path = file?.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let bytes = match fs::read(&path) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => {
                    listing.unreadable += 1;
                    continue;
                }
            };
            match serde_json::from_slice(&bytes) {
                Ok(bookmark) => listing.entries.push(Entry { path, bookmark }),
                Err(_) => listing.unreadable += 1,
            }
        }
        listing.entries.sort_by(Self::order);
        Ok(listing)
    }

    fn order(a: &Entry, b: &Entry) -> std::cmp::Ordering {
        a.bookmark
            .name
            .cmp(&b.bookmark.name)
            .then(a.path.cmp(&b.path))
    }

    fn insert(&mut self, path: PathBuf, bookmark: Bookmark) {
        let entry = Entry { path, bookmark };
        let index = self
            .entries
            .partition_point(|other| Self::order(other, &entry).is_lt());
        self.entries.insert(index, entry);
        self.changed_during_read = true;
    }

    pub fn add(&mut self, bookmark: Bookmark) -> io::Result<()> {
        fs::create_dir_all(&self.directory)?;
        let temp = tempfile::Builder::new()
            .prefix("mark-")
            .tempfile_in(&self.directory)?;
        serde_json::to_writer(temp.as_file(), &bookmark)?;
        let path = temp.path().with_extension("json");
        temp.persist_noclobber(&path)?;
        self.insert(path, bookmark);
        Ok(())
    }

    pub fn update(&mut self, path: &Path, bookmark: &Bookmark) -> io::Result<()> {
        fs::metadata(path)?;
        let temp = tempfile::NamedTempFile::new_in(&self.directory)?;
        serde_json::to_writer(temp.as_file(), bookmark)?;
        temp.persist(path)?;
        self.entries.retain(|entry| entry.path != path);
        self.insert(path.to_owned(), bookmark.clone());
        Ok(())
    }

    pub fn remove(&mut self, path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => (),
        }
        self.entries.retain(|entry| entry.path != path);
        self.changed_during_read = true;
        Ok(())
    }

    pub fn markdown(
        &self,
        title: &str,
        fields: &reader_core::Fields,
        location: impl Fn(&Place) -> (usize, usize, String),
    ) -> String {
        let title = fields
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("title"))
            .map_or(title, |(_, v)| v.as_str());
        let mut output = format!("# {}\n\n", title.replace(['\r', '\n'], " "));
        for (_, name) in fields.iter().filter(|(k, _)| {
            ["creator", "author", "writer"]
                .iter()
                .any(|key| k.eq_ignore_ascii_case(key))
        }) {
            let _ = writeln!(output, "{name}\n");
        }
        let mut notes: Vec<_> = self
            .entries
            .iter()
            .map(|e| &e.bookmark)
            .filter(|m| m.annotated())
            .map(|mark| (location(&mark.place), mark))
            .collect();
        notes.sort_by_key(|((section, offset, _), _)| (*section, *offset));
        for ((_, _, label), mark) in notes {
            let _ = writeln!(output, "## {}\n", mark.name.replace(['\r', '\n'], " "));
            if mark.reference.is_empty() {
                let _ = writeln!(output, "{label}\n");
            } else if let Place::Passage {
                offset,
                figure: None,
                ..
            } = &mark.place
            {
                let _ = writeln!(output, "{} (Text offset {offset})\n", mark.reference);
            } else {
                let _ = writeln!(output, "{}\n", mark.reference);
            }
            if !mark.quote.is_empty() {
                for line in mark.quote.lines() {
                    let _ = writeln!(output, "> {line}");
                }
                output.push('\n');
            }
            if !mark.note.is_empty() {
                let _ = writeln!(output, "{}\n", mark.note);
            }
        }
        output
    }
}

pub fn directory(position: &Path) -> PathBuf {
    position.with_extension("bookmarks")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn highlights_address_the_exact_occurrence_and_survive_an_unreadable_neighbour() {
        let text = "Über den Fluß. Über den Fluß.";
        let offset = text.rfind("Über").unwrap();
        let mut mark = Bookmark::quotation(
            Place::Passage {
                spine: "ufer".into(),
                offset,
                figure: None,
            },
            "Über den Fluß".into(),
        );
        mark.note = "Zweites Vorkommen".into();
        mark.reference = "Kapitel 2 · Paragraph 1".into();
        assert_eq!(
            mark.range("ufer", text),
            Some(offset..offset + mark.quote.len())
        );
        assert!(mark
            .range("ufer", &text.replacen("den", "einen", 1))
            .is_none());
        let tmp = tempfile::tempdir().unwrap();
        let mut marks = Bookmarks::new(tmp.path().join("marks"));
        marks.add(mark).unwrap();
        fs::write(marks.directory.join("broken.json"), "{").unwrap();
        let listing = Bookmarks::read(&marks.directory).unwrap();
        assert_eq!((listing.entries.len(), listing.unreadable), (1, 1));
        let md = marks.markdown(
            "Flussbuch",
            &vec![("creator".into(), "Lena Müller".into())],
            |_| (1, offset, "Kapitel 2".into()),
        );
        for expected in [
            "# Flussbuch",
            "Lena Müller",
            "Kapitel 2 · Paragraph 1 (Text offset",
            "> Über den Fluß",
            "Zweites Vorkommen",
        ] {
            assert!(md.contains(expected));
        }
    }

    #[test]
    fn separate_windows_can_add_and_edit_independent_marks() {
        let temp = tempfile::tempdir().unwrap();
        let directory = directory(&temp.path().join("book.json"));
        let mut first = Bookmarks::new(directory.clone());
        let mut second = Bookmarks::new(directory);
        for (window, page) in [(&mut first, 3), (&mut second, 4)] {
            window
                .add(Bookmark::new(format!("Seite {page}"), Place::Page(page)))
                .unwrap();
        }
        let entry = &first.entries[0];
        let mut renamed = entry.bookmark.clone();
        renamed.name = "Übersicht".into();
        first.update(&entry.path.clone(), &renamed).unwrap();
        first.entries = Bookmarks::read(&first.directory).unwrap().entries;
        assert_eq!(first.entries.len(), 2);
        second.remove(&second.entries[0].path.clone()).unwrap();
        first.entries = Bookmarks::read(&first.directory).unwrap().entries;
        assert_eq!(first.entries.len(), 1);
        assert_eq!(first.entries[0].bookmark.place, Place::Page(3));
        assert_eq!(first.entries[0].bookmark.name, "Übersicht");
    }
}
