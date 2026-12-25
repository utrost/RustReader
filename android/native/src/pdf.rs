use super::*;

#[derive(Clone)]
pub(super) struct PdfBook {
    pub(super) ocr: reader_core::ocr::Pages,
    pub(super) doc: std::sync::Arc<reader_pdf::Document>,
    pub(super) cache: Option<reader_core::search_cache::SearchCache>,
}
pub(super) static PDFS: LazyLock<Mutex<HashMap<i64, PdfBook>>> = LazyLock::new(Default::default);

impl PdfBook {
    pub(super) fn searchable(
        &self,
        index: usize,
        cache: bool,
    ) -> Result<std::sync::Arc<str>, String> {
        let extract = || self.doc.search_text(index);
        let text = match self.cache.as_ref().filter(|_| cache) {
            Some(c) => c.text(index, extract),
            None => extract(),
        }?;
        Ok(self.ocr.text(index, text))
    }
}

pub(super) fn pdf(id: i64) -> Result<std::sync::Arc<reader_pdf::Document>, String> {
    Ok(pdf_book(id)?.doc)
}

pub(super) fn pdf_book(id: i64) -> Result<PdfBook, String> {
    PDFS.lock()
        .map_err(|_| "PDF lock unavailable")?
        .get(&id)
        .cloned()
        .ok_or_else(|| "PDF closed".into())
}

pub(super) fn pdf_citation(
    doc: &reader_pdf::Document,
    page: usize,
    last: usize,
    filename: &str,
) -> Result<String, String> {
    let label = doc.page_info(page).map(|p| p.label).unwrap_or_default();
    let last_label = if page != last {
        doc.page_info(last)?.label
    } else {
        String::new()
    };
    let location = reader_core::citation::pdf_span(
        page,
        &label,
        (page != last).then_some((last, last_label.as_str())),
        doc.contents(),
    );
    let book = reader_core::citation::bibliography(doc.details(), filename, true);
    Ok(format!("{book} · {location}"))
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_ocrSource(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
) -> jint {
    match pdf_book(id) {
        Ok(book) => book
            .ocr
            .get(index as usize)
            .and_then(|p| p.use_for_embedded)
            .map_or(-1, jint::from),
        Err(e) => {
            let _ = env.throw_new("java/io/IOException", e);
            -1
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_setOcrSource(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    recognized: jboolean,
) {
    let result = pdf_book(id).and_then(|b| b.ocr.set_source(index as usize, recognized != 0));
    deliver(&mut env, result);
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_needsOcr(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    language: jni::objects::JString,
    include_embedded: jni::sys::jboolean,
) -> jboolean {
    let result = (|| {
        let lang: String = env.get_string(&language).map_err(|e| e.to_string())?.into();
        let book = pdf_book(id)?;
        let page = index as usize;
        Ok(book.ocr.needs_recognition(
            page,
            !book.doc.search_text(page)?.trim().is_empty(),
            &lang,
            include_embedded != 0,
        ) as jboolean)
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_storeOcr(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    layout: jni::objects::JString,
    language: jni::objects::JString,
    include_embedded: jni::sys::jboolean,
) -> jstring {
    let result = (|| {
        let book = pdf_book(id)?;
        let html: String = env.get_string(&layout).map_err(|e| e.to_string())?.into();
        let lang: String = env.get_string(&language).map_err(|e| e.to_string())?.into();
        let mut page = reader_core::ocr::Page::from_hocr(&html, &lang)?;
        let text = env
            .new_string(&page.text)
            .map_err(|e| e.to_string())?
            .into_raw();
        if index < 0 || index as usize >= book.doc.count {
            return Err("Invalid physical page".into());
        }
        let n = index as usize;
        page.use_for_embedded = (!book.doc.search_text(n)?.trim().is_empty()).then(|| {
            include_embedded != 0
                || book
                    .ocr
                    .get(n)
                    .is_some_and(|p| p.use_for_embedded == Some(true))
        });
        book.ocr.put(n, page);
        Ok(text)
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_openPdf(
    mut env: JNIEnv,
    _: JClass,
    fd: jint,
    library: jni::objects::JString,
    identity: jni::objects::JString,
    root: jni::objects::JString,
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
        let file = std::fs::File::from(owned);
        let cache = search_cache(&mut env, &file, identity, root)?;
        let document = reader_pdf::Document::from_file(file, std::path::Path::new(&library))?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        PDFS.lock().map_err(|_| "PDF lock unavailable")?.insert(
            id,
            PdfBook {
                ocr: reader_core::ocr::Pages::new(cache.as_ref()),
                doc: std::sync::Arc::new(document),
                cache,
            },
        );
        Ok(id)
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfSource(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    page: jint,
    end: jint,
    filename: jni::objects::JString,
) -> jstring {
    let result = (|| {
        let filename: String = env.get_string(&filename).map_err(|e| e.to_string())?.into();
        let doc = pdf(id)?;
        let page = usize::try_from(page).map_err(|e| e.to_string())?;
        let last = usize::try_from(end).map_err(|e| e.to_string())?;
        env.new_string(pdf_citation(&doc, page, last, &filename)?)
            .map(|s| s.into_raw())
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, result)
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
    let result = pdf_book(id)
        .and_then(|book| book.searchable(index as usize, false))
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
    start: jint,
    end: jint,
) -> jni::sys::jfloatArray {
    let result = (|| {
        let book = pdf_book(id)?;
        let page = index as usize;
        let bounds = if let Some(ocr) = book.doc.active_ocr(page, &book.ocr)? {
            let byte = |units: jint| -> Option<usize> {
                let mut n = 0;
                for (i, c) in ocr.text.char_indices() {
                    if n == units {
                        return Some(i);
                    }
                    n += c.len_utf16() as i32;
                }
                (n == units).then_some(ocr.text.len())
            };
            ocr.bounds(
                byte(start).ok_or("Invalid UTF-16 start")?
                    ..byte(end).ok_or("Invalid UTF-16 end")?,
            )
        } else {
            book.doc
                .text_range_bounds(page, start as usize..end as usize)?
        };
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

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfPageInfo(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
) -> jstring {
    let result = pdf(id)
        .and_then(|b| b.page_info(index as usize))
        .and_then(|info| {
            env.new_string(serde_json::json!([info.label, info.links]).to_string())
                .map(|s| s.into_raw())
                .map_err(|e| e.to_string())
        });
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfLink(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    x: f32,
    y: f32,
) -> jstring {
    let result = pdf(id)
        .and_then(|b| b.link_at(index as usize, [x, y]))
        .and_then(|dest| {
            env.new_string(serde_json::json!(dest.map(|d| (d.page, d.point))).to_string())
                .map(|s| s.into_raw())
                .map_err(|e| e.to_string())
        });
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfPageNumber(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    query: jni::objects::JString,
) -> jint {
    let result = env
        .get_string(&query)
        .map(|s| String::from(s))
        .map_err(|e| e.to_string())
        .and_then(|s| pdf(id)?.resolve_page(&s))
        .map(|n| n as jint);
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfSelect(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
    x: f32,
    y: f32,
    last: jint,
    end_x: f32,
    end_y: f32,
) -> jstring {
    let result = pdf_book(id)
        .and_then(|book| {
            book.doc.select_spread(
                (index as usize, [x, y]),
                (last as usize, [end_x, end_y]),
                &book.ocr,
            )
        })
        .and_then(|selection| {
            let value = selection
                .map(|s| {
                    let mut quote = s.first.text;
                    let next = s.second.map(|part| {
                        quote.push('\n');
                        quote.push_str(&part.text);
                        part.boxes
                    });
                    serde_json::json!([s.first_page, quote, s.first.boxes, next])
                })
                .unwrap_or(serde_json::Value::Null);
            env.new_string(value.to_string())
                .map(|v| v.into_raw())
                .map_err(|e| e.to_string())
        });
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfPageSize(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    index: jint,
) -> jni::sys::jfloatArray {
    let result = (|| {
        let size = pdf(id)?.page_size(index as usize)?;
        let array = env.new_float_array(2).map_err(|e| e.to_string())?;
        env.set_float_array_region(&array, 0, &size)
            .map_err(|e| e.to_string())?;
        Ok(array.into_raw())
    })();
    deliver(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_adjustCrop(
    mut env: JNIEnv,
    _: JClass,
    original: jni::objects::JFloatArray,
    from_x: f32,
    from_y: f32,
    to_x: f32,
    to_y: f32,
    radius_x: f32,
    radius_y: f32,
    result: jni::objects::JFloatArray,
) {
    use reader_core::extraction::crop;
    let update = (|| {
        let mut b = [0.; 4];
        env.get_float_array_region(&original, 0, &mut b)
            .map_err(|e| e.to_string())?;
        let from = [from_x, from_y];
        let grip = crop::hit(b, from, [radius_x, radius_y]);
        let bounds = crop::adjust(b, from, [to_x, to_y], grip);
        env.set_float_array_region(&result, 0, &bounds)
            .map_err(|e| e.to_string())
    })();
    deliver(&mut env, update);
}

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_pdfRegion(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    page: jint,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    edge: jint,
    output: jni::objects::JString,
) -> jstring {
    let result = (|| {
        let doc = pdf(id)?;
        let bounds = [left, top, right, bottom];
        let path: String = env.get_string(&output).map_err(|e| e.to_string())?.into();
        let reply = if path.is_empty() {
            let text = doc.region_passage(page as usize, bounds, &pdf_book(id)?.ocr)?;
            if text.trim().is_empty() {
                return Err("The selected region contains no selectable text.".into());
            }
            text
        } else {
            std::fs::write(
                path,
                doc.region(
                    page as usize,
                    bounds,
                    u16::try_from(edge).map_err(|_| "Invalid crop resolution")?,
                )?
                .png()?,
            )
            .map_err(|e| e.to_string())?;
            "png".into()
        };
        env.new_string(reply)
            .map(|s| s.into_raw())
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

#[no_mangle]
pub extern "system" fn Java_org_rustreader_app_Native_imageSizes(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    page: jint,
) -> jintArray {
    let result = pdf(id)
        .and_then(|b| b.image_sizes(page as usize))
        .and_then(|sizes| {
            let values = sizes.as_flattened();
            let arr = env
                .new_int_array(values.len() as i32)
                .map_err(|e| e.to_string())?;
            env.set_int_array_region(&arr, 0, values)
                .map_err(|e| e.to_string())?;
            Ok(arr.into_raw())
        });
    deliver(&mut env, result)
}
