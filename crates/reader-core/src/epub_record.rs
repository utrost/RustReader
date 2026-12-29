use crate::{entry, record::*, relative, Result};
use roxmltree::{Node, NodeId};
use std::{collections::HashMap, fs::File, io::Read};
use zip::ZipArchive;
const CONTAINER: &str = "urn:oasis:names:tc:opendocument:xmlns:container";
const NCX: &str = "http://www.daisy.org/z3986/2005/ncx/";

// Some older books omit the namespace on the entire document. Scope that
// compatibility case to its root. Foreign namespaces never match these paths.
fn vocabulary<'a>(
    root: Node<'a, '_>,
    namespace: &str,
    local: &str,
    path: &str,
    r: &mut Record,
) -> Result<Option<&'a str>> {
    let actual = root.tag_name().namespace();
    if root.tag_name().name() != local || actual.is_some_and(|s| s != namespace) {
        return Err(format!("Invalid {local} root"));
    }
    if actual.is_none() {
        r.diagnostics
            .push(format!("{path}: missing {local} namespace"));
    }
    Ok(actual)
}
fn tag(n: Node, namespace: Option<&str>, local: &str) -> bool {
    n.is_element() && n.tag_name().namespace() == namespace && n.tag_name().name() == local
}

pub fn epub_record(file: File, front_matter: bool) -> Result<Record> {
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let container = entry(&mut zip, "META-INF/container.xml")?;
    let doc = container.parse()?;
    let root = doc.root_element();
    let mut record = Record::default();
    if let Ok(mut mime) = zip.by_name("mimetype") {
        let mut value = String::new();
        if mime.size() <= 256 && (&mut mime).take(257).read_to_string(&mut value).is_ok() {
            record.mimetype = Some(value)
        }
    }
    let container_ns = vocabulary(
        root,
        CONTAINER,
        "container",
        "META-INF/container.xml",
        &mut record,
    )?;
    for path in root
        .children()
        .filter(|n| tag(*n, container_ns, "rootfiles"))
        .flat_map(|n| n.children())
        .filter(|n| tag(*n, container_ns, "rootfile"))
        .filter_map(|n| n.attribute("full-path"))
    {
        if let Err(e) = package(&mut zip, path, front_matter, &mut record) {
            record.diagnostics.push(format!("{path}: {e}"))
        }
    }
    if record.packages.is_empty() {
        return Err(format!(
            "No readable OPF package. {}",
            record.diagnostics.join("; ")
        ));
    }
    let apple = "META-INF/com.apple.ibooks.display-options.xml";
    if let Ok(file) = zip.by_name(apple) {
        let mut bytes = Vec::new();
        if file.size() <= 1024 * 1024 {
            match file
                .take(1024 * 1024 + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())
                .and_then(|_| crate::xml_decode::decode(bytes))
            {
                Ok(xml) => record.apple_display_options = Some(xml),
                Err(message) => record.diagnostics.push(format!("{apple}: {message}")),
            }
        }
    }
    record.normalize();
    Ok(record)
}

fn package(zip: &mut ZipArchive<File>, path: &str, front: bool, r: &mut Record) -> Result<()> {
    let xml = entry(zip, path)?;
    let doc = xml.parse()?;
    let root = doc.root_element();
    let opf = vocabulary(root, OPF, "package", path, r)?;
    let metadata = root
        .children()
        .find(|n| tag(*n, opf, "metadata"))
        .ok_or("Missing OPF metadata")?;
    let mut duplicates = std::collections::HashSet::new();
    let start = r.occurrences.len();
    let primary = collect_metadata(root, metadata, path, r, &mut duplicates);
    let manifest = root.children().find(|n| tag(*n, opf, "manifest"));
    let items: HashMap<_, _> = manifest
        .into_iter()
        .flat_map(|m| m.children())
        .filter(|n| tag(*n, opf, "item"))
        .filter_map(|n| Some((n.attribute("id")?, n)))
        .collect();
    let resource = |id: &str, via: &str| {
        let item = items.get(id).filter(|_| !duplicates.contains(id));
        let href = item.and_then(|n| n.attribute("href"));
        Resource {
            attributes: item.map(|n| attributes(*n)).unwrap_or_default(),
            via: via.into(),
            id: id.into(),
            href: href.map(str::to_owned),
            member: href.and_then(|h| relative(path, h).ok()),
        }
    };
    let mut covers: Vec<_> = r.occurrences[start..]
        .iter()
        .filter(|o| {
            o.key.as_deref() == Some("cover")
                && o.attributes
                    .iter()
                    .any(|a| a.field.local == "name" && a.field.namespace.is_none())
        })
        .filter_map(|o| {
            if let Shape::Text(s) = &o.value {
                Some(resource(s, "meta name=cover"))
            } else {
                None
            }
        })
        .collect();
    for n in manifest
        .into_iter()
        .flat_map(|m| m.children())
        .filter(|n| tag(*n, opf, "item"))
    {
        if n.attribute("properties")
            .unwrap_or("")
            .split_whitespace()
            .any(|p| p == "cover-image")
        {
            if let Some(id) = n.attribute("id") {
                covers.push(resource(id, "cover-image"))
            }
        }
    }
    for cover in &covers {
        if cover.member.is_none() {
            r.diagnostics
                .push(format!("{path}: unresolved cover {}", cover.id))
        }
    }
    let spine = root.children().find(|n| tag(*n, opf, "spine"));
    let ncx = spine
        .and_then(|n| n.attribute("toc"))
        .map(|id| resource(id, "spine toc"));
    if let Some(toc) = &ncx {
        if let Some(member) = &toc.member {
            if let Err(e) = read_ncx(zip, path, member, r) {
                r.diagnostics.push(format!("{member}: {e}"))
            }
        } else {
            r.diagnostics
                .push(format!("{path}: unresolved NCX {}", toc.id))
        }
    }
    if front {
        for (index, n) in spine
            .into_iter()
            .flat_map(|s| s.children())
            .filter(|n| tag(*n, opf, "itemref"))
            .enumerate()
        {
            let Some(member) = n
                .attribute("idref")
                .and_then(|id| resource(id, "spine").member)
            else {
                continue;
            };
            if let Err(e) = read_front(zip, path, &member, index, r) {
                r.diagnostics.push(format!("{member}: {e}"))
            }
        }
    }
    r.packages.push(Package {
        member: path.into(),
        attributes: attributes(root),
        primary_identifier: primary,
        covers,
        ncx,
    });
    Ok(())
}
pub(super) fn reader_fields(root: Node, path: &str, raw: crate::Fields) -> crate::Fields {
    let Some(metadata) = root.children().find(|n| n.has_tag_name((OPF, "metadata"))) else {
        return raw;
    };
    let mut record = Record::default();
    collect_metadata(root, metadata, path, &mut record, &mut Default::default());
    record.normalize();
    combine_fields(record.reader_fields(), raw)
}

fn collect_metadata(
    root: Node,
    metadata: Node,
    path: &str,
    r: &mut Record,
    duplicates: &mut std::collections::HashSet<String>,
) -> Option<usize> {
    let source = Source::Opf {
        member: path.into(),
    };
    let opf = root.tag_name().namespace();
    let mut ids = HashMap::new();
    for n in root.descendants().filter(Node::is_element) {
        if let Some(id) = n.attribute("id") {
            if ids.insert(id, Some(n)).is_some() {
                ids.insert(id, None);
                duplicates.insert(id.to_owned());
                r.diagnostics.push(format!("{path}: duplicate id {id}"));
            }
        }
    }
    let mut positions = HashMap::<NodeId, usize>::new();
    let mut refinements = Vec::new();
    for n in metadata.children().filter(Node::is_element) {
        let is_meta = tag(n, opf, "meta");
        let name = is_meta.then(|| n.attribute("name")).flatten();
        let value = name
            .and_then(|_| n.attribute("content"))
            .map(str::to_owned)
            .unwrap_or_else(|| xml_text(n));
        let mut o = Occurrence::element(source.clone(), n, Shape::Text(value));
        if n.children().any(|child| child.is_element()) {
            o.xml = Some(n.document().input_text()[n.range()].to_owned());
        }
        if is_meta {
            o.key = name.or_else(|| n.attribute("property")).map(str::to_owned)
        }
        let index = r.push(o);
        positions.insert(n.id(), index);
        if let Some(reference) = n.attribute("refines") {
            refinements.push((index, reference))
        }
    }
    for (index, reference) in refinements {
        let target = reference
            .strip_prefix('#')
            .and_then(|id| ids.get(id).copied().flatten().map(|n| (id, n)));
        if let Some((id, n)) = target {
            r.occurrences[index].target = Some(Target {
                id: id.into(),
                field: Name::element(n),
                occurrence: positions.get(&n.id()).copied(),
            });
        } else {
            let message = format!("Unresolved refinement {reference}");
            if let Some(error) = &mut r.occurrences[index].error {
                error.push_str(". ");
                error.push_str(&message);
            } else {
                r.occurrences[index].error = Some(message)
            }
        }
    }
    let primary = root
        .attribute("unique-identifier")
        .and_then(|id| ids.get(id).copied().flatten())
        .filter(|n| n.has_tag_name((DC, "identifier")))
        .and_then(|n| positions.get(&n.id()).copied());
    if primary.is_none() && root.has_attribute("unique-identifier") {
        r.diagnostics
            .push(format!("{path}: unresolved unique-identifier"))
    }
    primary
}
fn read_ncx(zip: &mut ZipArchive<File>, package: &str, path: &str, r: &mut Record) -> Result<()> {
    let xml = entry(zip, path)?;
    let doc = xml.parse()?;
    let root = doc.root_element();
    let ncx_ns = vocabulary(root, NCX, "ncx", path, r)?;
    let source = Source::Ncx {
        package: package.into(),
        member: path.into(),
    };
    for parent in root.children().filter(Node::is_element) {
        for n in parent.children().filter(Node::is_element) {
            let mut field = if tag(parent, ncx_ns, "head") && tag(n, ncx_ns, "meta") {
                Occurrence::element(
                    source.clone(),
                    n,
                    Shape::Text(n.attribute("content").unwrap_or("").into()),
                )
            } else if (tag(parent, ncx_ns, "docTitle") || tag(parent, ncx_ns, "docAuthor"))
                && tag(n, ncx_ns, "text")
            {
                Occurrence::element(source.clone(), n, Shape::Text(xml_text(n)))
            } else {
                continue;
            };
            field.key = Some(
                n.attribute("name")
                    .unwrap_or(parent.tag_name().name())
                    .into(),
            );
            r.push(field);
        }
    }
    Ok(())
}

fn read_front(
    zip: &mut ZipArchive<File>,
    package: &str,
    path: &str,
    index: usize,
    r: &mut Record,
) -> Result<()> {
    let xml = entry(zip, path)?;
    let doc = xml.parse()?;
    let Some(body) = doc.descendants().find(|n| n.has_tag_name("body")) else {
        return Ok(());
    };
    let text = body
        .descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect::<Vec<_>>()
        .join(" ");
    let label = format!(
        "{} {}",
        path,
        body.attribute(("http://www.idpf.org/2007/ops", "type"))
            .unwrap_or("")
    )
    .to_lowercase();
    let subtitles: Vec<_> = body
        .descendants()
        .filter(|n| {
            let class = n.attribute("class").unwrap_or("").to_lowercase();
            class.contains("untertitel")
                || class.split_whitespace().any(|c| c == "subtitle")
                || n.attribute(("http://www.idpf.org/2007/ops", "type"))
                    .unwrap_or("")
                    .split_whitespace()
                    .any(|t| t == "subtitle")
        })
        .collect();
    let lower = text.to_lowercase();
    let short = text.len() < 12000;
    let likely = short
        && (index < 5
            || !subtitles.is_empty()
            || ["copyright", "titlepage", "impressum", "titel"]
                .iter()
                .any(|k| label.contains(k))
            || ["©", "copyright", "auflage", "edition", "isbn"]
                .iter()
                .any(|k| lower.contains(k))
            || (text.len() < 600
                && body
                    .descendants()
                    .any(|n| n.has_tag_name("h1") || n.has_tag_name("h2"))));
    if !likely {
        return Ok(());
    }
    let source = Source::EpubFrontMatter {
        package: package.into(),
        member: path.into(),
    };
    r.push(Occurrence::element(source.clone(), body, Shape::Text(text)));
    for n in subtitles {
        let value = n
            .descendants()
            .filter(Node::is_text)
            .filter_map(|t| t.text())
            .collect::<Vec<_>>()
            .join(" ");
        let mut occurrence = Occurrence::element(
            source.clone(),
            n,
            Shape::Text(value.split_whitespace().collect::<Vec<_>>().join(" ")),
        );
        occurrence.key = Some("subtitle".into());
        r.push(occurrence);
    }
    for n in body
        .descendants()
        .filter(|n| n.has_tag_name("img") || n.has_tag_name("image"))
    {
        if let Some(href) = n
            .attribute("src")
            .or_else(|| n.attribute(("http://www.w3.org/1999/xlink", "href")))
            .or_else(|| n.attribute("href"))
        {
            r.push(Occurrence::element(
                source.clone(),
                n,
                Shape::Text(relative(path, href)?),
            ));
        }
    }
    Ok(())
}
