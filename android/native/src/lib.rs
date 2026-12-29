mod comic;
mod epub;
mod pdf;
use comic::COMICS;
use epub::{with_book, BOOKS};
use pdf::{pdf, pdf_book, pdf_citation, PDFS};
mod cloud;
mod metadata_editor;
mod passage;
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

fn metadata_file(fd: jint) -> Result<std::fs::File, String> {
    if fd < 0 {
        return Err("Invalid document descriptor".into());
    }
    // Java holds this descriptor open throughout the native call.
    unsafe { BorrowedFd::borrow_raw(fd) }
        .try_clone_to_owned()
        .map(Into::into)
        .map_err(|e| e.to_string())
}

fn embedded_record(
    file: std::fs::File,
    format: jint,
    library: &str,
) -> Result<reader_core::record::Record, String> {
    match format {
        0 => reader_core::epub_record(file, false),
        1 => reader_pdf::Document::from_file(file, std::path::Path::new(library))?
            .metadata_record(false),
        2 => Ok(Comic::from_file(file, true, None)?.metadata_record()),
        _ => Err("Unknown document format".into()),
    }
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_embeddedFields(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    format: jint,
    library: jni::objects::JString,
) -> jstring {
    let result = (|| {
        let library: String = env.get_string(&library).map_err(|e| e.to_string())?.into();
        let rows = embedded_record(metadata_file(fd)?, format, &library)?.embedded_fields();
        let json = serde_json::to_string(&rows).map_err(|e| e.to_string())?;
        env.new_string(json)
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
    format: jint,
    name: jni::objects::JString,
    library: jni::objects::JString,
    output: jni::objects::JString,
) {
    let result = (|| {
        let name: String = env.get_string(&name).map_err(|e| e.to_string())?.into();
        let library: String = env.get_string(&library).map_err(|e| e.to_string())?.into();
        let target: String = env.get_string(&output).map_err(|e| e.to_string())?.into();
        let report = reader_core::record::Report::read(metadata_file(fd)?, name, |file| {
            embedded_record(file, format, &library)
        })?;
        let out = std::fs::File::create(target).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(out, &report).map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

// The Rust parser emits sorted UTF-8 boundaries. Android uses UTF-16 indices.

/// An empty destination requests the embedded text. Image output stays in the app cache.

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
