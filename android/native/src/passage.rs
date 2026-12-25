use super::deliver;
use jni::{
    objects::{JClass, JString},
    sys::{jboolean, jint, jstring},
    JNIEnv,
};
use reader_core::passage::{self, Edition, Point};

fn text(env: &mut JNIEnv, input: JString) -> Result<String, String> {
    env.get_string(&input)
        .map(Into::into)
        .map_err(|e| e.to_string())
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_passageQuote(
    mut env: JNIEnv,
    _: JClass,
    chapter: JString,
    offset: jint,
) -> jstring {
    let result = (|| {
        let chapter = text(&mut env, chapter)?;
        let mut units = 0;
        let byte = chapter
            .char_indices()
            .find_map(|(i, c)| {
                let here = units;
                units += c.len_utf16();
                (here == offset as usize).then_some(i)
            })
            .ok_or("Invalid text offset.")?;
        let quote = passage::excerpt_at(&chapter, byte)?;
        env.new_string(quote)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_passageOffset(
    mut env: JNIEnv,
    _: JClass,
    chapter: JString,
    quote: JString,
) -> jint {
    let result = (|| {
        let chapter = text(&mut env, chapter)?;
        let offset = passage::offset_of(&chapter, &text(&mut env, quote)?)?;
        Ok(chapter[..offset].encode_utf16().count() as jint)
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_passageConflict(
    mut env: JNIEnv,
    _: JClass,
    local: JString,
    baseline: JString,
    incoming: JString,
) -> jboolean {
    let result = (|| {
        let point = |s: &str| serde_json::from_str::<Point>(s).map_err(|e| e.to_string());
        let local = point(&text(&mut env, local)?)?;
        let baseline = text(&mut env, baseline)?;
        let incoming = point(&text(&mut env, incoming)?)?;
        Ok(passage::conflict(
            &local,
            serde_json::from_str(&baseline).ok().as_ref(),
            &incoming,
        ) as jboolean)
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_checkedEdition(
    mut env: JNIEnv,
    _: JClass,
    json: JString,
) -> jstring {
    let result = (|| {
        let edition: Edition =
            serde_json::from_str(&text(&mut env, json)?).map_err(|e| e.to_string())?;
        edition.validate()?;
        let canonical = serde_json::to_string(&edition).map_err(|e| e.to_string())?;
        env.new_string(canonical)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
