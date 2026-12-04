use super::{Document, Result};
use pdfium_render::prelude::*;

fn visit_images<'a>(
    objects: impl Iterator<Item = PdfPageObject<'a>>,
    depth: usize,
    remaining: &mut usize,
    visit: &mut impl FnMut(&PdfPageImageObject) -> Result<bool>,
) -> Result<bool> {
    if depth > 32 {
        return Err("Image nesting exceeds 32 levels".into());
    }
    for obj in objects {
        *remaining = remaining
            .checked_sub(1)
            .ok_or("Too many objects on this page")?;
        if let Some(image) = obj.as_image_object() {
            if visit(image)? {
                return Ok(true);
            }
        } else if let Some(form) = obj.as_x_object_form_object() {
            if visit_images(form.iter(), depth + 1, remaining, visit)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn encode(width: u32, height: u32, kind: png::ColorType, bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, width, height);
    enc.set_color(kind);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(bytes).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

impl Document {
    pub fn image_sizes(&self, page: usize) -> Result<Vec<[i32; 2]>> {
        let page = self.page(page)?;
        let mut images = Vec::new();
        visit_images(page.objects().iter(), 0, &mut 100_000, &mut |image| {
            images.push([image.width().unwrap_or(0), image.height().unwrap_or(0)]);
            Ok(false)
        })?;
        Ok(images)
    }

    pub fn image_png(&self, page: usize, index: usize) -> Result<Vec<u8>> {
        let page = self.page(page)?;
        let mut current = 0;
        let mut result = None;
        visit_images(page.objects().iter(), 0, &mut 100_000, &mut |image| {
            if current != index {
                current += 1;
                return Ok(false);
            }
            let w = image.width().map_err(|e| e.to_string())?;
            let h = image.height().map_err(|e| e.to_string())?;
            if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 32_000_000 {
                return Err("Image exceeds the 32 megapixel export limit".into());
            }
            let bmp = image.get_raw_bitmap().map_err(|e| e.to_string())?;
            let w = bmp.width() as u32;
            let h = bmp.height() as u32;
            if w == 0 || h == 0 {
                return Err("Image has no pixels".into());
            }
            let format = bmp.format().map_err(|e| e.to_string())?;
            let mut data = bmp.as_rgba_bytes();
            let color = if format == PdfBitmapFormat::Gray {
                let stride = data.len() / h as usize;
                if stride < w as usize {
                    return Err("Invalid grayscale image stride".into());
                }
                for y in 1..h as usize {
                    data.copy_within(y * stride..y * stride + w as usize, y * w as usize);
                }
                data.truncate(w as usize * h as usize);
                png::ColorType::Grayscale
            } else {
                if format == PdfBitmapFormat::BGRx {
                    for p in data.as_chunks_mut::<4>().0 {
                        p[3] = 255;
                    }
                }
                png::ColorType::Rgba
            };
            result = Some(encode(w, h, color, &data)?);
            Ok(true)
        })?;
        result.ok_or_else(|| "Image is no longer available".into())
    }

    pub fn page_png(&self, page: usize) -> Result<Vec<u8>> {
        let raster = self.render(page, 2048)?;
        encode(
            raster.width as u32,
            raster.height as u32,
            png::ColorType::Rgba,
            &raster.rgba,
        )
    }
}
