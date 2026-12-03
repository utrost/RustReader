// The bundled UnRAR C++ decoder calls the Windows registry and CryptoAPI.
// Link these when reader-core is used independently of the desktop windowing crate.
#[cfg(windows)]
#[link(name = "advapi32")]
extern "system" {}

use super::{Fields, Result};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};
use unrar::Archive;
use zip::ZipArchive;

enum Source {
    Zip(Mutex<ZipArchive<File>>),
    Rar(PathBuf),
    Solid(crate::solid::Solid),
}

pub struct Comic {
    source: Source,
    pages: Vec<usize>,
    pub fields: Fields,
    info: Option<usize>,
    details: std::sync::OnceLock<Fields>,
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
impl Comic {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_cached(path, None)
    }

    pub fn open_cached(path: &Path, cache: Option<&Path>) -> Result<Self> {
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("cbz"))
        {
            Self::from_zip(File::open(path).map_err(error)?)
        } else {
            Self::from_rar_cached(path, cache)
        }
    }

    /// Keep the seekable file and its central directory for the reading session.
    pub fn from_zip(file: File) -> Result<Self> {
        Self::index(
            Source::Zip(Mutex::new(ZipArchive::new(file).map_err(error)?)),
            None,
        )
    }

    pub fn from_rar(path: &Path) -> Result<Self> {
        Self::from_rar_cached(path, None)
    }

    pub fn from_rar_cached(path: &Path, cache: Option<&Path>) -> Result<Self> {
        Self::index(Source::Rar(path.to_owned()), cache)
    }

    fn index(mut source: Source, cache: Option<&Path>) -> Result<Self> {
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
        match &mut source {
            Source::Zip(archive) => {
                for (i, name) in archive.get_mut().map_err(error)?.file_names().enumerate() {
                    visit(i, name);
                }
            }
            Source::Rar(path) => {
                let archive = Archive::new(path.as_path())
                    .open_for_listing()
                    .map_err(error)?;
                let solid = archive.is_solid();
                let mut members = Vec::new();
                for (i, entry) in archive.enumerate() {
                    let entry = entry.map_err(error)?;
                    if solid {
                        members.push((entry.file_crc, entry.unpacked_size));
                    }
                    if entry.is_file() {
                        visit(i, &entry.filename.to_string_lossy())
                    }
                }
                if solid {
                    source = Source::Solid(crate::solid::Solid::new(path, cache, members)?);
                }
            }
            Source::Solid(_) => unreachable!("solid reader is created after indexing"),
        }
        if pages.is_empty() {
            return Err("Comic archive contains no supported page images.".into());
        }
        pages.sort_by(|a, b| natord::compare_ignore_case(&a.0, &b.0));
        let count = pages.len();
        let defer = matches!(source, Source::Solid(_)) && info.is_some_and(|index| index > 1);
        let mut comic = Self {
            source,
            pages: pages.into_iter().map(|(_, i)| i).collect(),
            fields: vec![("Image pages".into(), count.to_string())],
            info,
            details: Default::default(),
        };
        if !defer {
            comic.fields = comic.read_fields();
            comic.info = None;
        }
        Ok(comic)
    }

    pub fn known_fields(&self) -> &Fields {
        self.details.get().unwrap_or(&self.fields)
    }

    pub fn details_pending(&self) -> bool {
        self.info.is_some() && self.details.get().is_none()
    }

    pub fn details(&self) -> &Fields {
        if self.info.is_none() {
            &self.fields
        } else {
            self.details.get_or_init(|| self.read_fields())
        }
    }

    fn read_fields(&self) -> Fields {
        let mut fields = Vec::new();
        if let Some(bytes) = self.info.and_then(|index| match &self.source {
            Source::Solid(solid) => solid.entry(index, 2 << 20, true).ok(),
            _ => self.entry(index, 2 << 20).ok(),
        }) {
            if let Some(doc) = std::str::from_utf8(&bytes)
                .ok()
                .and_then(|s| roxmltree::Document::parse(s).ok())
            {
                for node in doc.root_element().children().filter(|n| n.is_element()) {
                    if let Some(value) = node.text().map(str::trim).filter(|s| !s.is_empty()) {
                        fields.push((node.tag_name().name().into(), value.into()));
                    }
                }
            }
        }
        fields.push(("Image pages".into(), self.count().to_string()));
        fields
    }
    pub fn count(&self) -> usize {
        self.pages.len()
    }
    fn entry(&self, index: usize, limit: u64) -> Result<Vec<u8>> {
        let large = "Comic archive entry exceeds the reading limit";
        match &self.source {
            Source::Zip(archive) => {
                let mut z = archive.lock().map_err(error)?;
                let f = z.by_index(index).map_err(error)?;
                if f.size() > limit {
                    return Err(large.into());
                }
                let mut bytes = Vec::with_capacity(f.size() as usize);
                f.take(limit + 1).read_to_end(&mut bytes).map_err(error)?;
                if bytes.len() as u64 > limit {
                    return Err(large.into());
                }
                Ok(bytes)
            }
            Source::Solid(solid) => solid.entry(index, limit, false),
            Source::Rar(path) => {
                let mut archive = Archive::new(path).open_for_processing().map_err(error)?;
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
