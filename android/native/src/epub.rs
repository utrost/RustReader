use super::*;

pub(super) struct Book {
    pub(super) cache: Option<reader_core::search_cache::SearchCache>,
    pub(super) epub: std::sync::Arc<Epub>,
    pub(super) view: Option<ChapterView>,
}

pub(super) struct ChapterView {
    pub(super) index: usize,
    pub(super) figures: Vec<reader_core::Figure>,
    pub(super) info: String,
    pub(super) locations: reader_core::citation::ChapterLocations,
}
pub(super) static BOOKS: LazyLock<Mutex<HashMap<i64, Book>>> = LazyLock::new(Default::default);

pub(super) fn with_book<T>(
    id: i64,
    f: impl FnOnce(&Epub) -> Result<T, String>,
) -> Result<T, String> {
    let epub = BOOKS
        .lock()
        .map_err(|_| "Reader lock unavailable")?
        .get(&id)
        .ok_or("Document is closed")?
        .epub
        .clone();
    f(&epub)
}

fn utf16_cursor(text: &str) -> impl FnMut(usize) -> usize + '_ {
    let (mut bytes, mut units) = (0, 0);
    move |end| {
        units += text[bytes..end].encode_utf16().count();
        bytes = end;
        units
    }
}

fn register(
    epub: Epub,
    cache: Option<reader_core::search_cache::SearchCache>,
) -> Result<i64, String> {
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
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_openMarkdown(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    name: jni::objects::JString,
    scratch: jni::objects::JString,
    images: jni::objects::JObject,
) -> jlong {
    use std::{os::fd::FromRawFd, path::Path};
    let result = (|| {
        let file = metadata_file(fd)?;
        let name: String = env.get_string(&name).map_err(|e| e.to_string())?.into();
        let scratch: String = env.get_string(&scratch).map_err(|e| e.to_string())?.into();
        let epub =
            reader_core::markdown::from_file(file, &name, Path::new(&scratch), |relative| {
                let path = env.new_string(relative).ok()?;
                let result = env.call_method(
                    &images,
                    "openImage",
                    "(Ljava/lang/String;)I",
                    &[(&path).into()],
                );
                let _ = env.delete_local_ref(path);
                let fd = result.ok()?.i().ok()?;
                // MarkdownImages.detachFd transfers ownership to this call.
                (fd >= 0).then(|| unsafe { std::fs::File::from_raw_fd(fd) })
            })?;
        register(epub, None)
    })();
    deliver(&mut env, result)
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
        register(epub, cache)
    })();
    deliver(&mut env, result)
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
                    u8::from(style.bold)
                        | (u8::from(style.italic) << 1)
                        | (u8::from(style.monospace) << 2),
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
