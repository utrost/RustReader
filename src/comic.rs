use crate::book::{Fields, Result};
use eframe::egui::ColorImage;
use std::{
    fs::File,
    io::{Cursor, Read},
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
        let format = if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("cbz"))
        {
            Format::Zip
        } else {
            Format::Rar
        };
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
    pub fn render(&self, page: usize) -> Result<ColorImage> {
        let bytes = self.entry(self.pages[page], 96 << 20)?;
        let reader = image::ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(error)?;
        let (w, h) = reader.into_dimensions().map_err(error)?;
        if u64::from(w) * u64::from(h) > 80_000_000 {
            return Err("Comic page exceeds 80 megapixels".into());
        }
        let image = image::load_from_memory(&bytes).map_err(error)?;
        let image = if w.max(h) > 2048 {
            image.thumbnail(2048, 2048)
        } else {
            image
        }
        .to_rgba8();
        Ok(ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reads_rar_pages_in_natural_order_and_metadata() {
        let comic = Comic::open(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pages.cbr"
        )))
        .unwrap();
        assert_eq!(comic.count(), 3);
        assert!(comic
            .fields
            .contains(&("Title".into(), "Fixture comic".into())));
        for (page, w) in [1, 2, 10].into_iter().enumerate() {
            assert_eq!(comic.render(page).unwrap().size, [w, 1])
        }
    }
    #[test]
    fn reads_nested_zip_images_and_skips_hidden_files() {
        let file = tempfile::Builder::new().suffix(".CBZ").tempfile().unwrap();
        let mut zip = zip::ZipWriter::new(file.reopen().unwrap());
        for (name, width) in [
            ("book/10.png", 10),
            ("__MACOSX/._page.png", 1),
            ("book/2.png", 2),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            let mut data = Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(width, 1)
                .write_to(&mut data, image::ImageFormat::Png)
                .unwrap();
            zip.write_all(&data.into_inner()).unwrap();
        }
        zip.finish().unwrap();
        let comic = Comic::open(file.path()).unwrap();
        assert_eq!(comic.count(), 2);
        assert_eq!(comic.render(0).unwrap().size, [2, 1]);
        assert_eq!(comic.render(1).unwrap().size, [10, 1]);
    }
}
