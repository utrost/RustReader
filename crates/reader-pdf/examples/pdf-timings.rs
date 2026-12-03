//! Measure native PDF operations with the packaged engine and a 984-pixel-wide viewport.
use reader_pdf::Document;
use std::{fs::File, path::PathBuf, time::Instant};

fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

fn measure(document: &Document, page: usize) -> Result<(), String> {
    let start = Instant::now();
    let [width, height] = document.page_size(page)?;
    let longest = width.max(height);
    let edge = ((longest * 984. / width / 64.).ceil() * 64.)
        .min(longest * (8_000_000. / (width * height)).sqrt())
        .clamp(1., 4096.) as u16;
    let image = document.render(page, edge)?;
    if image.rgba.is_empty() || image.rgba.len() != image.width * image.height * 4 {
        return Err("Invalid raster dimensions".into());
    }
    let render = elapsed_ms(start);
    let start = Instant::now();
    let bytes = document.text(page)?.len();
    println!(
        "{},{edge},{render:.3},{:.3},{bytes}",
        page + 1,
        elapsed_ms(start)
    );
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let usage = "Usage: pdf-timings PDFIUM_LIBRARY BOOK.pdf [--all | PAGE ...]";
    let library = PathBuf::from(args.next().ok_or(usage)?);
    let path = args.next().ok_or(usage)?;
    let start = Instant::now();
    let document = Document::from_file(File::open(path).map_err(|e| e.to_string())?, &library)?;
    eprintln!(
        "{} pages, opened in {:.3} ms",
        document.count,
        elapsed_ms(start)
    );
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
    println!("page,long_edge_px,render_ms,text_ms,text_bytes");
    let mut errors = 0;
    for page in pages {
        if let Err(message) = measure(&document, page) {
            errors += 1;
            eprintln!("Page {}: {message}", page + 1);
        }
    }
    if errors > 0 {
        return Err(format!("{errors} unreadable pages"));
    }
    Ok(())
}
