use eframe::egui::ColorImage;
use reader_core::Result;
use std::io::Cursor;

pub fn dimensions(bytes: &[u8]) -> Result<[u32; 2]> {
    let (w, h) = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_dimensions()
        .map_err(|e| e.to_string())?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 80_000_000 {
        return Err("Invalid image dimensions or image exceeds 80 megapixels".into());
    }
    Ok([w, h])
}

// Scale during JPEG decompression so a two-page spread does not materialize
// two full-resolution scans. Other formats use the same final viewport size.
fn jpeg(bytes: &[u8], edge: usize) -> Option<image::DynamicImage> {
    let mut decoder = turbojpeg::Decompressor::new().ok()?;
    let header = decoder.read_header(bytes).ok()?;
    if header.width.checked_mul(header.height)? > 80_000_000
        || matches!(
            header.colorspace,
            turbojpeg::Colorspace::CMYK | turbojpeg::Colorspace::YCCK
        )
    {
        return None;
    }
    let longest = header.width.max(header.height);
    let scale = [
        turbojpeg::ScalingFactor::ONE_EIGHTH,
        turbojpeg::ScalingFactor::ONE_QUARTER,
        turbojpeg::ScalingFactor::ONE_HALF,
    ]
    .into_iter()
    .find(|f| f.scale(longest) >= edge)
    .unwrap_or(turbojpeg::ScalingFactor::ONE);
    decoder.set_scaling_factor(scale).ok()?;
    let header = header.scaled(scale);
    let pitch = header.width.checked_mul(3)?;
    let mut output = turbojpeg::Image {
        pixels: vec![0; pitch.checked_mul(header.height)?],
        width: header.width,
        height: header.height,
        pitch,
        format: turbojpeg::PixelFormat::RGB,
    };
    decoder.decompress(bytes, output.as_deref_mut()).ok()?;
    image::RgbImage::from_raw(header.width as u32, header.height as u32, output.pixels)
        .map(image::DynamicImage::ImageRgb8)
}

pub fn decode(bytes: &[u8], edge: usize) -> Result<ColorImage> {
    let [w, h] = dimensions(bytes)?;
    let edge = edge.max(1).min(w.max(h) as usize);
    let jpeg = bytes
        .starts_with(&[0xff, 0xd8])
        .then(|| jpeg(bytes, edge))
        .flatten();
    // The general decoder also handles unusual JPEG color spaces and bit depths.
    let image = match jpeg {
        Some(image) => image,
        None => image::load_from_memory(bytes).map_err(|e| e.to_string())?,
    };
    let image = if image.width().max(image.height()) > edge as u32 {
        image.thumbnail(edge as u32, edge as u32)
    } else {
        image
    };
    let size = [image.width() as usize, image.height() as usize];
    Ok(match image {
        image::DynamicImage::ImageRgb8(rgb) => ColorImage::from_rgb(size, rgb.as_raw()),
        image::DynamicImage::ImageLuma8(gray) => ColorImage::from_gray(size, gray.as_raw()),
        value => ColorImage::from_rgba_unmultiplied(size, value.into_rgba8().as_raw()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use reader_core::comic::Comic;
    use std::{io::Write, path::Path};

    #[test]
    fn jpeg_scales_to_the_viewport_and_keeps_opaque_page_colors() {
        let source = image::RgbImage::from_fn(800, 400, |x, _| {
            if x < 400 {
                image::Rgb([240, 16, 8])
            } else {
                image::Rgb([8, 24, 240])
            }
        });
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95)
            .encode_image(&source)
            .unwrap();
        for edge in [100, 298, 800, 1200] {
            let frame = decode(&bytes, edge).unwrap();
            let width = edge.min(800);
            assert_eq!(frame.size, [width, width / 2]);
            let left = frame[(width / 4, width / 4)];
            let right = frame[(3 * width / 4, width / 4)];
            assert!(left.r() > 225 && left.b() < 24 && right.b() > 225 && right.r() < 24);
            assert_eq!((left.a(), right.a()), (255, 255));
        }
    }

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
            assert_eq!(
                decode(&comic.page_bytes(page).unwrap(), 2048).unwrap().size,
                [w, 1]
            )
        }
    }
    #[test]
    fn opens_rar_with_cbz_suffix() {
        let file = tempfile::Builder::new().suffix(".cbz").tempfile().unwrap();
        std::fs::copy(
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pages.cbr"),
            file.path(),
        )
        .unwrap();
        let comic = Comic::open(file.path()).unwrap();
        assert_eq!(comic.count(), 3);
        assert!(comic
            .fields
            .contains(&("Title".into(), "Fixture comic".into())));
    }

    #[test]
    fn reads_nested_zip_images_and_skips_hidden_files() {
        // A ZIP comic can also arrive under a RAR filename.
        let file = tempfile::Builder::new().suffix(".CBR").tempfile().unwrap();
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
        assert_eq!(
            decode(&comic.page_bytes(0).unwrap(), 2048).unwrap().size,
            [2, 1]
        );
        assert_eq!(
            decode(&comic.page_bytes(1).unwrap(), 2048).unwrap().size,
            [10, 1]
        );
    }
}
