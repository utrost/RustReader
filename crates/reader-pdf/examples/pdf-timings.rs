//! Measure native PDF operations with the packaged engine and a 984-pixel-wide viewport.
use reader_pdf::Document;
use std::{fs::File, path::PathBuf, time::Instant};

fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

fn measure(document: &Document, page: usize, progressive: bool) -> Result<(), String> {
    let start = Instant::now();
    let [width, height] = document.page_size(page)?;
    let longest = width.max(height);
    let edge = ((longest * 984. / width / 64.).ceil() * 64.)
        .min(longest * (8_000_000. / (width * height)).sqrt())
        .clamp(1., 4096.) as u16;
    let mut first = None;
    let image = if progressive {
        document.render_with_preview(page, edge, |_| first = Some(elapsed_ms(start)))?
    } else {
        document.render(page, edge)?
    };
    if image.rgba.is_empty() || image.rgba.len() != image.width * image.height * 4 {
        return Err("Invalid raster dimensions".into());
    }
    let render = elapsed_ms(start);
    let start = Instant::now();
    let bytes = document.text(page)?.len();
    println!(
        "{},{edge},{:.3},{render:.3},{:.3},{bytes}",
        page + 1,
        first.unwrap_or(render),
        elapsed_ms(start)
    );
    Ok(())
}

/// A fixed rectangle keeps raster and PNG timing comparable between runs.
fn measure_crop(document: &Document, page: usize) -> Result<(), String> {
    let area = [0.1, 0.12, 0.56, 0.55];
    for edge in [1024, 2048, 4096] {
        let start = Instant::now();
        let image = document.region(page, area, edge)?;
        let raster = elapsed_ms(start);
        let start = Instant::now();
        let png = image.png()?;
        println!(
            "{},{edge},{},{},{raster:.3},{:.3},{}",
            page + 1,
            image.width,
            image.height,
            elapsed_ms(start),
            png.len()
        );
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let usage =
        "Usage: pdf-timings PDFIUM_LIBRARY BOOK.pdf [--metadata-only | --preview | --crop] [--all | PAGE ...]";
    let library = PathBuf::from(args.next().ok_or(usage)?);
    let path = args.next().ok_or(usage)?;
    let start = Instant::now();
    let document = Document::from_file(File::open(path).map_err(|e| e.to_string())?, &library)?;
    eprintln!(
        "{} pages, opened in {:.3} ms",
        document.count,
        elapsed_ms(start)
    );
    let mut args = args.peekable();
    if args.next_if(|arg| arg == "--metadata-only").is_some() {
        let start = Instant::now();
        let indexed = document.metadata_reader().prepare();
        let index_ms = elapsed_ms(start);
        let fields = document.details();
        println!("index_ok,index_ms,fields,total_ms");
        println!(
            "{indexed},{index_ms:.3},{},{:.3}",
            fields.len(),
            elapsed_ms(start)
        );
        return Ok(());
    }
    let start = Instant::now();
    eprintln!(
        "{} metadata fields in {:.3} ms",
        document.details().len(),
        elapsed_ms(start)
    );
    let start = Instant::now();
    eprintln!(
        "{} bookmarks in {:.3} ms",
        document.contents().len(),
        elapsed_ms(start)
    );
    let crop = args.next_if(|arg| arg == "--crop").is_some();
    let progressive = args.next_if(|arg| arg == "--preview").is_some();
    let arguments: Vec<_> = args.collect();
    let pages = if arguments.is_empty() {
        let mut sample = vec![
            0,
            19.min(document.count - 1),
            document.count / 2,
            document.count - 1,
        ];
        sample.sort_unstable();
        sample.dedup();
        sample
    } else if arguments.len() == 1 && arguments[0] == "--all" {
        (0..document.count).collect()
    } else {
        arguments
            .iter()
            .map(|arg| {
                arg.to_str()
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|n| (1..=document.count).contains(n))
                    .map(|n| n - 1)
                    .ok_or_else(|| format!("Expected a page number from 1 to {}", document.count))
            })
            .collect::<Result<Vec<_>, _>>()?
    };
    if crop {
        println!("page,long_edge_px,crop_width,crop_height,crop_raster_ms,png_ms,png_bytes");
    } else {
        println!("page,long_edge_px,first_raster_ms,final_raster_ms,text_ms,text_bytes");
    }
    let mut errors = 0;
    for page in pages {
        let result = if crop {
            measure_crop(&document, page)
        } else {
            measure(&document, page, progressive)
        };
        if let Err(message) = result {
            errors += 1;
            eprintln!("Page {}: {message}", page + 1);
        }
    }
    if errors > 0 {
        return Err(format!("{errors} unreadable pages"));
    }
    Ok(())
}
