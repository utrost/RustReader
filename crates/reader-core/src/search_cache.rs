use crate::Result;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::UNIX_EPOCH,
};

// A fixed number of slots bounds total disk usage without scanning the collection.
const SLOTS: usize = 2048;
const MAX_TEXT: usize = 128 * 1024;
const LARGE_SLOTS: usize = 32;
const MAX_LARGE: usize = 2 * 1024 * 1024;
// An invalid UTF-8 byte in a small slot points to the long-chapter payload.
// The small slot keeps the checksum of that payload, including when OCR replaces it.
const INDIRECT: &[u8] = &[0xff];

#[cfg(windows)]
pub fn windows_file_index(file: &fs::File) -> std::io::Result<[u32; 3]> {
    use std::{mem::MaybeUninit, os::windows::io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let info = unsafe { info.assume_init() };
    Ok([
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ])
}

#[derive(Clone)]
pub struct SearchCache {
    directory: PathBuf,
    revision: [u8; 32],
    recent: Arc<Mutex<Option<(usize, Arc<str>)>>>,
}
impl SearchCache {
    pub fn open(path: &Path, root: &Path) -> Option<Self> {
        Self::from_file(
            path.as_os_str().as_encoded_bytes(),
            &fs::File::open(path).ok()?,
            root,
        )
    }

    /// The caller can identify a book by a document-provider URI and stat its open descriptor.
    pub fn from_file(identity: &[u8], file: &fs::File, root: &Path) -> Option<Self> {
        let metadata = file.metadata().ok()?;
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
            if metadata.ino() == 0 || metadata.nlink() == 0 {
                return None;
            }
            hash.update(metadata.dev().to_le_bytes());
            hash.update(metadata.ino().to_le_bytes());
            hash.update(metadata.ctime().to_le_bytes());
            hash.update(metadata.ctime_nsec().to_le_bytes());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            hash.update(metadata.creation_time().to_le_bytes());
            for part in windows_file_index(file).ok()? {
                hash.update(part.to_le_bytes());
            }
            use std::{
                mem::{size_of, MaybeUninit},
                os::windows::io::AsRawHandle,
            };
            use windows_sys::Win32::Storage::FileSystem::{
                FileBasicInfo, GetFileInformationByHandleEx, FILE_BASIC_INFO,
            };
            let mut basic = MaybeUninit::<FILE_BASIC_INFO>::uninit();
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    FileBasicInfo,
                    basic.as_mut_ptr().cast(),
                    size_of::<FILE_BASIC_INFO>() as u32,
                )
            };
            if ok == 0 {
                return None;
            }
            hash.update(unsafe { basic.assume_init() }.ChangeTime.to_le_bytes());
        }
        Some(Self {
            directory: root.join("search-text-v1"),
            revision: hash.finalize().into(),
            recent: Default::default(),
        })
    }

    pub fn revision(&self) -> [u8; 32] {
        self.revision
    }
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub(crate) fn for_ocr(&self) -> Self {
        Self {
            directory: self.directory.with_file_name("ocr-pages-v1"),
            revision: self.revision,
            recent: Default::default(),
        }
    }
    pub(crate) fn available(&self) -> bool {
        self.directory.is_dir()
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
    fn large_slot(&self, key: &[u8; 32]) -> PathBuf {
        let n = u16::from_le_bytes([key[0], key[1]]) as usize % LARGE_SLOTS;
        self.directory.join(format!("long-{n}"))
    }

    pub(crate) fn read(&self, section: usize) -> Option<String> {
        let (path, key) = self.entry(section);
        let mut file = fs::File::open(path).ok()?;
        let mut header = [0; 64];
        file.read_exact(&mut header).ok()?;
        if header[..32] != key {
            return None;
        }
        let mut data = Vec::new();
        file.take(MAX_TEXT as u64 + 1).read_to_end(&mut data).ok()?;
        if data == INDIRECT {
            data.clear();
            fs::File::open(self.large_slot(&key))
                .ok()?
                .take(MAX_LARGE as u64 + 1)
                .read_to_end(&mut data)
                .ok()?;
            if data.len() > MAX_LARGE {
                return None;
            }
        } else if data.len() > MAX_TEXT {
            return None;
        }
        if Sha256::digest(&data)[..] != header[32..] {
            return None;
        }
        String::from_utf8(data).ok()
    }

    pub(crate) fn store(&self, section: usize, text: &str) {
        if text.len() > MAX_LARGE || fs::create_dir_all(&self.directory).is_err() {
            return;
        }
        let (path, key) = self.entry(section);
        let write = |path, parts: &[&[u8]]| -> std::io::Result<()> {
            let mut tmp = tempfile::NamedTempFile::new_in(&self.directory)?;
            for part in parts {
                tmp.write_all(part)?;
            }
            tmp.persist(path)?;
            Ok(())
        };
        let payload = if text.len() > MAX_TEXT {
            if write(self.large_slot(&key), &[text.as_bytes()]).is_err() {
                return;
            }
            INDIRECT
        } else {
            text.as_bytes()
        };
        let _ = write(path, &[&key, &Sha256::digest(text.as_bytes()), payload]);
    }
    pub fn text(
        &self,
        section: usize,
        extract: impl FnOnce() -> Result<Arc<str>>,
    ) -> Result<Arc<str>> {
        if let Some(text) = self.recent.lock().ok().and_then(|last| {
            last.as_ref()
                .filter(|(index, _)| *index == section)
                .map(|(_, text)| text.clone())
        }) {
            return Ok(text);
        }
        let text = if let Some(text) = self.read(section) {
            text.into()
        } else {
            let text = extract()?;
            self.store(section, &text);
            text
        };
        if text.len() <= MAX_LARGE {
            if let Ok(mut last) = self.recent.lock() {
                *last = Some((section, text.clone()));
            }
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_chapter_survives_reopen_and_mismatched_indirection_is_a_miss() {
        let dir = tempfile::tempdir().unwrap();
        let book = dir.path().join("novel.epub");
        fs::write(&book, "book").unwrap();
        let open = || SearchCache::open(&book, dir.path()).unwrap();
        let chapter: Arc<str> = "Grüne Äpfel. ".repeat(12000).into();
        let cache = open();
        cache.text(0, || Ok(chapter.clone())).unwrap();
        let reopened = open();
        let read = reopened
            .text(0, || panic!("large chapter was re-extracted"))
            .unwrap();
        assert_eq!(read, chapter);
        let (_, key) = reopened.entry(0);
        fs::write(reopened.large_slot(&key), "another book").unwrap();
        assert!(Arc::ptr_eq(
            &read,
            &reopened.text(0, || panic!("hot section was lost")).unwrap()
        ));
        assert!(open().read(0).is_none());
    }

    #[test]
    fn replacing_a_book_with_equal_size_and_mtime_invalidates_search() {
        let dir = tempfile::tempdir().unwrap();
        let book = dir.path().join("sample.pdf");
        fs::write(&book, "before").unwrap();
        let modified = book.metadata().unwrap().modified().unwrap();
        let open = || SearchCache::open(&book, dir.path()).unwrap();
        open().store(0, "old text");
        fs::rename(&book, dir.path().join("previous.pdf")).unwrap();
        let mut new = fs::File::create(&book).unwrap();
        new.write_all(b"second").unwrap();
        new.set_modified(modified).unwrap();
        drop(new);
        assert!(open().read(0).is_none());
        let blocked = dir.path().join("ordinary-file");
        fs::write(&blocked, "not a directory").unwrap();
        let cache = SearchCache::open(&book, &blocked).unwrap();
        assert_eq!(
            &*cache.text(0, || Ok("still searchable".into())).unwrap(),
            "still searchable"
        );
    }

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
