use super::{Fields, Result};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};
use unrar::Archive;
use zip::ZipArchive;

#[derive(Clone, Copy)]
enum Format {
    Zip,
    Rar,
}
#[derive(Clone)]
pub struct Comic {
    path: PathBuf,
    format: Format,
    pages: Arc<Vec<usize>>,
    pub fields: Fields,
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
impl Comic {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_as(
            path,
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("cbz")),
        )
    }
    pub fn open_as(path: &Path, zip: bool) -> Result<Self> {
        let format = if zip { Format::Zip } else { Format::Rar };
        let mut pages = Vec::new();
        let mut info = None;
        let mut visit = |index: usize, name: &str| {
            if name
                .split(['/', '\\'])
                .any(|s| s.starts_with('.') || s == "__MACOSX")
            {
                return;
            }
            let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
            if base.eq_ignore_ascii_case("ComicInfo.xml") {
                info = Some(index)
            }
            if let Some((_, ext)) = base.rsplit_once('.') {
                if matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "jpeg" | "jpg" | "png" | "webp" | "gif" | "bmp"
                ) {
                    pages.push((name.replace('\\', "/"), index))
                }
            }
        };
        match format {
            Format::Zip => {
                let mut z = ZipArchive::new(File::open(path).map_err(error)?).map_err(error)?;
                for i in 0..z.len() {
                    let entry = z.by_index_raw(i).map_err(error)?;
                    if entry.is_file() {
                        visit(i, entry.name())
                    }
                }
            }
            Format::Rar => {
                for (i, entry) in Archive::new(path)
                    .open_for_listing()
                    .map_err(error)?
                    .enumerate()
                {
                    let entry = entry.map_err(error)?;
                    if entry.is_file() {
                        visit(i, &entry.filename.to_string_lossy())
                    }
                }
            }
        }
        if pages.is_empty() {
            return Err("Comic archive contains no supported page images.".into());
        }
        pages.sort_by(|a, b| natord::compare_ignore_case(&a.0, &b.0));
        let mut comic = Self {
            path: path.to_owned(),
            format,
            pages: Arc::new(pages.into_iter().map(|(_, i)| i).collect()),
            fields: vec![],
        };
        if let Some(index) = info {
            if let Ok(bytes) = comic.entry(index, 2 << 20) {
                if let Ok(xml) = std::str::from_utf8(&bytes) {
                    if let Ok(doc) = roxmltree::Document::parse(xml) {
                        for node in doc.root_element().children().filter(|n| n.is_element()) {
                            if let Some(value) =
                                node.text().map(str::trim).filter(|s| !s.is_empty())
                            {
                                comic
                                    .fields
                                    .push((node.tag_name().name().into(), value.into()))
                            }
                        }
                    }
                }
            }
        }
        comic
            .fields
            .push(("Image pages".into(), comic.count().to_string()));
        Ok(comic)
    }
    pub fn count(&self) -> usize {
        self.pages.len()
    }
    fn entry(&self, index: usize, limit: u64) -> Result<Vec<u8>> {
        let large = "Comic archive entry exceeds the reading limit";
        match self.format {
            Format::Zip => {
                let mut z =
                    ZipArchive::new(File::open(&self.path).map_err(error)?).map_err(error)?;
                let f = z.by_index(index).map_err(error)?;
                if f.size() > limit {
                    return Err(large.into());
                }
                let mut bytes = Vec::new();
                f.take(limit + 1).read_to_end(&mut bytes).map_err(error)?;
                if bytes.len() as u64 > limit {
                    return Err(large.into());
                }
                Ok(bytes)
            }
            Format::Rar => {
                let mut archive = Archive::new(&self.path)
                    .open_for_processing()
                    .map_err(error)?;
                for i in 0..=index {
                    let header = archive
                        .read_header()
                        .map_err(error)?
                        .ok_or("Missing comic archive entry")?;
                    if i == index {
                        if header.entry().unpacked_size > limit {
                            return Err(large.into());
                        }
                        return header.read().map(|(bytes, _)| bytes).map_err(error);
                    }
                    archive = header.skip().map_err(error)?;
                }
                Err("Missing comic archive entry".into())
            }
        }
    }
    pub fn page_bytes(&self, page: usize) -> Result<Vec<u8>> {
        let index = *self.pages.get(page).ok_or("Invalid comic page")?;
        self.entry(index, 96 << 20)
    }
}
