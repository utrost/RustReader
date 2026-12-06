//! A solid RAR may need to decompress every earlier member to reach one page.
//! Reuse the sequential decoder between page reads and verified pages on reopen.
use crate::Result;
use rars::{Archive, ArchiveReadOptions, MembersIter};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

type Member = (u32, u64);
const CACHE_BYTES: u64 = 128 << 20;
const MAX_CACHED_PAGE: u64 = 32 << 20;
pub(crate) fn options(limit: u64) -> ArchiveReadOptions<'static> {
    ArchiveReadOptions::default()
        .with_max_member_output_bytes(limit)
        .with_max_header_bytes(64 << 20)
        .with_solid_skip_budget(16 << 30)
        .with_max_reader_workspace_bytes(256 << 20)
}
pub(crate) fn member(archive: &Archive, index: usize, limit: u64) -> Result<Vec<u8>> {
    archive
        .read_member_at_with_options(index, options(limit))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Missing comic member".into())
}

pub(crate) struct Solid {
    archive: Arc<Archive>,
    indices: Vec<usize>,
    cursor: Mutex<Option<(usize, MembersIter)>>,
    cache: Option<(PathBuf, String)>,
    members: Vec<Member>,
}
impl Solid {
    pub fn new(
        archive: Arc<Archive>,
        root: Option<&Path>,
        members: Vec<Member>,
        indices: Vec<usize>,
    ) -> Self {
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
        Self {
            archive,
            indices,
            cursor: Mutex::default(),
            cache,
            members,
        }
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
        if let Some(bytes) = cached
            .as_deref()
            .and_then(|path| cached_page(path, crc, size))
        {
            return Ok(bytes);
        }
        let bytes = if metadata {
            member(&self.archive, index, limit)?
        } else {
            let mut guard = self.cursor.lock().map_err(|e| e.to_string())?;
            let slot = self
                .indices
                .binary_search(&index)
                .map_err(|_| "Missing comic page")?;
            let mut iter = match guard.take() {
                Some((next, iter)) if next == slot => iter,
                _ => self
                    .archive
                    .read_members_iter(&self.indices[slot..], options(limit))
                    .map_err(|e| e.to_string())?,
            };
            let (page, bytes) = iter
                .next()
                .ok_or("Missing comic member")?
                .map_err(|e| e.to_string())?;
            if page != index {
                return Err("Unexpected comic page".into());
            }
            *guard = Some((slot + 1, iter));
            bytes
        };
        if let Some(path) = cached {
            if bytes.len() as u64 == size && crc32fast::hash(&bytes) == crc {
                let _ = store_page(&path, &bytes);
            }
        }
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
