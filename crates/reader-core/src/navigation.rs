use crate::{content, entry, relative};
use percent_encoding::percent_decode_str;
use std::{collections::HashMap, fs::File};
use zip::ZipArchive;

#[derive(Clone, Debug)]
pub struct TocEntry {
    pub chapter: usize,
    pub fragment: String,
    pub label: String,
    pub depth: usize,
}

#[derive(Clone, Debug)]
pub struct Link {
    pub chapter: usize,
    pub fragment: String,
}

pub(super) fn destination(base: &str, href: &str, spine: &HashMap<String, usize>) -> Option<Link> {
    let href = href.trim();
    if href.is_empty()
        || href.starts_with('/')
        || href.split('/').next()?.split('#').next()?.contains(':')
    {
        return None;
    }
    let (file, fragment) = href.split_once('#').unwrap_or((href, ""));
    let target = if file.is_empty() {
        base.to_owned()
    } else {
        relative(base, file).ok()?
    };
    Some(Link {
        chapter: *spine.get(&target)?,
        fragment: percent_decode_str(fragment)
            .decode_utf8_lossy()
            .into_owned(),
    })
}

pub(super) fn read(
    archive: &mut ZipArchive<File>,
    path: &str,
    indices: &HashMap<String, usize>,
) -> Vec<TocEntry> {
    let Ok(source) = entry(archive, path) else {
        return Vec::new();
    };
    let Ok(xml) = source.parse() else {
        return Vec::new();
    };
    let navs: Vec<_> = xml
        .descendants()
        .filter(|n| n.has_tag_name("nav"))
        .collect();
    let nav = navs
        .iter()
        .copied()
        .find(|n| {
            n.attributes()
                .any(|a| a.name() == "type" && a.value().split_whitespace().any(|v| v == "toc"))
        })
        .or_else(|| navs.first().copied());
    let root = nav.or_else(|| xml.descendants().find(|n| n.has_tag_name("navMap")));
    let Some(root) = root else { return Vec::new() };
    root.descendants()
        .filter_map(|n| {
            let (href, label, depth) = if n.has_tag_name("a") {
                (
                    n.attribute("href")?,
                    content(n),
                    n.ancestors()
                        .filter(|a| a.has_tag_name("li"))
                        .count()
                        .saturating_sub(1),
                )
            } else if n.has_tag_name("navPoint") {
                (
                    n.children()
                        .find(|c| c.has_tag_name("content"))?
                        .attribute("src")?,
                    content(n.children().find(|c| c.has_tag_name("navLabel"))?),
                    n.ancestors()
                        .filter(|a| a.has_tag_name("navPoint"))
                        .count()
                        .saturating_sub(1),
                )
            } else {
                return None;
            };
            if label.is_empty() {
                return None;
            }
            let link = destination(path, href, indices)?;
            Some(TocEntry {
                chapter: link.chapter,
                fragment: link.fragment,
                label,
                depth,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn nested_ncx_preserves_order_and_same_file_fragments() {
        let file = tempfile::tempfile().unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("OPS/toc.ncx", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"<ncx><navMap>
          <navPoint><navLabel><text>Garden</text></navLabel><content src="ch.xhtml"/>
            <navPoint><navLabel><text>Leaf</text></navLabel><content src="ch.xhtml#gr%C3%BCn"/></navPoint>
          </navPoint>
          <navPoint><navLabel><text>Outside book</text></navLabel><content src="other.xhtml"/></navPoint>
        </navMap></ncx>"#).unwrap();
        let mut archive = ZipArchive::new(zip.finish().unwrap()).unwrap();
        let chapters = HashMap::from([("OPS/ch.xhtml".into(), 0)]);
        let entries = read(&mut archive, "OPS/toc.ncx", &chapters);
        assert_eq!(entries.len(), 2);
        assert_eq!((entries[0].label.as_str(), entries[0].depth), ("Garden", 0));
        assert_eq!(
            (
                entries[1].fragment.as_str(),
                entries[1].depth,
                entries[1].chapter
            ),
            ("grün", 1, 0)
        );
    }
}
