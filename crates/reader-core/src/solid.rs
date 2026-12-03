//! A solid RAR may need to decompress every earlier member to reach one page.
//! Keep one decoder on its own thread and reuse verified pages on reopen.
use crate::Result;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::SystemTime;
use unrar::{Archive, CursorBeforeHeader, OpenArchive, Process};

type Cursor = OpenArchive<Process, CursorBeforeHeader>;
type Member = (u32, u64);
const CACHE_BYTES: u64 = 128 << 20;
const MAX_CACHED_PAGE: u64 = 32 << 20;

enum Request {
    Read(usize, u64, mpsc::SyncSender<Result<Vec<u8>>>),
    Prepare(usize),
}

pub(crate) struct Solid {
    source: PathBuf,
    requests: mpsc::Sender<Request>,
    closed: Arc<AtomicBool>,
    cache: Option<(PathBuf, String)>,
    members: Vec<Member>,
}

impl Solid {
    pub fn new(path: &Path, root: Option<&Path>, members: Vec<Member>) -> Result<Self> {
        let source = path.to_owned();
        let path = source.clone();
        let cache = root.map(|root| {
            let mut signature = Sha256::new();
            for (crc, size) in &members {
                signature.update(crc.to_le_bytes());
                signature.update(size.to_le_bytes());
            }
            (
                root.join("solid-pages"),
                format!("{:x}", signature.finalize()),
            )
        });
        let (requests, receive) = mpsc::channel();
        let closed = Arc::new(AtomicBool::new(false));
        let stop = closed.clone();
        #[cfg(target_os = "android")]
        let descriptor = File::open(&path).map_err(|e| e.to_string())?;
        std::thread::Builder::new()
            .name("solid comic".into())
            .spawn(move || {
                // An Android provider lends a descriptor. Retain our own while a
                // cached page is already on screen and the decoder catches up.
                #[cfg(target_os = "android")]
                let path = {
                    use std::os::fd::AsRawFd;
                    PathBuf::from(format!("/proc/self/fd/{}", descriptor.as_raw_fd()))
                };
                let mut decoder = Decoder {
                    path,
                    cursor: None,
                    next: 0,
                };
                let mut pending = None;
                while let Some(request) = pending.take().or_else(|| receive.recv().ok()) {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    match request {
                        Request::Read(index, limit, reply) => {
                            let data = decoder.read(index, limit);
                            let _ = reply.send(data);
                        }
                        Request::Prepare(index) => {
                            while decoder.next <= index && !stop.load(Ordering::Acquire) {
                                if let Ok(next) = receive.try_recv() {
                                    pending = Some(next);
                                    break;
                                }
                                if decoder.skip().is_err() {
                                    break;
                                }
                            }
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            source,
            requests,
            closed,
            cache,
            members,
        })
    }

    pub fn entry(&self, index: usize, limit: u64, metadata: bool) -> Result<Vec<u8>> {
        let &(crc, size) = self.members.get(index).ok_or("Missing comic member")?;
        if size > limit {
            return Err("Comic archive entry exceeds the reading limit".into());
        }
        let cached = self
            .cache
            .as_ref()
            .filter(|_| crc != 0 && size <= MAX_CACHED_PAGE)
            .map(|(root, signature)| root.join(format!("{signature}-{index}.page")));
        if let Some(path) = &cached {
            if let Some(data) = cached_page(path, crc, size) {
                if !metadata {
                    let _ = self.requests.send(Request::Prepare(index));
                }
                return Ok(data);
            }
        }
        let data = if metadata {
            // ComicInfo.xml can be the last member of a large solid archive.
            // Inspect it independently so page turns keep their streaming cursor.
            Decoder {
                path: self.source.clone(),
                cursor: None,
                next: 0,
            }
            .read(index, limit)?
        } else {
            let (reply, result) = mpsc::sync_channel(1);
            self.requests
                .send(Request::Read(index, limit, reply))
                .map_err(|_| "Comic decoder stopped")?;
            result.recv().map_err(|_| "Comic decoder stopped")??
        };
        if let Some(path) = cached {
            if data.len() as u64 == size && crc32fast::hash(&data) == crc {
                let _ = store_page(&path, &data);
            }
        }
        Ok(data)
    }
}

impl Drop for Solid {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
    }
}

struct Decoder {
    path: PathBuf,
    cursor: Option<Cursor>,
    next: usize,
}

impl Decoder {
    fn cursor(&mut self) -> Result<Cursor> {
        if let Some(cursor) = self.cursor.take() {
            return Ok(cursor);
        }
        self.next = 0;
        Archive::new(&self.path)
            .open_for_processing()
            .map_err(|e| e.to_string())
    }

    fn skip(&mut self) -> Result<()> {
        let header = self
            .cursor()?
            .read_header()
            .map_err(|e| e.to_string())?
            .ok_or("Missing comic member")?;
        self.cursor = Some(header.skip().map_err(|e| e.to_string())?);
        self.next += 1;
        Ok(())
    }

    fn read(&mut self, index: usize, limit: u64) -> Result<Vec<u8>> {
        if self.cursor.is_none() || index < self.next {
            self.cursor = None;
            self.next = 0;
        }
        while self.next < index {
            self.skip()?;
        }
        let header = self
            .cursor()?
            .read_header()
            .map_err(|e| e.to_string())?
            .ok_or("Missing comic member")?;
        if header.entry().unpacked_size > limit {
            return Err("Comic archive entry exceeds the reading limit".into());
        }
        let (bytes, cursor) = header.read().map_err(|e| e.to_string())?;
        self.cursor = Some(cursor);
        self.next += 1;
        Ok(bytes)
    }
}

fn cached_page(path: &Path, crc: u32, size: u64) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() != size {
        return None;
    }
    let mut bytes = Vec::with_capacity(size as usize);
    (&file).take(size + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != size || crc32fast::hash(&bytes) != crc {
        return None;
    }
    let _ = file.set_modified(SystemTime::now());
    Some(bytes)
}

fn store_page(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let root = path.parent().unwrap();
    fs::create_dir_all(root)?;
    let mut temp = tempfile::Builder::new()
        .prefix("writing-")
        .tempfile_in(root)?;
    temp.write_all(bytes)?;
    temp.persist(path)?;
    trim(root, CACHE_BYTES)
}

fn trim(root: &Path, budget: u64) -> std::io::Result<()> {
    let mut pages = Vec::new();
    let mut bytes = 0;
    for entry in fs::read_dir(root)?.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "page") {
            bytes += meta.len();
            pages.push((
                meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                meta.len(),
                path,
            ));
        } else if entry.file_name().to_string_lossy().starts_with("writing-")
            && meta
                .modified()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 86400)
        {
            let _ = fs::remove_file(path);
        }
    }
    if bytes > budget {
        pages.sort_unstable_by_key(|page| page.0);
        for (_, size, path) in pages {
            if fs::remove_file(path).is_ok() {
                bytes -= size;
            }
            if bytes <= budget {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comic::Comic;

    #[test]
    fn solid_pages_survive_reopen_and_a_damaged_cache_record_is_recovered() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/solid.cbr");
        let root = tempfile::tempdir().unwrap();
        let cache = root.path().join("solid-pages");
        let original = Comic::open_cached(&path, Some(root.path())).unwrap();
        assert_eq!(original.count(), 4);
        assert!(original
            .details()
            .contains(&("Title".into(), "Solid spread fixture".into())));
        let last = original.page_bytes(3).unwrap();
        let first = original.page_bytes(0).unwrap();
        assert_ne!(last, first);
        drop(original);
        let reopened = Comic::open_cached(&path, Some(root.path())).unwrap();
        assert_eq!(reopened.page_bytes(3).unwrap(), last);
        let record = fs::read_dir(&cache)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|p| fs::read(p).unwrap() == last)
            .unwrap();
        fs::write(&record, vec![0; last.len()]).unwrap();
        assert_eq!(reopened.page_bytes(3).unwrap(), last);
        assert_eq!(fs::read(&record).unwrap(), last);
        trim(&cache, 1).unwrap();
        assert!(!record.exists());
        assert_eq!(reopened.page_bytes(0).unwrap(), first);
        assert!(reopened.page_bytes(4).is_err());
    }
}
