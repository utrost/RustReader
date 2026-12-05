use super::{deliver, pdf_book, BOOKS};
use jni::{
    objects::{JClass, JString},
    sys::{jboolean, jint, jlong, jstring},
    JNIEnv,
};
use reader_core::search::{excerpt, Options, SearchQuery};
use std::sync::Mutex;

struct Compiled {
    input: String,
    flags: jint,
    query: SearchQuery,
}
// Each scan takes its own cheap regex clone. Concurrent books can use different expressions.
static LAST: Mutex<Option<Compiled>> = Mutex::new(None);
fn compiled(input: String, flags: jint) -> Result<SearchQuery, String> {
    if let Some(hit) = LAST
        .lock()
        .map_err(|e| e.to_string())?
        .as_ref()
        .filter(|c| c.input == input && c.flags == flags)
    {
        return Ok(hit.query.clone());
    }
    if !(0..=7).contains(&flags) {
        return Err("Unknown search options".into());
    }
    let options = Options {
        regex: flags & 1 != 0,
        match_case: flags & 2 != 0,
        whole_words: flags & 4 != 0,
    };
    let query = SearchQuery::with_options(&input, options)?;
    *LAST.lock().map_err(|e| e.to_string())? = Some(Compiled {
        input,
        flags,
        query: query.clone(),
    });
    Ok(query)
}
fn section_text(id: jlong, pdf: bool, section: usize) -> Result<std::sync::Arc<str>, String> {
    if pdf {
        pdf_book(id)?.searchable(section, true)
    } else {
        let (epub, cache) = {
            let books = BOOKS.lock().map_err(|_| "Reader lock unavailable")?;
            let book = books.get(&id).ok_or("Document closed")?;
            (book.epub.clone(), book.cache.clone())
        };
        let extract = || epub.search_text(section);
        match cache {
            Some(c) => c.text(section, extract),
            None => extract(),
        }
    }
}

fn snippet_row(
    text: &str,
    range: std::ops::Range<usize>,
    start: usize,
    end: usize,
) -> (usize, usize, String, usize, usize) {
    let (snippet, mark) = excerpt(text, range);
    let left = snippet[..mark.start].encode_utf16().count();
    let right = left + snippet[mark].encode_utf16().count();
    (start, end, snippet, left, right)
}

fn boundary_row(
    id: jlong,
    pdf: bool,
    section: usize,
    text: &str,
    query: &SearchQuery,
    following: bool,
) -> Option<(usize, serde_json::Value)> {
    if !following || !query.may_cross(text) {
        return None;
    }
    let next = section_text(id, pdf, section + 1).ok()?;
    let (a, b) = query.across(text, &next)?;
    let start = text[..a.start].encode_utf16().count();
    let end = text.encode_utf16().count();
    let next_end = next[b.clone()].encode_utf16().count();
    let quote = format!("{} {}", text[a.clone()].trim_end(), next[b].trim_start());
    let row = snippet_row(&quote, 0..quote.len(), start, end);
    Some((
        a.start,
        serde_json::json!([row.0, row.1, row.2, row.3, row.4, next_end]),
    ))
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_selectedPhrase(
    mut env: JNIEnv,
    _: JClass,
    input: JString,
) -> jstring {
    let result = (|| {
        let quote: String = env.get_string(&input).map_err(|e| e.to_string())?.into();
        let phrase = reader_core::search::selected_phrase(&quote)?;
        env.new_string(phrase)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_checkSearch(
    mut env: JNIEnv,
    _: JClass,
    input: JString,
    flags: jint,
) {
    let result = env
        .get_string(&input)
        .map_err(|e| e.to_string())
        .and_then(|s| compiled(s.into(), flags))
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
    flags: jint,
    from: jint,
    units: jint,
    limit: jint,
    following: jboolean,
) -> jstring {
    let result = (|| {
        let term = env.get_string(&input).map_err(|e| e.to_string())?.into();
        let query = compiled(term, flags)?;
        let text = section_text(id, is_pdf != 0, section as usize)?;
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
            rows.push(serde_json::json!(snippet_row(&text, r, start, utf16)));
        }
        let resume = if rows.len() == limit as usize && byte < text.len() {
            byte as i64
        } else {
            -1
        };
        if resume < 0 {
            if let Some((_, row)) = boundary_row(
                id,
                is_pdf != 0,
                section as usize,
                &text,
                &query,
                following != 0,
            ) {
                rows.push(row);
            }
        }
        let lacks_text = is_pdf != 0 && from == 0 && text.trim().is_empty();
        let json = serde_json::json!([resume, utf16, rows, lacks_text]).to_string();
        env.new_string(json)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_neighborMatch(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    is_pdf: jboolean,
    section: jint,
    input: JString,
    flags: jint,
    cursor: jint,
    forward: jboolean,
    following: jboolean,
) -> jstring {
    let result = (|| {
        let term = env.get_string(&input).map_err(|e| e.to_string())?.into();
        let query = compiled(term, flags)?;
        let text = section_text(id, is_pdf != 0, section as usize)?;
        // -1 searches the entire section. Other positions are native Android UTF-16 offsets.
        let byte = if cursor < 0 {
            if forward != 0 {
                0
            } else {
                text.len()
            }
        } else {
            let mut used = 0;
            text.char_indices()
                .find_map(|(i, c)| {
                    let found = used >= cursor as usize;
                    used += c.len_utf16();
                    found.then_some(i)
                })
                .unwrap_or(text.len())
        };
        let found = if forward != 0 {
            query.ranges(&text, byte).next()
        } else {
            query.ranges(&text, 0).take_while(|r| r.end <= byte).last()
        };
        let mut row = found.map(|r| {
            let start = text[..r.start].encode_utf16().count();
            let end = start + text[r.clone()].encode_utf16().count();
            serde_json::json!(snippet_row(&text, r, start, end))
        });
        if let Some((start, boundary)) = boundary_row(
            id,
            is_pdf != 0,
            section as usize,
            &text,
            &query,
            following != 0,
        ) {
            if (forward != 0 && row.is_none() && start >= byte) || (forward == 0 && cursor < 0) {
                row = Some(boundary);
            }
        }
        let json = serde_json::to_string(&row).map_err(|e| e.to_string())?;
        env.new_string(json)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_savedSearches(
    mut env: JNIEnv,
    _: JClass,
    path: JString,
    action: jint,
    entry: JString,
    pdf: jboolean,
) -> jstring {
    use reader_core::saved_searches;
    let result = (|| {
        let path: String = env.get_string(&path).map_err(|e| e.to_string())?.into();
        let path = std::path::Path::new(&path);
        let entries = if action == 0 {
            saved_searches::list(path)?
        } else {
            let entry: String = env.get_string(&entry).map_err(|e| e.to_string())?.into();
            let query = serde_json::from_str(&entry).map_err(|e| e.to_string())?;
            match action {
                1 | -1 => saved_searches::update(path, query, action == 1)?,
                _ => return Err("Unknown saved search action".into()),
            }
        };
        let rows: Vec<_> = entries
            .iter()
            .map(|s| serde_json::json!({"entry":s,"description":s.description(pdf!=0)}))
            .collect();
        env.new_string(serde_json::to_string(&rows).map_err(|e| e.to_string())?)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    super::deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_copySearchResult(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    pdf: jboolean,
    section: jint,
    start: jint,
    end: jint,
    next_end: jint,
    input: JString,
    flags: jint,
    surrounding: jboolean,
    filename: JString,
    cite: jboolean,
) -> jstring {
    use reader_core::extraction::{quote::Offsets, search_result};
    let result = (|| {
        let term = env.get_string(&input).map_err(|e| e.to_string())?.into();
        let query = compiled(term, flags)?;
        let name: String = env.get_string(&filename).map_err(|e| e.to_string())?.into();
        let section = usize::try_from(section).map_err(|e| e.to_string())?;
        let text = section_text(id, pdf != 0, section)?;
        if next_end > 0 {
            let next = section_text(id, pdf != 0, section + 1)?;
            let units = Offsets::Utf16;
            let first = units.byte(&text, start as usize)?..units.byte(&text, end as usize)?;
            let last = units.byte(&next, next_end as usize)?;
            let mut quote = search_result::across(
                &text,
                &next,
                first,
                last,
                &query,
                surrounding != 0,
                pdf != 0,
            )?;
            if cite != 0 {
                if pdf != 0 {
                    let doc = super::pdf(id)?;
                    quote = format!(
                        "{quote}\n\n— {}",
                        super::pdf_citation(&doc, section, section + 1, &name)?
                    );
                } else {
                    quote = super::with_book(id, |book| {
                        Ok(search_result::cite_chapters(book, section, &name, &quote))
                    })?;
                }
            }
            return env
                .new_string(quote)
                .map(|s| s.into_raw())
                .map_err(|e| e.to_string());
        }
        let bytes = search_result::range(
            &text,
            start as usize..end as usize,
            Offsets::Utf16,
            0,
            &query,
            surrounding != 0,
            pdf != 0,
        )?;
        let quote = if pdf != 0 {
            let quote = &text[bytes];
            if cite != 0 {
                let doc = super::pdf(id)?;
                format!(
                    "{quote}\n\n— {}",
                    super::pdf_citation(&doc, section, section, &name)?
                )
            } else {
                quote.to_owned()
            }
        } else {
            let book = BOOKS
                .lock()
                .map_err(|_| "Reader lock unavailable")?
                .get(&id)
                .ok_or("Document closed")?
                .epub
                .clone();
            search_result::epub(
                &book,
                section,
                &text,
                bytes,
                (cite != 0).then_some(name.as_str()),
            )?
        };
        env.new_string(quote)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
}
