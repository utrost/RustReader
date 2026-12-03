use jni::sys::jbyteArray;
use jni::{
    objects::{JClass, JIntArray},
    sys::{jint, jintArray, jlong, jstring},
    JNIEnv,
};
use reader_core::{comic::Comic, Epub};
use std::os::fd::{AsRawFd, OwnedFd};
use std::{
    collections::HashMap,
    os::fd::BorrowedFd,
    sync::{
        atomic::{AtomicI64, Ordering},
        LazyLock, Mutex,
    },
};

struct Book {
    epub: Epub,
    view: Option<(usize, Vec<reader_core::Figure>, String)>,
}
static BOOKS: LazyLock<Mutex<HashMap<i64, Book>>> = LazyLock::new(Default::default);
static NEXT: AtomicI64 = AtomicI64::new(1);

fn deliver<T: Default>(env: &mut JNIEnv, result: Result<T, String>) -> T {
    result.unwrap_or_else(|e| {
        let _ = env.throw_new("java/io/IOException", e);
        T::default()
    })
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_open(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
) -> jlong {
    let result = (|| {
        if fd < 0 {
            return Err("Invalid document descriptor".into());
        }
        // The Java caller owns an open ParcelFileDescriptor throughout this call.
        let owned = unsafe { BorrowedFd::borrow_raw(fd) }
            .try_clone_to_owned()
            .map_err(|e| e.to_string())?;
        let epub = Epub::from_file(owned.into())?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        BOOKS
            .lock()
            .map_err(|_| "Reader lock unavailable")?
            .insert(id, Book { epub, view: None });
        Ok(id)
    })();
    deliver(&mut env, result)
}
fn with_book<T>(id: i64, f: impl FnOnce(&mut Epub) -> Result<T, String>) -> Result<T, String> {
    let mut books = BOOKS.lock().map_err(|_| "Reader lock unavailable")?;
    f(&mut books.get_mut(&id).ok_or("Document is closed")?.epub)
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
        Ok(e.chapter(index as usize)?.text)
    })
    .and_then(|s| {
        env.new_string(s)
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

type ComicSession = std::sync::Arc<(Comic, Option<OwnedFd>)>;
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
            (Comic::from_zip(owned.into())?, None)
        } else {
            let path = std::path::PathBuf::from(format!("/proc/self/fd/{}", owned.as_raw_fd()));
            let cache: String = env.get_string(&cache).map_err(|e| e.to_string())?.into();
            (
                Comic::from_rar_cached(&path, Some(std::path::Path::new(&cache)))?,
                Some(owned),
            )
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
    f(&session.0)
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

static PDFS: LazyLock<Mutex<HashMap<i64, std::sync::Arc<reader_pdf::Document>>>> =
    LazyLock::new(Default::default);

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_openPdf(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    library: jni::objects::JString,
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
        let document =
            reader_pdf::Document::from_file(owned.into(), std::path::Path::new(&library))?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        PDFS.lock()
            .map_err(|_| "PDF lock unavailable")?
            .insert(id, std::sync::Arc::new(document));
        Ok(id)
    })();
    deliver(&mut env, result)
}

fn pdf(id: i64) -> Result<std::sync::Arc<reader_pdf::Document>, String> {
    PDFS.lock()
        .map_err(|_| "PDF lock unavailable")?
        .get(&id)
        .cloned()
        .ok_or_else(|| "PDF closed".into())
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
    let result = pdf(id)
        .and_then(|book| book.search_text(index as usize))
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
    query: jni::objects::JString,
    occurrence: jint,
) -> jni::sys::jfloatArray {
    let result = (|| {
        let term: String = env.get_string(&query).map_err(|e| e.to_string())?.into();
        let bounds = pdf(id)?.match_bounds(index as usize, &term, occurrence as usize)?;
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
        let mut books = BOOKS.lock().map_err(|_| "Reader lock unavailable")?;
        let book = books.get_mut(&id).ok_or("Document is closed")?;
        let chapter = book.epub.chapter(index as usize)?;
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
            serde_json::json!({"figures":entries,"imageOnly":chapter.image_only,"anchor":anchor,"spans":spans,"links":links,"headings":headings})
                .to_string();
        book.view = Some((index as usize, chapter.figures, info));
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
            .2;
        env.new_string(info)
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
            let (current, figures, _) = book.view.as_ref().ok_or("No chapter loaded")?;
            if *current != chapter as usize {
                return Err("Chapter has changed".into());
            }
            (
                book.epub.resources.clone(),
                figures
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
