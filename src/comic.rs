use eframe::egui::ColorImage;
use reader_core::{comic::Comic, Result};
use std::io::Cursor;
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn render(comic: &Comic, page: usize) -> Result<ColorImage> {
    let bytes = comic.page_bytes(page)?;
    decode(&bytes)
}

pub fn decode(bytes: &[u8]) -> Result<ColorImage> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(error)?;
    let (w, h) = reader.into_dimensions().map_err(error)?;
    if u64::from(w) * u64::from(h) > 80_000_000 {
        return Err("Image exceeds 80 megapixels".into());
    }
    let image = image::load_from_memory(bytes).map_err(error)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, path::Path};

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
            assert_eq!(render(&comic, page).unwrap().size, [w, 1])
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
        assert_eq!(render(&comic, 0).unwrap().size, [2, 1]);
        assert_eq!(render(&comic, 1).unwrap().size, [10, 1]);
    }
}
