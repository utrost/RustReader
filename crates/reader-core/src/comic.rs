use super::{
    record::{Occurrence, Record, Shape, Source as MetadataSource},
    Fields, Result,
};
use rars::{Archive, ArchiveMemberDetail, ArchiveReader};
use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
    sync::Mutex,
};
use zip::ZipArchive;

enum Source {
    Zip(Mutex<ZipArchive<File>>),
    Rar(std::sync::Arc<Archive>),
    Solid(crate::solid::Solid),
}

pub struct Comic {
    source: Source,
    pages: Vec<usize>,
    pub fields: Fields,
    info: Option<(usize, String)>,
    deferred: bool,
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
        let zip_hint = path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("cbz"));
        Self::from_file(File::open(path).map_err(error)?, zip_hint, cache)
    }

    /// Comic filenames and Android provider MIME types can disagree with the archive.
    /// Keep the caller's hint for archives with a preamble or an unknown signature.
    pub fn from_file(mut file: File, zip_hint: bool, cache: Option<&Path>) -> Result<Self> {
        file.rewind().map_err(error)?;
        let mut signature = [0; 4];
        file.read_exact(&mut signature).map_err(error)?;
        file.rewind().map_err(error)?;
        let zip = match &signature {
            b"PK\x03\x04" | b"PK\x05\x06" | b"PK\x07\x08" => true,
            b"Rar!" => false,
            _ => zip_hint,
        };
        if zip {
            Self::from_zip(file)
        } else {
            Self::from_rar_file(file, cache)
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
        Self::from_rar_file(File::open(path).map_err(error)?, cache)
    }

    pub fn from_rar_file(file: File, cache: Option<&Path>) -> Result<Self> {
        let archive =
            ArchiveReader::read_reader_with_options(file, crate::solid::options(96 << 20))
                .map_err(error)?;
        Self::index(Source::Rar(std::sync::Arc::new(archive)), cache)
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
                info = Some((index, name.to_owned()))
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
            Source::Rar(archive) => {
                let mut solid = false;
                let mut members = Vec::new();
                let encoding = archive.detect_legacy_name_encoding();
                for (i, entry) in archive.members().enumerate() {
                    let crc = match entry.detail {
                        ArchiveMemberDetail::Rar15To40 { crc32, .. } => crc32,
                        ArchiveMemberDetail::Rar50Plus { crc32, .. } => crc32.unwrap_or(0),
                        _ => 0,
                    };
                    members.push((crc, entry.meta.unpacked_size));
                    solid |= entry.is_solid();
                    if !entry.meta.is_directory && !entry.meta.is_redirection {
                        let name = entry.decoded_name(encoding).map_err(error)?;
                        visit(i, &String::from_utf8_lossy(&name));
                    }
                }
                if solid {
                    let mut indices: Vec<_> = pages.iter().map(|(_, i)| *i).collect();
                    if let Some((i, _)) = &info {
                        indices.push(*i);
                    }
                    indices.sort_unstable();
                    source = Source::Solid(crate::solid::Solid::new(
                        archive.clone(),
                        cache,
                        members,
                        indices,
                    ));
                }
            }
            Source::Solid(_) => unreachable!("solid reader is created after indexing"),
        }
        if pages.is_empty() {
            return Err("Comic archive contains no supported page images.".into());
        }
        pages.sort_by(|a, b| natord::compare_ignore_case(&a.0, &b.0));
        let count = pages.len();
        let defer = matches!(source, Source::Solid(_))
            && info.as_ref().is_some_and(|(index, _)| *index > 1);
        let mut comic = Self {
            source,
            pages: pages.into_iter().map(|(_, i)| i).collect(),
            fields: vec![("Image pages".into(), count.to_string())],
            info,
            deferred: defer,
            details: Default::default(),
        };
        if !defer {
            comic.fields = comic.read_fields();
        }
        Ok(comic)
    }

    pub fn known_fields(&self) -> &Fields {
        self.details.get().unwrap_or(&self.fields)
    }

    pub fn details_pending(&self) -> bool {
        self.deferred && self.details.get().is_none()
    }

    pub fn details(&self) -> &Fields {
        if !self.deferred {
            &self.fields
        } else {
            self.details.get_or_init(|| self.read_fields())
        }
    }

    fn read_fields(&self) -> Fields {
        let mut fields = Vec::new();
        if let Some((index, member)) = &self.info {
            if let Err(message) = self.with_info(*index, |root| {
                for node in root.children().filter(|n| n.is_element()) {
                    if let Some(value) = node.text().map(str::trim).filter(|s| !s.is_empty()) {
                        fields.push((node.tag_name().name().into(), value.into()));
                    }
                }
            }) {
                fields.push(("Metadata error".into(), format!("{member}: {message}")));
            }
        }
        fields.push(("Image pages".into(), self.count().to_string()));
        fields
    }
    fn with_info<T>(&self, index: usize, visit: impl FnOnce(roxmltree::Node) -> T) -> Result<T> {
        let bytes = match &self.source {
            Source::Solid(solid) => solid.entry(index, 2 << 20, true),
            _ => self.entry(index, 2 << 20),
        }?;
        let xml = crate::xml_decode::decode(bytes)?;
        let doc = roxmltree::Document::parse(&xml).map_err(error)?;
        Ok(visit(doc.root_element()))
    }

    pub fn metadata_record(&self) -> Record {
        let mut record = Record {
            physical_pages: Some(self.count()),
            ..Record::default()
        };
        if let Some((index, member)) = &self.info {
            if let Err(message) = self.with_info(*index, |root| {
                let mut parents = Vec::new();
                for node in root.descendants().filter(|n| n.is_element()) {
                    while parents
                        .last()
                        .is_some_and(|(id, _)| Some(*id) != node.parent().map(|p| p.id()))
                    {
                        parents.pop();
                    }
                    let source = MetadataSource::ComicInfo {
                        member: member.clone(),
                    };
                    let value = node
                        .children()
                        .filter(|n| n.is_text())
                        .filter_map(|n| n.text())
                        .collect::<String>();
                    let mut occurrence = Occurrence::element(source, node, Shape::Text(value));
                    occurrence.parent = parents.last().map(|(_, index)| *index);
                    parents.push((node.id(), record.push(occurrence)));
                }
            }) {
                record.diagnostics.push(format!("{member}: {message}"));
            }
        }
        record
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
            Source::Rar(archive) => crate::solid::member(archive, index, limit),
        }
    }
    pub fn page_bytes(&self, page: usize) -> Result<Vec<u8>> {
        let index = *self.pages.get(page).ok_or("Invalid comic page")?;
        self.entry(index, 96 << 20)
    }
}
