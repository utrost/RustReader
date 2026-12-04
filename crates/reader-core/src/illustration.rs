use crate::{relative, Result};
use base64::Engine;
use resvg::{tiny_skia, usvg};
use std::{
    fs::File,
    io::Read,
    sync::{Arc, LazyLock, Mutex},
};
use zip::ZipArchive;

const MAX_IMAGE: u64 = 48 << 20;

#[derive(Clone)]
pub struct Resources(pub(super) Arc<Mutex<ZipArchive<File>>>);

#[derive(Clone, Debug)]
pub struct Figure {
    pub path: String,
    pub label: String,
    pub offset: usize,
}

pub(super) fn image_path(base: &str, href: &str) -> Option<String> {
    let href = href.trim();
    if href.starts_with("data:image/") && href.len() <= (MAX_IMAGE * 2) as usize {
        return Some(href.into());
    }
    if href.is_empty() || href.starts_with(['/', '#']) || href.split('/').next()?.contains(':') {
        return None;
    }
    relative(base, href).ok()
}

pub(super) fn is_image(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "svg"
        )
    })
}

// Some publishers use percent-escaped ZIP member names, or move an image
// without updating the referring chapter. Recover only an unambiguous asset.
fn image_member(archive: &ZipArchive<File>, path: &str) -> Option<usize> {
    if let Some(index) = archive.index_for_name(path) {
        return Some(index);
    }
    let basename = path.rsplit('/').next()?;
    let mut same_name = None;
    let mut name_count = 0;
    let mut same_path = None;
    let mut path_count = 0;
    for name in archive.file_names() {
        let Ok(decoded) = percent_encoding::percent_decode_str(name).decode_utf8() else {
            continue;
        };
        if decoded.eq_ignore_ascii_case(path) {
            same_path = Some(name);
            path_count += 1;
        }
        if decoded
            .rsplit('/')
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case(basename))
        {
            same_name = Some(name);
            name_count += 1;
        }
    }
    let member = if path_count == 1 {
        same_path
    } else if name_count == 1 {
        same_name
    } else {
        None
    };
    archive.index_for_name(member?)
}

impl Resources {
    fn bytes(&self, path: &str) -> Result<Vec<u8>> {
        if path.starts_with("data:") {
            let (header, content) = path.split_once(',').ok_or("Malformed data image")?;
            if !header.ends_with(";base64") {
                return Err("Unsupported data image encoding".into());
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(content)
                .map_err(|e| e.to_string())?;
            if bytes.len() as u64 > MAX_IMAGE {
                return Err("Illustration exceeds 48 MiB".into());
            }
            return Ok(bytes);
        }
        let mut archive = self.0.lock().map_err(|e| e.to_string())?;
        let index = image_member(&archive, path)
            .ok_or_else(|| format!("Illustration {path} is missing from this EPUB"))?;
        let file = archive.by_index(index).map_err(|e| e.to_string())?;
        if file.size() > MAX_IMAGE {
            return Err("Illustration exceeds 48 MiB".into());
        }
        let mut bytes = Vec::with_capacity(file.size() as usize);
        file.take(MAX_IMAGE + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_IMAGE {
            return Err("Illustration exceeds 48 MiB".into());
        }
        Ok(bytes)
    }

    /// Preserve the source illustration, including vector data and animated frames.
    pub fn original_image(&self, path: &str) -> Result<(&'static str, Vec<u8>)> {
        let bytes = self.bytes(path)?;
        let ext = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "png"
        } else if bytes.starts_with(&[0xff, 0xd8]) {
            "jpg"
        } else if bytes.starts_with(b"GIF8") {
            "gif"
        } else if bytes.starts_with(b"BM") {
            "bmp"
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            "webp"
        } else if path.to_ascii_lowercase().ends_with(".svg") || path.starts_with("data:image/svg")
        {
            "svg"
        } else {
            return Err("Unknown illustration format".into());
        };
        Ok((ext, bytes))
    }

    /// Return a platform-decodable image; resolve SVG dependencies inside this book.
    pub fn image(&self, path: &str) -> Result<Vec<u8>> {
        let bytes = self.bytes(path)?;
        if !path.to_ascii_lowercase().ends_with(".svg") && !path.starts_with("data:image/svg") {
            return Ok(bytes);
        }
        static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            #[cfg(target_os = "android")]
            db.load_fonts_dir("/system/fonts");
            Arc::new(db)
        });
        let options = usvg::Options {
            fontdb: Arc::clone(&FONTS),
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_string: Box::new(|href, _| {
                    let inner = image_path(path, href)?;
                    let image = Arc::new(self.bytes(&inner).ok()?);
                    if image.starts_with(b"\x89PNG") {
                        Some(usvg::ImageKind::PNG(image))
                    } else if image.starts_with(&[0xff, 0xd8]) {
                        Some(usvg::ImageKind::JPEG(image))
                    } else if image.starts_with(b"GIF8") {
                        Some(usvg::ImageKind::GIF(image))
                    } else if image.get(8..12) == Some(b"WEBP") {
                        Some(usvg::ImageKind::WEBP(image))
                    } else {
                        None
                    }
                }),
                ..Default::default()
            },
            ..Default::default()
        };
        let tree = usvg::Tree::from_data(&bytes, &options).map_err(|e| e.to_string())?;
        let size = tree.size();
        let scale = (1800.0 / size.width().max(size.height())).min(4.0);
        let mut canvas = tiny_skia::Pixmap::new(
            (size.width() * scale).round().max(1.0) as u32,
            (size.height() * scale).round().max(1.0) as u32,
        )
        .ok_or("Invalid SVG dimensions")?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut canvas.as_mut(),
        );
        canvas.encode_png().map_err(|e| e.to_string())
    }
}

/// Put illustrations at a page boundary before its text and embedded figures
/// after it. A saved text anchor can still address that page independently.
pub fn page_items(
    offsets: &[usize],
    start: usize,
    end: usize,
    last: bool,
    image_only: bool,
) -> Vec<Option<usize>> {
    if image_only {
        return (0..offsets.len()).map(Some).collect();
    }
    let first = offsets.partition_point(|&offset| offset < start);
    let after_start = offsets.partition_point(|&offset| offset <= start);
    let next = if last {
        offsets.len()
    } else {
        offsets.partition_point(|&offset| offset < end)
    };
    (first..after_start)
        .map(Some)
        .chain(std::iter::once(None))
        .chain((after_start..next).map(Some))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_escaped_members_and_unique_moved_illustrations() {
        use std::{io::Write, sync::Mutex};
        let file = tempfile::tempfile().unwrap();
        let mut zip = zip::ZipWriter::new(file);
        for (i, name) in [
            "Art/img%281%29.png",
            "Art/cover.jpg",
            "First/map.png",
            "Other/map.png",
        ]
        .into_iter()
        .enumerate()
        {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&[i as u8]).unwrap();
        }
        let archive = ZipArchive::new(zip.finish().unwrap()).unwrap();
        let resources = Resources(Arc::new(Mutex::new(archive)));
        assert_eq!(resources.image("Art/img(1).png").unwrap(), [0]);
        assert_eq!(resources.image("Text/Art/cover.jpg").unwrap(), [1]);
        assert_eq!(resources.image("First/map.png").unwrap(), [2]);
        assert!(resources.image("Text/map.png").is_err());
    }

    #[test]
    fn illustrations_at_boundaries_keep_reading_order_on_reflow() {
        let offsets = [0, 5, 12, 12, 19, 30];
        assert_eq!(
            page_items(&offsets, 0, 12, false, false),
            vec![Some(0), None, Some(1)]
        );
        assert_eq!(
            page_items(&offsets, 12, 30, true, false),
            vec![Some(2), Some(3), None, Some(4), Some(5)]
        );
        assert_eq!(page_items(&offsets, 0, 30, true, true).len(), 6);
    }
}
