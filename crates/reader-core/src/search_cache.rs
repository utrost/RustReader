use crate::Result;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::UNIX_EPOCH,
};

// A fixed number of slots bounds total disk usage without scanning the collection.
const SLOTS: usize = 2048;
const MAX_TEXT: usize = 128 * 1024;
#[derive(Clone)]
pub struct SearchCache {
    directory: PathBuf,
    revision: [u8; 32],
}
impl SearchCache {
    pub fn open(path: &Path, root: &Path) -> Option<Self> {
        Self::from_metadata(
            path.as_os_str().as_encoded_bytes(),
            &path.metadata().ok()?,
            root,
        )
    }

    /// The caller can identify a book by a document-provider URI and stat its open descriptor.
    pub fn from_metadata(identity: &[u8], metadata: &fs::Metadata, root: &Path) -> Option<Self> {
        if !metadata.is_file() {
            return None;
        }
        let modified = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        let mut hash = Sha256::new();
        hash.update(identity);
        hash.update(metadata.len().to_le_bytes());
        hash.update(modified.as_nanos().to_le_bytes());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            hash.update(metadata.dev().to_le_bytes());
            hash.update(metadata.ino().to_le_bytes());
            hash.update(metadata.ctime().to_le_bytes());
            hash.update(metadata.ctime_nsec().to_le_bytes());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            hash.update(metadata.creation_time().to_le_bytes());
        }
        Some(Self {
            directory: root.join("search-text-v1"),
            revision: hash.finalize().into(),
        })
    }

    pub(crate) fn for_ocr(&self) -> Self {
        Self {
            directory: self.directory.with_file_name("ocr-pages-v1"),
            revision: self.revision,
        }
    }
    fn entry(&self, section: usize) -> (PathBuf, [u8; 32]) {
        let mut hash = Sha256::new();
        hash.update(self.revision);
        hash.update((section as u64).to_le_bytes());
        let key: [u8; 32] = hash.finalize().into();
        // Adjacent sections of one book occupy distinct slots until the cache wraps.
        let base = u16::from_le_bytes([self.revision[0], self.revision[1]]) as usize;
        let slot = (base + section % SLOTS) % SLOTS;
        let path = self.directory.join(slot.to_string());
        (path, key)
    }
    pub(crate) fn read(&self, section: usize) -> Option<String> {
        let (path, key) = self.entry(section);
        if let Ok(mut file) = fs::File::open(&path) {
            let mut header = [0; 64];
            let mut text = String::new();
            if file.read_exact(&mut header).is_ok()
                && header[..32] == key
                && file
                    .take(MAX_TEXT as u64 + 1)
                    .read_to_string(&mut text)
                    .is_ok()
                && text.len() <= MAX_TEXT
                && Sha256::digest(text.as_bytes())[..] == header[32..]
            {
                return Some(text);
            }
        }
        None
    }
    pub(crate) fn store(&self, section: usize, text: &str) {
        let (path, key) = self.entry(section);
        if text.len() <= MAX_TEXT && fs::create_dir_all(&self.directory).is_ok() {
            if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(&self.directory) {
                if tmp
                    .write_all(&key)
                    .and_then(|_| tmp.write_all(&Sha256::digest(text.as_bytes())))
                    .and_then(|_| tmp.write_all(text.as_bytes()))
                    .is_ok()
                {
                    let _ = tmp.persist(path);
                }
            }
        }
    }
    pub fn text(
        &self,
        section: usize,
        extract: impl FnOnce() -> Result<Arc<str>>,
    ) -> Result<Arc<str>> {
        if let Some(text) = self.read(section) {
            return Ok(text.into());
        }
        let text = extract()?;
        self.store(section, &text);
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reopens_reuses_and_invalidates() {
        let dir = tempfile::tempdir().unwrap();
        let book = dir.path().join("sample.epub");
        fs::write(&book, "old").unwrap();
        let open = || SearchCache::open(&book, dir.path()).unwrap();
        assert_eq!(&*open().text(4, || Ok("Grün".into())).unwrap(), "Grün");
        assert_eq!(&*open().text(4, || panic!("cache miss")).unwrap(), "Grün");
        let entry = fs::read_dir(open().directory)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let mut corrupt = fs::read(&entry).unwrap();
        corrupt.pop();
        fs::write(entry, corrupt).unwrap();
        assert_eq!(
            &*open().text(4, || Ok("recovered".into())).unwrap(),
            "recovered"
        );
        fs::write(&book, "new edition").unwrap();
        assert_eq!(
            &*open().text(4, || Ok("revised".into())).unwrap(),
            "revised"
        );
    }
}
