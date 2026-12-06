mod cloud;
mod metadata_editor;
mod search;
use jni::sys::jbyteArray;
use jni::{
    objects::{JClass, JIntArray},
    sys::{jboolean, jint, jintArray, jlong, jstring},
    JNIEnv,
};
use reader_core::{comic::Comic, Epub};
use std::{
    collections::HashMap,
    os::fd::BorrowedFd,
    sync::{
        atomic::{AtomicI64, Ordering},
        LazyLock, Mutex,
    },
};

struct Book {
    cache: Option<reader_core::search_cache::SearchCache>,
    epub: std::sync::Arc<Epub>,
    view: Option<ChapterView>,
}

struct ChapterView {
    index: usize,
    figures: Vec<reader_core::Figure>,
    info: String,
    locations: reader_core::citation::ChapterLocations,
}
static BOOKS: LazyLock<Mutex<HashMap<i64, Book>>> = LazyLock::new(Default::default);
static NEXT: AtomicI64 = AtomicI64::new(1);

fn deliver<T: Default>(env: &mut JNIEnv, result: Result<T, String>) -> T {
    result.unwrap_or_else(|e| {
        let _ = env.throw_new("java/io/IOException", e);
        T::default()
    })
}

fn search_cache(
    env: &mut JNIEnv,
    file: &std::fs::File,
    identity: jni::objects::JString,
    root: jni::objects::JString,
) -> Result<Option<reader_core::search_cache::SearchCache>, String> {
    let identity: String = env.get_string(&identity).map_err(|e| e.to_string())?.into();
    let root: String = env.get_string(&root).map_err(|e| e.to_string())?.into();
    Ok(reader_core::search_cache::SearchCache::from_file(
        identity.as_bytes(),
        file,
        std::path::Path::new(&root),
    ))
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_open(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    identity: jni::objects::JString,
    root: jni::objects::JString,
) -> jlong {
    let result = (|| {
        if fd < 0 {
            return Err("Invalid document descriptor".into());
        }
        // The Java caller owns an open ParcelFileDescriptor throughout this call.
        let owned = unsafe { BorrowedFd::borrow_raw(fd) }
            .try_clone_to_owned()
            .map_err(|e| e.to_string())?;
        let file = std::fs::File::from(owned);
        let cache = search_cache(&mut env, &file, identity, root)?;
        let epub = Epub::from_file(file)?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        BOOKS.lock().map_err(|_| "Reader lock unavailable")?.insert(
            id,
            Book {
                epub: std::sync::Arc::new(epub),
                view: None,
                cache,
            },
        );
        Ok(id)
    })();
    deliver(&mut env, result)
}
fn with_book<T>(id: i64, f: impl FnOnce(&Epub) -> Result<T, String>) -> Result<T, String> {
    let epub = BOOKS
        .lock()
        .map_err(|_| "Reader lock unavailable")?
        .get(&id)
        .ok_or("Document is closed")?
        .epub
        .clone();
    f(&epub)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_outline(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
) -> jstring {
    let result = with_book(id, |e| {
        let contents: Vec<_> = e
            .contents
            .iter()
            .map(|n| (n.chapter, &n.fragment, &n.label, n.depth))
            .collect();
        Ok(
            serde_json::json!({"chapters":e.chapters,"fields":e.fields,"contents":contents})
                .to_string(),
        )
    })
    .and_then(|s| {
        env.new_string(s)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    });
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_progressIndex(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
) -> jni::sys::jlongArray {
    let result = with_book(id, |e| Ok(e.progress_indexer())).and_then(|build| {
        let offsets = build();
        let array = env
            .new_long_array(offsets.len() as i32)
            .map_err(|e| e.to_string())?;
        env.set_long_array_region(&array, 0, &offsets)
            .map_err(|e| e.to_string())?;
        Ok(array.into_raw())
    });
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_chapter(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
) -> jstring {
    let result = with_book(id, |e| {
        if index < 0 || index as usize >= e.chapters.len() {
            return Err("Invalid chapter".into());
        }
        e.search_text(index as usize)
    })
    .and_then(|s| {
        env.new_string(s.as_ref())
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    });
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_close(_: JNIEnv, _: JClass, id: jlong) {
    if let Ok(mut books) = BOOKS.lock() {
        books.remove(&id);
    }
    if let Ok(mut pdfs) = PDFS.lock() {
        pdfs.remove(&id);
    }
    if let Ok(mut comics) = COMICS.lock() {
        comics.remove(&id);
    }
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pages(
    mut env: JNIEnv,
    _: JClass,
    ends: JIntArray,
    bottoms: JIntArray,
    height: jint,
    headings: JIntArray,
) -> jintArray {
    let result = (|| -> jni::errors::Result<_> {
        let len = env.get_array_length(&ends)? as usize;
        let mut ends_buf = vec![0; len];
        let mut bottom_buf = vec![0; len];
        env.get_int_array_region(&ends, 0, &mut ends_buf)?;
        env.get_int_array_region(&bottoms, 0, &mut bottom_buf)?;
        let mut pairs = vec![0; env.get_array_length(&headings)? as usize];
        env.get_int_array_region(&headings, 0, &mut pairs)?;
        let headings: Vec<_> = pairs
            .chunks_exact(2)
            .map(|p| (p[0] as usize, p[1] as usize))
            .collect();
        let mut starts = vec![0];
        let mut i = 0;
        while i < len {
            let origin = if i == 0 { 0 } else { bottom_buf[i - 1] };
            let rows = (i..len).map(|j| (j - i + 1, (bottom_buf[j] - origin) as f32));
            let mut next = i + reader_core::fitted_end(rows, height.max(1) as f32);
            if next < len {
                let candidate = ends_buf[next - 1] as usize;
                let end = reader_core::heading_break(
                    *starts.last().unwrap() as usize,
                    candidate,
                    &headings,
                );
                if end < candidate {
                    next = ends_buf.partition_point(|&n| n as usize <= end).max(i + 1);
                }
                starts.push(ends_buf[next - 1]);
            }
            i = next;
        }
        let array = env.new_int_array(starts.len() as i32)?;
        env.set_int_array_region(&array, 0, &starts)?;
        Ok(array.into_raw())
    })()
    .map_err(|e| e.to_string());
    deliver(&mut env, result)
}

type ComicSession = std::sync::Arc<Comic>;
static COMICS: LazyLock<Mutex<HashMap<i64, ComicSession>>> = LazyLock::new(Default::default);
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_openComic(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    zip: jni::sys::jboolean,
    cache: jni::objects::JString,
) -> jlong {
    let result = (|| {
        if fd < 0 {
            return Err("Invalid comic descriptor".into());
        }
        // Retain an owned descriptor for the whole archive session.
        let owned = unsafe { BorrowedFd::borrow_raw(fd) }
            .try_clone_to_owned()
            .map_err(|e| e.to_string())?;
        let session = if zip != 0 {
            Comic::from_zip(owned.into())?
        } else {
            let cache: String = env.get_string(&cache).map_err(|e| e.to_string())?.into();
            Comic::from_rar_file(owned.into(), Some(std::path::Path::new(&cache)))?
        };
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        COMICS
            .lock()
            .map_err(|_| "Comic lock unavailable")?
            .insert(id, std::sync::Arc::new(session));
        Ok(id)
    })();
    deliver(&mut env, result)
}
fn with_comic<T>(id: i64, f: impl FnOnce(&Comic) -> Result<T, String>) -> Result<T, String> {
    let session = COMICS
        .lock()
        .map_err(|_| "Comic lock unavailable")?
        .get(&id)
        .cloned()
        .ok_or("Comic is closed")?;
    f(&session)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_comicInfo(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    details: jni::sys::jboolean,
) -> jstring {
    let result = with_comic(id, |c| {
        let fields = if details != 0 {
            c.details()
        } else {
            c.known_fields()
        };
        Ok(
            serde_json::json!({"count":c.count(),"fields":fields,"pending":c.details_pending()})
                .to_string(),
        )
    })
    .and_then(|s| {
        env.new_string(s)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    });
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_comicPage(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    page: jint,
) -> jbyteArray {
    let result = with_comic(id, |c| c.page_bytes(page as usize)).and_then(|s| {
        env.byte_array_from_slice(&s)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    });
    deliver(&mut env, result)
}

#[derive(Clone)]
struct PdfBook {
    ocr: reader_core::ocr::Pages,
    doc: std::sync::Arc<reader_pdf::Document>,
    cache: Option<reader_core::search_cache::SearchCache>,
}
static PDFS: LazyLock<Mutex<HashMap<i64, PdfBook>>> = LazyLock::new(Default::default);

impl PdfBook {
    fn searchable(&self, index: usize, cache: bool) -> Result<std::sync::Arc<str>, String> {
        let extract = || self.doc.search_text(index);
        let text = match self.cache.as_ref().filter(|_| cache) {
            Some(c) => c.text(index, extract),
            None => extract(),
        }?;
        Ok(self.ocr.text(index, text))
    }
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_ocrSource(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
) -> jint {
    match pdf_book(id) {
        Ok(book) => book
            .ocr
            .get(index as usize)
            .and_then(|p| p.use_for_embedded)
            .map_or(-1, jint::from),
        Err(e) => {
            let _ = env.throw_new("java/io/IOException", e);
            -1
        }
    }
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_setOcrSource(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    recognized: jboolean,
) {
    let result = pdf_book(id).and_then(|b| b.ocr.set_source(index as usize, recognized != 0));
    deliver(&mut env, result);
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_needsOcr(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    language: jni::objects::JString,
    include_embedded: jni::sys::jboolean,
) -> jboolean {
    let result = (|| {
        let lang: String = env.get_string(&language).map_err(|e| e.to_string())?.into();
        let book = pdf_book(id)?;
        let page = index as usize;
        Ok(book.ocr.needs_recognition(
            page,
            !book.doc.search_text(page)?.trim().is_empty(),
            &lang,
            include_embedded != 0,
        ) as jboolean)
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_storeOcr(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    layout: jni::objects::JString,
    language: jni::objects::JString,
    include_embedded: jni::sys::jboolean,
) -> jstring {
    let result = (|| {
        let book = pdf_book(id)?;
        let html: String = env.get_string(&layout).map_err(|e| e.to_string())?.into();
        let lang: String = env.get_string(&language).map_err(|e| e.to_string())?.into();
        let mut page = reader_core::ocr::Page::from_hocr(&html, &lang)?;
        let text = env
            .new_string(&page.text)
            .map_err(|e| e.to_string())?
            .into_raw();
        if index < 0 || index as usize >= book.doc.count {
            return Err("Invalid physical page".into());
        }
        let n = index as usize;
        page.use_for_embedded = (!book.doc.search_text(n)?.trim().is_empty()).then(|| {
            include_embedded != 0
                || book
                    .ocr
                    .get(n)
                    .is_some_and(|p| p.use_for_embedded == Some(true))
        });
        book.ocr.put(n, page);
        Ok(text)
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_openPdf(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    library: jni::objects::JString,
    identity: jni::objects::JString,
    root: jni::objects::JString,
) -> jlong {
    let result = (|| {
        if fd < 0 {
            return Err("Invalid PDF descriptor".into());
        }
        let library: String = env.get_string(&library).map_err(|e| e.to_string())?.into();
        // Java holds the descriptor through this call; retain our own for later pages.
        let owned = unsafe { BorrowedFd::borrow_raw(fd) }
            .try_clone_to_owned()
            .map_err(|e| e.to_string())?;
        let file = std::fs::File::from(owned);
        let cache = search_cache(&mut env, &file, identity, root)?;
        let document = reader_pdf::Document::from_file(file, std::path::Path::new(&library))?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        PDFS.lock().map_err(|_| "PDF lock unavailable")?.insert(
            id,
            PdfBook {
                ocr: reader_core::ocr::Pages::new(cache.as_ref()),
                doc: std::sync::Arc::new(document),
                cache,
            },
        );
        Ok(id)
    })();
    deliver(&mut env, result)
}

fn pdf(id: i64) -> Result<std::sync::Arc<reader_pdf::Document>, String> {
    Ok(pdf_book(id)?.doc)
}
fn pdf_book(id: i64) -> Result<PdfBook, String> {
    PDFS.lock()
        .map_err(|_| "PDF lock unavailable")?
        .get(&id)
        .cloned()
        .ok_or_else(|| "PDF closed".into())
}

fn pdf_citation(
    doc: &reader_pdf::Document,
    page: usize,
    last: usize,
    filename: &str,
) -> Result<String, String> {
    let label = doc.page_info(page).map(|p| p.label).unwrap_or_default();
    let last_label = if page != last {
        doc.page_info(last)?.label
    } else {
        String::new()
    };
    let location = reader_core::citation::pdf_span(
        page,
        &label,
        (page != last).then_some((last, last_label.as_str())),
        doc.contents(),
    );
    let book = reader_core::citation::bibliography(doc.details(), filename, true);
    Ok(format!("{book} · {location}"))
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfSource(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    page: jint,
    end: jint,
    filename: jni::objects::JString,
) -> jstring {
    let result = (|| {
        let filename: String = env.get_string(&filename).map_err(|e| e.to_string())?.into();
        let doc = pdf(id)?;
        let page = usize::try_from(page).map_err(|e| e.to_string())?;
        let last = usize::try_from(end).map_err(|e| e.to_string())?;
        env.new_string(pdf_citation(&doc, page, last, &filename)?)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_epubSource(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    start: jint,
    end: jint,
    page: jint,
    paragraph: jint,
    filename: jni::objects::JString,
) -> jstring {
    let result = (|| {
        let filename: String = env.get_string(&filename).map_err(|e| e.to_string())?.into();
        let books = BOOKS.lock().map_err(|_| "Reader lock unavailable")?;
        let book = books.get(&id).ok_or("Document closed")?;
        let view = book
            .view
            .as_ref()
            .filter(|v| v.index == index as usize)
            .ok_or("Chapter has changed")?;
        let location = view.locations.location(
            start as usize,
            end as usize,
            (page > 0).then_some(page as usize),
            paragraph as usize,
        );
        let source = reader_core::citation::bibliography(&book.epub.fields, &filename, false);
        env.new_string(format!("{source} · {location}"))
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_writeMetadata(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    is_pdf: jni::sys::jboolean,
    name: jni::objects::JString,
    library: jni::objects::JString,
    output: jni::objects::JString,
) {
    let result = (|| {
        if fd < 0 {
            return Err("Invalid document descriptor".into());
        }
        // The export worker owns a fresh descriptor for the duration of this call.
        let owned = unsafe { BorrowedFd::borrow_raw(fd) }
            .try_clone_to_owned()
            .map_err(|e| e.to_string())?;
        let name: String = env.get_string(&name).map_err(|e| e.to_string())?.into();
        let library: String = env.get_string(&library).map_err(|e| e.to_string())?.into();
        let target: String = env.get_string(&output).map_err(|e| e.to_string())?.into();
        let report = reader_core::record::Report::read(owned.into(), name, |file| {
            if is_pdf != 0 {
                reader_pdf::Document::from_file(file, std::path::Path::new(&library))?
                    .metadata_record(false)
            } else {
                reader_core::epub_record(file, false)
            }
        })?;
        let out = std::fs::File::create(target).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(out, &report).map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfInfo(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    contents: jni::sys::jboolean,
) -> jstring {
    let result = pdf(id)
        .map(|book| {
            if contents != 0 {
                serde_json::json!(book.contents()).to_string()
            } else {
                serde_json::json!(book.details()).to_string()
            }
        })
        .and_then(|s| {
            env.new_string(s)
                .map(|s| s.into_raw())
                .map_err(|e| e.to_string())
        });
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfText(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
) -> jstring {
    let result = pdf_book(id)
        .and_then(|book| book.searchable(index as usize, false))
        .and_then(|s| {
            env.new_string(s.as_ref())
                .map(|s| s.into_raw())
                .map_err(|e| e.to_string())
        });
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfMatch(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    start: jint,
    end: jint,
) -> jni::sys::jfloatArray {
    let result = (|| {
        let book = pdf_book(id)?;
        let page = index as usize;
        let bounds = if let Some(ocr) = book.doc.active_ocr(page, &book.ocr)? {
            let byte = |units: jint| -> Option<usize> {
                let mut n = 0;
                for (i, c) in ocr.text.char_indices() {
                    if n == units {
                        return Some(i);
                    }
                    n += c.len_utf16() as i32;
                }
                (n == units).then_some(ocr.text.len())
            };
            ocr.bounds(
                byte(start).ok_or("Invalid UTF-16 start")?
                    ..byte(end).ok_or("Invalid UTF-16 end")?,
            )
        } else {
            book.doc
                .text_range_bounds(page, start as usize..end as usize)?
        };
        let values: Vec<_> = bounds.into_iter().flatten().collect();
        let array = env
            .new_float_array(values.len() as i32)
            .map_err(|e| e.to_string())?;
        env.set_float_array_region(&array, 0, &values)
            .map_err(|e| e.to_string())?;
        Ok(array.into_raw())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfPageInfo(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
) -> jstring {
    let result = pdf(id)
        .and_then(|b| b.page_info(index as usize))
        .and_then(|info| {
            env.new_string(serde_json::json!([info.label, info.links]).to_string())
                .map(|s| s.into_raw())
                .map_err(|e| e.to_string())
        });
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfLink(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    x: f32,
    y: f32,
) -> jstring {
    let result = pdf(id)
        .and_then(|b| b.link_at(index as usize, [x, y]))
        .and_then(|dest| {
            env.new_string(serde_json::json!(dest.map(|d| (d.page, d.point))).to_string())
                .map(|s| s.into_raw())
                .map_err(|e| e.to_string())
        });
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfPageNumber(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    query: jni::objects::JString,
) -> jint {
    let result = env
        .get_string(&query)
        .map(|s| String::from(s))
        .map_err(|e| e.to_string())
        .and_then(|s| pdf(id)?.resolve_page(&s))
        .map(|n| n as jint);
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfSelect(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    x: f32,
    y: f32,
    last: jint,
    end_x: f32,
    end_y: f32,
) -> jstring {
    let result = pdf_book(id)
        .and_then(|book| {
            book.doc.select_spread(
                (index as usize, [x, y]),
                (last as usize, [end_x, end_y]),
                &book.ocr,
            )
        })
        .and_then(|selection| {
            let value = selection
                .map(|s| {
                    let mut quote = s.first.text;
                    let next = s.second.map(|part| {
                        quote.push('\n');
                        quote.push_str(&part.text);
                        part.boxes
                    });
                    serde_json::json!([s.first_page, quote, s.first.boxes, next])
                })
                .unwrap_or(serde_json::Value::Null);
            env.new_string(value.to_string())
                .map(|v| v.into_raw())
                .map_err(|e| e.to_string())
        });
    deliver(&mut env, result)
}

// The Rust parser emits sorted UTF-8 boundaries. Android uses UTF-16 indices.
fn utf16_cursor(text: &str) -> impl FnMut(usize) -> usize + '_ {
    let (mut bytes, mut units) = (0, 0);
    move |end| {
        units += text[bytes..end].encode_utf16().count();
        bytes = end;
        units
    }
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_readChapter(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    fragment: jni::objects::JString,
) -> jstring {
    let result = (|| {
        let chapter = with_book(id, |book| book.chapter(index as usize))?;
        // Android text layout uses UTF-16 indices. Convert the ordered UTF-8
        // anchors in a single pass so illustrated textbooks stay inexpensive.
        let mut to_utf16 = utf16_cursor(&chapter.text);
        let entries: Vec<_> = chapter
            .figures
            .iter()
            .map(|figure| (to_utf16(figure.offset), &figure.label))
            .collect();
        let mut to_utf16 = utf16_cursor(&chapter.text);
        let spans: Vec<_> = chapter
            .spans
            .iter()
            .map(|span| {
                let style = span.style;
                (
                    to_utf16(span.start),
                    to_utf16(span.end),
                    u8::from(style.bold) | (u8::from(style.italic) << 1),
                    style.heading,
                    style.link.map_or(-1, |n| n as i32),
                    style.ink,
                    style
                        .paper
                        .filter(|p| Some(*p) != style.block_paper.or(chapter.paper)),
                    style.block_paper.filter(|p| Some(*p) != chapter.paper),
                )
            })
            .collect();
        let mut to_utf16 = utf16_cursor(&chapter.text);
        let headings: Vec<_> = chapter
            .headings
            .iter()
            .flat_map(|&(begin, end)| [to_utf16(begin), to_utf16(end)])
            .collect();
        let links: Vec<_> = chapter
            .links
            .iter()
            .map(|link| (link.chapter, &link.fragment))
            .collect();
        let target: String = env.get_string(&fragment).map_err(|e| e.to_string())?.into();
        let anchor = chapter
            .anchors
            .get(&target)
            .map(|&b| chapter.text[..b].encode_utf16().count())
            .unwrap_or(0);
        let info =
            serde_json::json!({"paper":chapter.paper,"ink":chapter.ink,"figures":entries,"imageOnly":chapter.image_only,"anchor":anchor,"spans":spans,"links":links,"headings":headings})
                .to_string();
        let mut locations = chapter.locations;
        for labels in [&mut locations.pages, &mut locations.sections] {
            let mut to_utf16 = utf16_cursor(&chapter.text);
            for (offset, _) in labels {
                *offset = to_utf16(*offset);
            }
        }
        BOOKS
            .lock()
            .map_err(|_| "Reader lock unavailable")?
            .get_mut(&id)
            .ok_or("Document is closed")?
            .view = Some(ChapterView {
            index: index as usize,
            figures: chapter.figures,
            info,
            locations,
        });
        env.new_string(chapter.text.as_str())
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_figures(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
) -> jstring {
    let result = (|| {
        let books = BOOKS.lock().map_err(|_| "Reader lock unavailable")?;
        let info = &books
            .get(&id)
            .and_then(|b| b.view.as_ref())
            .ok_or("No chapter loaded")?
            .info;
        env.new_string(info)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_imageSizes(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    page: jint,
) -> jintArray {
    let result = pdf(id)
        .and_then(|b| b.image_sizes(page as usize))
        .and_then(|sizes| {
            let values = sizes.as_flattened();
            let arr = env
                .new_int_array(values.len() as i32)
                .map_err(|e| e.to_string())?;
            env.set_int_array_region(&arr, 0, values)
                .map_err(|e| e.to_string())?;
            Ok(arr.into_raw())
        });
    deliver(&mut env, result)
}

/// An empty destination requests the embedded text. Image output stays in the app cache.
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfPageSize(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
) -> jni::sys::jfloatArray {
    let result = (|| {
        let size = pdf(id)?.page_size(index as usize)?;
        let array = env.new_float_array(2).map_err(|e| e.to_string())?;
        env.set_float_array_region(&array, 0, &size)
            .map_err(|e| e.to_string())?;
        Ok(array.into_raw())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_adjustCrop(
    mut env: JNIEnv,
    _: JClass,
    original: jni::objects::JFloatArray,
    from_x: f32,
    from_y: f32,
    to_x: f32,
    to_y: f32,
    radius_x: f32,
    radius_y: f32,
    result: jni::objects::JFloatArray,
) {
    use reader_core::extraction::crop;
    let update = (|| {
        let mut b = [0.; 4];
        env.get_float_array_region(&original, 0, &mut b)
            .map_err(|e| e.to_string())?;
        let from = [from_x, from_y];
        let grip = crop::hit(b, from, [radius_x, radius_y]);
        let bounds = crop::adjust(b, from, [to_x, to_y], grip);
        env.set_float_array_region(&result, 0, &bounds)
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, update);
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfRegion(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    page: jint,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    edge: jint,
    output: jni::objects::JString,
) -> jstring {
    let result = (|| {
        let doc = pdf(id)?;
        let bounds = [left, top, right, bottom];
        let path: String = env.get_string(&output).map_err(|e| e.to_string())?.into();
        let reply = if path.is_empty() {
            let text = doc.region_passage(page as usize, bounds, &pdf_book(id)?.ocr)?;
            if text.trim().is_empty() {
                return Err("The selected region contains no selectable text.".into());
            }
            text
        } else {
            std::fs::write(
                path,
                doc.region(
                    page as usize,
                    bounds,
                    u16::try_from(edge).map_err(|_| "Invalid crop resolution")?,
                )?
                .png()?,
            )
            .map_err(|e| e.to_string())?;
            "png".into()
        };
        env.new_string(reply)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
fn check_progress(
    env: &mut JNIEnv,
    callback: &jni::objects::JObject,
    number: usize,
) -> Result<(), String> {
    let n = jint::try_from(number).map_err(|e| e.to_string())?;
    let keep_going = env
        .call_method(callback, "test", "(I)Z", &[jni::objects::JValue::Int(n)])
        .and_then(|v| v.z())
        .map_err(|e| e.to_string())?;
    if keep_going {
        Ok(())
    } else {
        Err("Cancelled".into())
    }
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_epubQuotation(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    chapter_a: jint,
    start_a: jint,
    end_a: jint,
    chapter_b: jint,
    start_b: jint,
    end_b: jint,
    name: jni::objects::JString,
    progress: jni::objects::JObject,
) -> jstring {
    use reader_core::extraction::quote::{Endpoint, Offsets, Quotation};
    let result = (|| {
        let name: String = env.get_string(&name).map_err(|e| e.to_string())?.into();
        let endpoint = |chapter, start, end| Endpoint {
            chapter: chapter as usize,
            words: start as usize..end as usize,
        };
        let json = with_book(id, |book| {
            let quote = Quotation::between(
                book,
                endpoint(chapter_a, start_a, end_a),
                endpoint(chapter_b, start_b, end_b),
                Offsets::Utf16,
                |n| check_progress(&mut env, &progress, n),
            )?;
            let bibliography = reader_core::citation::bibliography(&book.fields, &name, false);
            Ok(serde_json::json!([quote, bibliography]).to_string())
        })?;
        env.new_string(json)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_readPassage(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    is_pdf: jni::sys::jboolean,
    first: jint,
    last: jint,
    name: jni::objects::JString,
    source: jni::sys::jboolean,
    progress: jni::objects::JObject,
) -> jstring {
    let result = (|| {
        let name: String = env.get_string(&name).map_err(|e| e.to_string())?.into();
        let mut passage = reader_core::extraction::Passage::default();
        if first < 1 || last < first {
            return Err("Invalid selection range".into());
        }
        if is_pdf != 0 {
            let book = pdf_book(id)?;
            if last as usize > book.doc.count {
                return Err("Invalid PDF page range".into());
            }
            if source != 0 {
                passage.bibliography =
                    reader_core::citation::bibliography(book.doc.details(), &name, true);
            }
            for n in first..=last {
                check_progress(&mut env, &progress, n as usize)?;
                book.doc
                    .append_passage_page(&mut passage, (n - 1) as usize, &book.ocr)?;
            }
        } else {
            if source != 0 {
                passage.bibliography = with_book(id, |b| {
                    Ok(reader_core::citation::bibliography(&b.fields, &name, false))
                })?;
            }
            for n in first..=last {
                check_progress(&mut env, &progress, n as usize)?;
                with_book(id, |b| passage.push_chapter(b, (n - 1) as usize))?;
            }
        }
        let mut passage = passage.finish()?;
        let (mut byte, mut utf16) = (0, 0);
        for (offset, _) in &mut passage.anchors {
            utf16 += passage.text[byte..*offset].encode_utf16().count();
            byte = *offset;
            *offset = utf16;
        }
        let json = serde_json::json!([
            passage.text,
            passage.bibliography,
            passage.anchors,
            passage.skipped
        ])
        .to_string();
        env.new_string(json)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_extractRange(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    is_pdf: jni::sys::jboolean,
    first: jint,
    last: jint,
    output: jni::objects::JString,
    progress: jni::objects::JObject,
) {
    use reader_core::extraction::{write_range, Section};
    use std::io::Write;
    let result = (|| {
        let path: String = env.get_string(&output).map_err(|e| e.to_string())?.into();
        let mut out =
            std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
        if is_pdf != 0 {
            let doc = pdf(id)?;
            write_range(
                first as usize,
                last as usize,
                doc.count,
                &mut out,
                |index| {
                    check_progress(&mut env, &progress, index + 1)?;
                    let text = pdf_book(id)?.searchable(index, false)?;
                    let text = if text.trim().is_empty() {
                        "[No embedded text on this page]".into()
                    } else {
                        text.into()
                    };
                    Ok(Section::page(index, text))
                },
            )?;
        } else {
            let count = with_book(id, |b| Ok(b.chapters.len()))?;
            write_range(first as usize, last as usize, count, &mut out, |index| {
                check_progress(&mut env, &progress, index + 1)?;
                with_book(id, |book| Section::chapter(book, index))
            })?;
        }
        check_progress(&mut env, &progress, last as usize)?;
        out.flush().map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_extractFile(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    is_pdf: jni::sys::jboolean,
    section: jint,
    item: jint,
    output: jni::objects::JString,
) -> jstring {
    let result = (|| {
        let section = usize::try_from(section).map_err(|e| e.to_string())?;
        let (ext, bytes) = if is_pdf != 0 {
            let book = pdf(id)?;
            match item {
                -2 => ("png", book.page_png(section)?),
                -1 => {
                    let text = pdf_book(id)?.searchable(section, false)?;
                    if text.trim().is_empty() {
                        return Err(
                            "This page has no embedded text. Choose Save page as PNG.".into()
                        );
                    }
                    ("txt", text.as_bytes().to_vec())
                }
                n if n >= 0 => ("png", book.image_png(section, n as usize)?),
                _ => return Err("Invalid image".into()),
            }
        } else if item == -1 {
            (
                "txt",
                with_book(id, |e| Ok(e.chapter(section)?.text.into_bytes()))?,
            )
        } else {
            let (resources, path) = {
                let books = BOOKS.lock().map_err(|_| "Reader lock unavailable")?;
                let book = books.get(&id).ok_or("Document closed")?;
                let view = book.view.as_ref().ok_or("No chapter loaded")?;
                if view.index != section {
                    return Err("Chapter has changed".into());
                }
                (
                    book.epub.resources.clone(),
                    view.figures
                        .get(item as usize)
                        .ok_or("Invalid illustration")?
                        .path
                        .clone(),
                )
            };
            resources.original_image(&path)?
        };
        let path: String = env.get_string(&output).map_err(|e| e.to_string())?.into();
        std::fs::write(path, bytes).map_err(|e| e.to_string())?;
        env.new_string(ext)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_figure(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    chapter: jint,
    index: jint,
) -> jbyteArray {
    let result = (|| {
        let (resources, path) = {
            let books = BOOKS.lock().map_err(|_| "Reader lock unavailable")?;
            let book = books.get(&id).ok_or("Document closed")?;
            let view = book.view.as_ref().ok_or("No chapter loaded")?;
            if view.index != chapter as usize {
                return Err("Chapter has changed".into());
            }
            (
                book.epub.resources.clone(),
                view.figures
                    .get(index as usize)
                    .ok_or("Invalid illustration")?
                    .path
                    .clone(),
            )
        };
        let bytes = resources.image(&path)?;
        env.byte_array_from_slice(&bytes)
            .map(|a| a.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pageItems(
    mut env: JNIEnv,
    _: JClass,
    starts: JIntArray,
    offsets: JIntArray,
    length: jint,
    only: jni::sys::jboolean,
) -> jintArray {
    let result = (|| -> jni::errors::Result<_> {
        let mut pages = vec![0; env.get_array_length(&starts)? as usize];
        let mut figures = vec![0; env.get_array_length(&offsets)? as usize];
        env.get_int_array_region(&starts, 0, &mut pages)?;
        env.get_int_array_region(&offsets, 0, &mut figures)?;
        let offsets: Vec<_> = figures.into_iter().map(|n| n as usize).collect();
        let mut sequence = Vec::new();
        for (page, &start) in pages.iter().enumerate() {
            let end = pages.get(page + 1);
            let items = reader_core::page_items(
                &offsets,
                start as usize,
                end.copied().unwrap_or(length) as usize,
                end.is_none(),
                only != 0,
            );
            sequence.extend(
                items
                    .into_iter()
                    .map(|f| f.map_or(!(page as i32), |i| i as i32)),
            );
            if only != 0 {
                break;
            }
        }
        let a = env.new_int_array(sequence.len() as i32)?;
        env.set_int_array_region(&a, 0, &sequence)?;
        Ok(a.into_raw())
    })()
    .map_err(|e| e.to_string());
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_define(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    word: jni::objects::JString,
) -> jstring {
    let result = (|| {
        if fd < 0 {
            return Err("Invalid dictionary.".into());
        }
        let word: String = env.get_string(&word).map_err(|e| e.to_string())?.into();
        let file = unsafe { BorrowedFd::borrow_raw(fd) }
            .try_clone_to_owned()
            .map_err(|e| e.to_string())?;
        let text = reader_core::dictionary::lookup(file.into(), &word)?;
        env.new_string(text)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_contentBounds(
    mut env: JNIEnv,
    _: JClass,
    width: jint,
    height: jint,
    pixels: JIntArray,
) -> jni::sys::jfloatArray {
    let result = (|| {
        let (w, h) = (width as usize, height as usize);
        let len = w
            .checked_mul(h)
            .filter(|n| *n <= 384 * 384 && *n > 0)
            .ok_or("Invalid content preview")?;
        let mut data = vec![0; len];
        env.get_int_array_region(&pixels, 0, &mut data)
            .map_err(|e| e.to_string())?;
        let bounds = reader_core::extraction::margins::detect(w, h, |x, y| {
            let [_, r, g, b] = data[y * w + x].to_be_bytes();
            [r, g, b]
        });
        let array = env.new_float_array(4).map_err(|e| e.to_string())?;
        env.set_float_array_region(&array, 0, &bounds)
            .map_err(|e| e.to_string())?;
        Ok(array.into_raw())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_readingBounds(
    mut env: JNIEnv,
    _: JClass,
    raw: jni::objects::JFloatArray,
    previous: f32,
    next: f32,
    padding: f32,
) -> jni::sys::jfloatArray {
    let result = (|| {
        let mut bounds = [0.; 4];
        env.get_float_array_region(&raw, 0, &mut bounds)
            .map_err(|e| e.to_string())?;
        let crop =
            reader_core::extraction::margins::reading_bounds(bounds, [previous, next], padding);
        let out = env.new_float_array(4).map_err(|e| e.to_string())?;
        env.set_float_array_region(&out, 0, &crop)
            .map_err(|e| e.to_string())?;
        Ok(out.into_raw())
    })();
    deliver(&mut env, result)
}
