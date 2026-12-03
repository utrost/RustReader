use otf_pdf_syntax::{Dict, File, ObjId, Object};
use std::collections::{HashMap, HashSet};

// Map page references once. Asking for a bookmark's page index separately
// can traverse a large PDF's page tree once per bookmark.
fn page_numbers(file: &File, catalog: &Dict) -> Option<HashMap<ObjId, usize>> {
    let root = catalog.get_ref(b"Pages")?;
    let mut pages = HashMap::new();
    let mut seen = HashSet::new();
    let mut nodes = vec![root];
    while let Some(id) = nodes.pop() {
        if !seen.insert(id) {
            return None;
        }
        let object = file.get(id).ok()?;
        let node = object.as_dict()?;
        if let Some(kids) = node.get(b"Kids") {
            let kids = file.resolve(kids);
            for kid in kids.as_array()?.iter().rev() {
                nodes.push(kid.as_ref()?);
            }
        } else {
            pages.insert(id, pages.len());
        }
    }
    Some(pages)
}

fn named_destinations(file: &File, catalog: &Dict) -> HashMap<Vec<u8>, Object> {
    let mut names = HashMap::new();
    if let Some(old) = catalog.get(b"Dests").and_then(|o| file.resolve_dict(o)) {
        for (name, value) in old.iter() {
            names.insert(name.as_bytes().into(), value.clone());
        }
    }
    let tree = catalog.get(b"Names").and_then(|o| file.resolve_dict(o));
    let mut stack: Vec<_> = tree
        .as_ref()
        .and_then(|d| d.get(b"Dests"))
        .cloned()
        .into_iter()
        .collect();
    let mut seen = HashSet::new();
    while let Some(object) = stack.pop() {
        if object.as_ref().is_some_and(|id| !seen.insert(id)) {
            continue;
        }
        let Some(node) = file.resolve_dict(&object) else {
            continue;
        };
        if let Some(kids) = node.get(b"Kids").map(|k| file.resolve(k)) {
            if let Some(items) = kids.as_array() {
                stack.extend_from_slice(items);
            }
        }
        if let Some(pairs) = node.get(b"Names").map(|p| file.resolve(p)) {
            if let Some(items) = pairs.as_array() {
                for pair in items.as_chunks::<2>().0 {
                    if let Some(name) = pair[0].as_string() {
                        names.insert(name.into(), pair[1].clone());
                    }
                }
            }
        }
    }
    names
}

fn target(
    file: &File,
    object: &Object,
    names: &HashMap<Vec<u8>, Object>,
    numbers: &HashMap<ObjId, usize>,
) -> Option<usize> {
    let mut value = file.resolve(object);
    for _ in 0..8 {
        if let Some(array) = value.as_array() {
            let page = array.first()?;
            return if let Some(id) = page.as_ref() {
                numbers.get(&id).copied()
            } else {
                usize::try_from(page.as_int()?)
                    .ok()
                    .filter(|n| *n < numbers.len())
            };
        }
        let next = if let Some(dict) = value.as_dict() {
            dict.get(b"D")?
        } else {
            names.get(value.as_string().or_else(|| value.as_name())?)?
        };
        value = file.resolve(next);
    }
    None
}

pub(crate) fn read(file: &File) -> Option<Vec<(usize, String)>> {
    let catalog = file.resolve_dict(file.trailer().get(b"Root")?)?;
    let Some(top) = catalog.get(b"Outlines") else {
        return Some(Vec::new());
    };
    let root = file.resolve_dict(top)?;
    let Some(first) = root.get_ref(b"First") else {
        return Some(Vec::new());
    };
    let numbers = page_numbers(file, &catalog)?;
    let names = named_destinations(file, &catalog);
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let mut nodes = vec![first];
    while let Some(id) = nodes.pop() {
        if !seen.insert(id) {
            continue;
        }
        let entry = file.get(id).ok()?;
        let node = entry.as_dict()?;
        if let Some(next) = node.get_ref(b"Next") {
            nodes.push(next);
        }
        if let Some(child) = node.get_ref(b"First") {
            nodes.push(child);
        }
        let Some(title) = node.get(b"Title").map(|o| file.resolve(o)) else {
            continue;
        };
        let Some(title) = title.as_string() else {
            continue;
        };
        let action = node.get(b"A").and_then(|o| file.resolve_dict(o));
        let dest = node.get(b"Dest").or_else(|| {
            action
                .as_ref()
                .filter(|a| a.get_name(b"S") == Some(b"GoTo"))
                .and_then(|a| a.get(b"D"))
        });
        if let Some(dest) = dest {
            // Keep PDFium's compatibility behavior on malformed destinations.
            let page = target(file, dest, &names, &numbers)?;
            result.push((page, crate::metadata::text(title)));
        }
    }
    Some(result)
}
