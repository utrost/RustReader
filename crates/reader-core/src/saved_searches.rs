//! Explicitly saved searches for one book. A reader opening a book never needs this file.
use crate::{
    search::{Options, SearchQuery},
    Result,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    ops::Range,
    path::Path,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSearch {
    pub query: String,
    pub options: Options,
    pub scope: Option<Range<usize>>,
}
impl SavedSearch {
    pub fn available(&self, count: usize) -> bool {
        self.scope
            .as_ref()
            .is_none_or(|r| r.start < r.end && r.end <= count)
    }
    pub fn description(&self, pdf: bool) -> String {
        let unit = if pdf { "Page" } else { "Chapter" };
        let mut label = match &self.scope {
            None => "Entire book".into(),
            Some(r) if r.len() == 1 => format!("{unit} {}", r.end),
            Some(r) => format!("{unit}s {}–{}", r.start.saturating_add(1), r.end),
        };
        for (on, name) in [
            (self.options.regex, "Regular expression"),
            (self.options.match_case, "Match case"),
            (self.options.whole_words, "Whole words"),
        ] {
            if on {
                label.push_str(" · ");
                label.push_str(name);
            }
        }
        label
    }
}
pub fn list(path: &Path) -> Result<Vec<SavedSearch>> {
    match File::open(path) {
        Ok(f) => serde_json::from_reader(io::BufReader::new(f))
            .map_err(|e| format!("Could not read saved searches: {e}")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("Could not open saved searches: {e}")),
    }
}
pub fn update(path: &Path, search: SavedSearch, add: bool) -> Result<Vec<SavedSearch>> {
    if add {
        if search.query.trim().is_empty() {
            return Err("Enter a search to save.".into());
        }
        SearchQuery::with_options(&search.query, search.options)?;
    }
    let dir = path.parent().ok_or("Missing saved-search directory")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // Two windows may independently edit the same book's saved searches.
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path.with_extension("lock"))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let mut entries = list(path)?;
    if add {
        if entries.contains(&search) {
            return Ok(entries);
        }
        entries.insert(0, search);
    } else {
        entries.retain(|s| s != &search);
    }
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut temp, &entries).map_err(|e| e.to_string())?;
    temp.flush()
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.to_string())?;
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_queries_keep_their_own_filter_and_scope() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("book.searches.json");
        let first = SavedSearch {
            query: "Gärten".into(),
            options: Options::default(),
            scope: None,
        };
        let second = SavedSearch {
            options: Options {
                regex: true,
                match_case: true,
                whole_words: false,
            },
            scope: Some(1..3),
            ..first.clone()
        };
        assert!(list(&path).unwrap().is_empty());
        std::thread::scope(|s| {
            for q in [&first, &second] {
                s.spawn(|| update(&path, q.clone(), true).unwrap());
            }
        });
        assert_eq!(update(&path, second.clone(), true).unwrap().len(), 2);
        assert!(second.available(3) && !second.available(2));
        assert_eq!(
            second.description(true),
            "Pages 2–3 · Regular expression · Match case"
        );
        assert_eq!(update(&path, first, false).unwrap(), [second.clone()]);
        assert!(update(
            &path,
            SavedSearch {
                query: "(".into(),
                ..second.clone()
            },
            true
        )
        .is_err());
        assert_eq!(list(&path).unwrap(), [second]);
    }
}
