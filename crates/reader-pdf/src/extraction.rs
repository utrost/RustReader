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

    /// Bounds use the displayed page orientation and a top-left origin.
    pub fn append_passage_page(
        &self,
        passage: &mut reader_core::extraction::Passage,
        index: usize,
        ocr: &reader_core::ocr::Pages,
    ) -> Result<()> {
        let text = self.search_text(index)?;
        let recognized = ocr.active(index, !text.trim().is_empty());
        let label = self.page_info(index)?.label;
        let mut location = reader_core::citation::pdf_location(index, &label, self.contents());
        if !label.trim().is_empty() && label.trim() != (index + 1).to_string() {
            location.push_str(&format!(" (physical {})", index + 1));
        }
        passage.push_page(
            recognized
                .as_ref()
                .map_or(text.as_ref(), |page| page.text.as_str()),
            location,
        )
    }

    pub fn active_ocr(
        &self,
        index: usize,
        ocr: &reader_core::ocr::Pages,
    ) -> Result<Option<std::sync::Arc<reader_core::ocr::Page>>> {
        let Some(recognized) = ocr.get(index) else {
            return Ok(None);
        };
        let active =
            recognized.use_for_embedded == Some(true) || self.search_text(index)?.trim().is_empty();
        Ok(active.then_some(recognized))
    }

    pub fn region_passage(
        &self,
        index: usize,
        bounds: [f32; 4],
        ocr: &reader_core::ocr::Pages,
    ) -> Result<String> {
        validate_region(bounds)?;
        if let Some(page) = self.active_ocr(index, ocr)? {
            Ok(page.region(bounds))
        } else {
            self.region_text(index, bounds)
        }
    }

    pub fn region_text(&self, index: usize, region: [f32; 4]) -> Result<String> {
        validate_region(region)?;
        let page = self.page(index)?;
        let (config, w, h) = Self::coordinates(&page);
        let point = |x: f32, y: f32| {
            page.pixels_to_points((x * w).round() as i32, (y * h).round() as i32, &config)
                .map_err(|e| e.to_string())
        };
        let (x1, y1) = point(region[0], region[1])?;
        let (x2, y2) = point(region[2], region[3])?;
        let bounds = PdfRect::new_from_values(
            y1.value.min(y2.value),
            x1.value.min(x2.value),
            y1.value.max(y2.value),
            x1.value.max(x2.value),
        );
        let text = page.text().map_err(|e| e.to_string())?;
        Ok(text.inside_rect(bounds))
    }

    /// Limit painting to the crop's far edges, preserving annotations and form overlays.
    pub fn region(
        &self,
        index: usize,
        region: [f32; 4],
        longest_edge: u16,
    ) -> Result<super::Raster> {
        validate_region(region)?;
        if longest_edge > 4096 {
            return Err("The largest supported PDF crop resolution is 4096 pixels.".into());
        }
        let page = self.page(index)?;
        let (page_width, page_height) = Self::raster_size(&page, longest_edge)?;
        let left = (region[0] * page_width as f32).floor() as i32;
        let right = (region[2] * page_width as f32).ceil() as i32;
        let top = (region[1] * page_height as f32).floor() as i32;
        let bottom = (region[3] * page_height as f32).ceil() as i32;
        // Keep PDFium's page origin on the original pixel grid. Translating glyphs for a
        // small bitmap can change antialiasing by a shade on some rotated pages.
        let mut pixels = Self::paint(&page, (page_width, page_height), (right, bottom))?.rgba;
        let (width, height) = ((right - left) as usize, (bottom - top) as usize);
        for y in 0..height {
            let at = ((top as usize + y) * right as usize + left as usize) * 4;
            pixels.copy_within(at..at + width * 4, y * width * 4);
        }
        pixels.truncate(width * height * 4);
        pixels.shrink_to_fit();
        Ok(super::Raster {
            width,
            height,
            rgba: pixels,
        })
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

fn validate_region([l, t, r, b]: [f32; 4]) -> Result<()> {
    if [l, t, r, b].iter().all(|n| (0.0..=1.0).contains(n)) && l < r && t < b {
        Ok(())
    } else {
        Err("Select a rectangle inside the page".into())
    }
}

impl super::Raster {
    pub fn png(&self) -> Result<Vec<u8>> {
        encode(
            self.width as u32,
            self.height as u32,
            png::ColorType::Rgba,
            &self.rgba,
        )
    }
}
