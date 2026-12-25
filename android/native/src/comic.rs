use super::*;

type ComicSession = std::sync::Arc<Comic>;
pub(super) static COMICS: LazyLock<Mutex<HashMap<i64, ComicSession>>> =
    LazyLock::new(Default::default);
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
        let cache: String = env.get_string(&cache).map_err(|e| e.to_string())?.into();
        let session = Comic::from_file(owned.into(), zip != 0, Some(std::path::Path::new(&cache)))?;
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
