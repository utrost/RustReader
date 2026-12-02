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

static BOOKS: LazyLock<Mutex<HashMap<i64, Epub>>> = LazyLock::new(Default::default);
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
            .insert(id, epub);
        Ok(id)
    })();
    deliver(&mut env, result)
}
fn with_book<T>(id: i64, f: impl FnOnce(&mut Epub) -> Result<T, String>) -> Result<T, String> {
    let mut books = BOOKS.lock().map_err(|_| "Reader lock unavailable")?;
    f(books.get_mut(&id).ok_or("Document is closed")?)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_outline(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
) -> jstring {
    let result = with_book(id, |e| {
        Ok(serde_json::json!({"chapters":e.chapters,"fields":e.fields}).to_string())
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
) -> jintArray {
    let result = (|| -> jni::errors::Result<_> {
        let len = env.get_array_length(&ends)? as usize;
        let mut ends_buf = vec![0; len];
        let mut bottom_buf = vec![0; len];
        env.get_int_array_region(&ends, 0, &mut ends_buf)?;
        env.get_int_array_region(&bottoms, 0, &mut bottom_buf)?;
        let mut starts = vec![0];
        let mut i = 0;
        while i < len {
            let origin = if i == 0 { 0 } else { bottom_buf[i - 1] };
            let rows = (i..len).map(|j| (j - i + 1, (bottom_buf[j] - origin) as f32));
            i += reader_core::fitted_end(rows, height.max(1) as f32);
            if i < len {
                starts.push(ends_buf[i - 1])
            }
        }
        let array = env.new_int_array(starts.len() as i32)?;
        env.set_int_array_region(&array, 0, &starts)?;
        Ok(array.into_raw())
    })()
    .map_err(|e| e.to_string());
    deliver(&mut env, result)
}

static COMICS: LazyLock<Mutex<HashMap<i64, (Comic, Option<OwnedFd>)>>> =
    LazyLock::new(Default::default);
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_openComic(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    zip: jni::sys::jboolean,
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
            (Comic::from_rar(&path)?, Some(owned))
        };
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        COMICS
            .lock()
            .map_err(|_| "Comic lock unavailable")?
            .insert(id, session);
        Ok(id)
    })();
    deliver(&mut env, result)
}
fn with_comic<T>(id: i64, f: impl FnOnce(&Comic) -> Result<T, String>) -> Result<T, String> {
    let comics = COMICS.lock().map_err(|_| "Comic lock unavailable")?;
    f(&comics.get(&id).ok_or("Comic is closed")?.0)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_comicInfo(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
) -> jstring {
    let result = with_comic(id, |c| {
        Ok(serde_json::json!({"count":c.count(),"fields":c.fields}).to_string())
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
        .and_then(|book| book.text(index as usize))
        .and_then(|s| {
            env.new_string(s)
                .map(|s| s.into_raw())
                .map_err(|e| e.to_string())
        });
    deliver(&mut env, result)
}
