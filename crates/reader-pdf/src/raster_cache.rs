use crate::Raster;
use reader_core::search_cache::SearchCache;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;

// Fixed slots bound both disk use and the cost of looking up a page.
const SLOTS: usize = 16;
const LIMIT: usize = 8 * 1024 * 1024;
#[derive(Clone)]
pub struct RasterCache {
    directory: PathBuf,
    revision: [u8; 32],
}
impl RasterCache {
    pub fn new(source: &SearchCache) -> Self {
        Self {
            directory: source.directory().with_file_name("pdfium-rasters-v1"),
            revision: source.revision(),
        }
    }
    fn entry(&self, page: usize, edge: usize) -> (PathBuf, [u8; 32]) {
        let mut hash = Sha256::new();
        hash.update(self.revision);
        hash.update((page as u64).to_le_bytes());
        hash.update((edge as u64).to_le_bytes());
        let key: [u8; 32] = hash.finalize().into();
        let slot = (usize::from(self.revision[0]) + page % SLOTS) % SLOTS;
        (self.directory.join(slot.to_string()), key)
    }
    pub fn load(&self, page: usize, edge: usize) -> Option<Raster> {
        let (path, key) = self.entry(page, edge);
        let mut file = File::open(path).ok()?;
        let mut header = [0u8; 44];
        file.read_exact(&mut header).ok()?;
        if header[..32] != key {
            return None;
        }
        let width = u32::from_le_bytes(header[32..36].try_into().ok()?) as usize;
        let height = u32::from_le_bytes(header[36..40].try_into().ok()?) as usize;
        let len = width.checked_mul(height)?.checked_mul(4)?;
        if len == 0
            || len > LIMIT
            || width.max(height) > edge + 1
            || file.metadata().ok()?.len() != 44 + len as u64
        {
            return None;
        }
        let mut rgba = vec![0; len];
        file.read_exact(&mut rgba).ok()?;
        if crc32fast::hash(&rgba).to_le_bytes() != header[40..44] {
            return None;
        }
        Some(Raster {
            width,
            height,
            rgba,
        })
    }
    pub fn store(&self, page: usize, edge: usize, image: &Raster) -> std::io::Result<()> {
        if image.rgba.len() > LIMIT || image.rgba.is_empty() {
            return Ok(());
        }
        fs::create_dir_all(&self.directory)?;
        let (path, key) = self.entry(page, edge);
        let mut temp = tempfile::NamedTempFile::new_in(&self.directory)?;
        temp.write_all(&key)?;
        temp.write_all(&(image.width as u32).to_le_bytes())?;
        temp.write_all(&(image.height as u32).to_le_bytes())?;
        temp.write_all(&crc32fast::hash(&image.rgba).to_le_bytes())?;
        temp.write_all(&image.rgba)?;
        temp.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_raster_requires_the_same_revision_page_edge_and_intact_pixels() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source");
        fs::write(&path, b"first").unwrap();
        let revision = || RasterCache::new(&SearchCache::open(&path, dir.path()).unwrap());
        let cache = revision();
        let image = Raster {
            width: 3,
            height: 2,
            rgba: vec![100; 24],
        };
        cache.store(2, 3, &image).unwrap();
        assert_eq!(cache.load(2, 3).unwrap().rgba, image.rgba);
        assert!(cache.load(2, 4).is_none());
        assert!(cache.load(3, 3).is_none());
        fs::write(path.clone(), b"replacement").unwrap();
        assert!(revision().load(2, 3).is_none());
        let (slot, _) = cache.entry(2, 3);
        let mut bytes = fs::read(&slot).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(slot, bytes).unwrap();
        assert!(cache.load(2, 3).is_none());
    }
}
