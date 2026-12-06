use super::deliver;
use jni::{
    objects::{JClass, JString},
    sys::{jboolean, jint, jstring},
    JNIEnv,
};
use reader_core::editing::{self, Metadata};
use std::{fs::File, os::fd::BorrowedFd};

fn input(fd: jint) -> Result<File, String> {
    if fd < 0 {
        return Err("Invalid document descriptor".into());
    }
    // Java holds its ParcelFileDescriptor open during the native call.
    unsafe { BorrowedFd::borrow_raw(fd) }
        .try_clone_to_owned()
        .map(File::from)
        .map_err(|e| e.to_string())
}
fn fields(env: &mut JNIEnv, json: JString) -> Result<Metadata, String> {
    let json: String = env.get_string(&json).map_err(|e| e.to_string())?.into();
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_editableFields(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    pdf: jboolean,
) -> jstring {
    let result = (|| {
        let file = input(fd)?;
        let (values, isbn_locked) = if pdf != 0 {
            (reader_pdf::editing::read_pdf(file)?, false)
        } else {
            editing::epub_fields(file)?
        };
        let json = serde_json::json!({"metadata":values,"isbn_locked":isbn_locked}).to_string();
        env.new_string(json)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_metadataFilename(
    mut env: JNIEnv,
    _: JClass,
    pdf: jboolean,
    old: JString,
    new: JString,
    order: jint,
    include_isbn: jboolean,
) -> jstring {
    let result = (|| {
        let old = fields(&mut env, old)?;
        let new = fields(&mut env, new)?;
        let checked = new.checked(&old, pdf != 0)?;
        let order = match order {
            0 => editing::FilenameOrder::TitleAuthor,
            1 => editing::FilenameOrder::AuthorTitle,
            2 => editing::FilenameOrder::Title,
            3 => editing::FilenameOrder::FamilyNameTitle,
            _ => return Err("Unknown filename format.".into()),
        };
        let Ok(name) = editing::filename_with_isbn(
            &checked.values,
            if pdf != 0 { "pdf" } else { "epub" },
            order,
            include_isbn != 0,
        ) else {
            // The metadata is valid. The system picker can still name an edited copy.
            return Ok(std::ptr::null_mut());
        };
        env.new_string(name)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_metadataChanges(
    mut env: JNIEnv,
    _: JClass,
    pdf: jboolean,
    old: JString,
    new: JString,
) -> jstring {
    let result = (|| {
        let old = fields(&mut env, old)?;
        let changes = fields(&mut env, new)?.changes(&old, pdf != 0)?;
        let json = serde_json::to_string(&changes).map_err(|e| e.to_string())?;
        env.new_string(json)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_saveEditedBook(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    pdf: jboolean,
    old: JString,
    new: JString,
    output: JString,
) {
    let result = (|| {
        let old = fields(&mut env, old)?;
        let new = fields(&mut env, new)?;
        let target: String = env.get_string(&output).map_err(|e| e.to_string())?.into();
        let file = input(fd)?;
        let out = File::create(&target).map_err(|e| e.to_string())?;
        if pdf != 0 {
            reader_pdf::editing::write_pdf(file, out, &old, &new)
        } else {
            editing::write_epub(file, out, &old, &new)
        }?;
        let verified = File::open(target).map_err(|e| e.to_string())?;
        let saved = if pdf != 0 {
            reader_pdf::editing::read_pdf(verified)?
        } else {
            editing::read_epub(verified)?
        };
        saved.verify(&new.checked(&old, pdf != 0)?)
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_annotatedCopy(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    library: JString,
    notes: JString,
    output: JString,
) {
    let result = (|| {
        let library: String = env.get_string(&library).map_err(|e| e.to_string())?.into();
        let data: String = env.get_string(&notes).map_err(|e| e.to_string())?.into();
        let output: String = env.get_string(&output).map_err(|e| e.to_string())?.into();
        let notes: Vec<reader_pdf::annotations::Annotation> =
            serde_json::from_str(&data).map_err(|e| e.to_string())?;
        let mut out = File::options()
            .write(true)
            .truncate(true)
            .open(output)
            .map_err(|e| e.to_string())?;
        reader_pdf::annotations::write(input(fd)?, std::path::Path::new(&library), &notes, &mut out)
    })();
    deliver(&mut env, result)
}
