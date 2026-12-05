use super::{deliver, pdf_book, BOOKS};
use jni::{
    objects::{JClass, JString},
    sys::{jboolean, jint, jlong, jstring},
    JNIEnv,
};
use reader_core::search::{excerpt, SearchQuery};
use std::sync::Mutex;

struct Compiled {
    input: String,
    advanced: bool,
    query: SearchQuery,
}
// Each scan takes its own cheap regex clone. Concurrent books can use different expressions.
static LAST: Mutex<Option<Compiled>> = Mutex::new(None);
fn compiled(input: String, advanced: bool) -> Result<SearchQuery, String> {
    let mut last = LAST.lock().map_err(|e| e.to_string())?;
    if let Some(hit) = last
        .as_ref()
        .filter(|c| c.input == input && c.advanced == advanced)
    {
        return Ok(hit.query.clone());
    }
    let query = SearchQuery::new(&input, advanced)?;
    *last = Some(Compiled {
        input,
        advanced,
        query: query.clone(),
    });
    Ok(query)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_checkSearch(
    mut env: JNIEnv,
    _: JClass,
    input: JString,
    advanced: jboolean,
) {
    let result = env
        .get_string(&input)
        .map_err(|e| e.to_string())
        .and_then(|s| compiled(s.into(), advanced != 0))
        .map(|_| ());
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_searchBatch(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    is_pdf: jboolean,
    section: jint,
    input: JString,
    advanced: jboolean,
    from: jint,
    units: jint,
    limit: jint,
) -> jstring {
    let result = (|| {
        let term = env.get_string(&input).map_err(|e| e.to_string())?.into();
        let query = compiled(term, advanced != 0)?;
        let text = if is_pdf != 0 {
            pdf_book(id)?.searchable(section as usize, true)?
        } else {
            let books = BOOKS.lock().map_err(|_| "Reader lock unavailable")?;
            let book = books.get(&id).ok_or("Document closed")?;
            let extract = || book.epub.search_text(section as usize);
            match &book.cache {
                Some(c) => c.text(section as usize, extract),
                None => extract(),
            }?
        };
        let (mut byte, mut utf16) = (from as usize, units as usize);
        if !text.is_char_boundary(byte) || units < 0 || !(1..=200).contains(&limit) {
            return Err("Invalid search cursor".into());
        }
        let mut rows = Vec::new();
        let mut hits = query.ranges(&text, byte);
        for r in hits.by_ref().take(limit as usize) {
            utf16 += text[byte..r.start].encode_utf16().count();
            let start = utf16;
            utf16 += text[r.clone()].encode_utf16().count();
            byte = r.end;
            rows.push((start, utf16, excerpt(&text, r).0));
        }
        let resume = if rows.len() == limit as usize && byte < text.len() {
            byte as i64
        } else {
            -1
        };
        let json = serde_json::json!([resume, utf16, rows]).to_string();
        env.new_string(json)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
