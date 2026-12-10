use super::deliver;
use jni::{
    objects::{JClass, JObject, JString, JValue},
    sys::jstring,
    JNIEnv,
};
use reader_cloud::{Account, Entry};

fn string(env: &mut JNIEnv, input: JString) -> Result<String, String> {
    env.get_string(&input)
        .map(Into::into)
        .map_err(|e| e.to_string())
}
fn account(
    env: &mut JNIEnv,
    address: JString,
    user: JString,
    pass: JString,
) -> Result<Account, String> {
    Account::new(
        &string(env, address)?,
        &string(env, user)?,
        &string(env, pass)?,
    )
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudPassage(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
    user: JString,
    pass: JString,
    file: JString,
    revision: JString,
    body: JString,
) -> jstring {
    let result = (|| {
        let a = account(&mut env, address, user, pass)?;
        let file = string(&mut env, file)?;
        let revision = string(&mut env, revision)?;
        let body = string(&mut env, body)?;
        let result = a.library_passage(
            &file,
            &revision,
            (!body.is_empty()).then_some(body.as_str()),
        )?;
        env.new_string(result)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudNotes(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
    user: JString,
    pass: JString,
    file: JString,
    revision: JString,
    body: JString,
) -> jstring {
    let result = (|| {
        let a = account(&mut env, address, user, pass)?;
        let file = string(&mut env, file)?;
        let revision = string(&mut env, revision)?;
        let body = string(&mut env, body)?;
        let response = a.library_notes(
            &file,
            &revision,
            (!body.is_empty()).then_some(body.as_str()),
        )?;
        env.new_string(response)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudCatalogue(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
    user: JString,
    pass: JString,
    page: JString,
    query: JString,
) -> jstring {
    let result = (|| {
        let a = account(&mut env, address, user, pass)?;
        let page = string(&mut env, page)?;
        let q = string(&mut env, query)?;
        let listing = a.catalogue(&page, (!q.is_empty()).then_some(q.as_str()))?;
        env.new_string(serde_json::to_string(&listing).map_err(|e| e.to_string())?)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudCover(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
    user: JString,
    pass: JString,
    href: JString,
) -> jni::sys::jbyteArray {
    let result = (|| {
        let a = account(&mut env, address, user, pass)?;
        let bytes = a.catalogue_cover(&string(&mut env, href)?)?;
        env.byte_array_from_slice(&bytes)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudCheckAddress(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
) {
    let result =
        string(&mut env, address).and_then(|address| reader_cloud::check_address(&address));
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudFolder(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
    user: JString,
    pass: JString,
    folder: JString,
) -> jstring {
    let result = (|| {
        let a = account(&mut env, address, user, pass)?;
        let folder = string(&mut env, folder)?;
        let folder = if folder.is_empty() { a.root() } else { &folder };
        let listing = serde_json::json!({"folder":folder,"entries":a.list(folder)?});
        env.new_string(listing.to_string())
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudBook(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
    user: JString,
    pass: JString,
    selection: JString,
    is_link: jni::sys::jboolean,
) -> jstring {
    let result = (|| {
        let a = account(&mut env, address, user, pass)?;
        let selection = string(&mut env, selection)?;
        let entry = if is_link != 0 {
            a.resolve_link(&selection)?
        } else {
            serde_json::from_str(&selection).map_err(|e| e.to_string())?
        };
        let current = a.refresh(&entry)?;
        let mut result = serde_json::to_value(&current).map_err(|e| e.to_string())?;
        result["strongRevision"] = current.has_strong_revision().into();
        env.new_string(result.to_string())
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudDownload(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
    user: JString,
    pass: JString,
    item: JString,
    path: JString,
    catalogue: jni::sys::jboolean,
    callback: JObject,
) -> jstring {
    let result = (|| {
        let a = account(&mut env, address, user, pass)?;
        let entry: Entry =
            serde_json::from_str(&string(&mut env, item)?).map_err(|e| e.to_string())?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(string(&mut env, path)?)
            .map_err(|e| e.to_string())?;
        let progress = |n: u64| {
            env.call_method(&callback, "active", "(J)Z", &[JValue::Long(n as i64)])
                .and_then(|v| v.z())
                .unwrap_or(false)
        };
        let hash = if catalogue != 0 {
            a.catalogue_download(&entry.href, &mut file, progress)?
        } else {
            a.download(&entry, &mut file, progress)?
        };
        env.new_string(hash)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudUpload(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
    user: JString,
    pass: JString,
    href: JString,
    etag: JString,
    path: JString,
) -> jstring {
    let result = (|| {
        let a = account(&mut env, address, user, pass)?;
        let file = std::fs::File::open(string(&mut env, path)?).map_err(|e| e.to_string())?;
        let tag = a.upload(&string(&mut env, href)?, &string(&mut env, etag)?, &file)?;
        env.new_string(tag)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudRename(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
    user: JString,
    pass: JString,
    item: JString,
    name: JString,
) -> jstring {
    let result = (|| {
        let a = account(&mut env, address, user, pass)?;
        let entry: Entry =
            serde_json::from_str(&string(&mut env, item)?).map_err(|e| e.to_string())?;
        let arg = string(&mut env, name)?;
        let value = serde_json::to_string(&a.rename(&entry, &arg)?).map_err(|e| e.to_string())?;
        env.new_string(value)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_cloudRevision(
    mut env: JNIEnv,
    _: JClass,
    address: JString,
    user: JString,
    pass: JString,
    item: JString,
    digest: JString,
) -> jstring {
    let result = (|| {
        let a = account(&mut env, address, user, pass)?;
        let entry: Entry =
            serde_json::from_str(&string(&mut env, item)?).map_err(|e| e.to_string())?;
        let arg = string(&mut env, digest)?;
        let value = a.verified_revision(&entry, &arg)?;
        env.new_string(value)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
