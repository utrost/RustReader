//! Library's OPDS 1.2 catalogue, scoped to the connected Nextcloud installation.
use super::{transfer, Account, Entry, Result};
use roxmltree::{Document, Node};
use serde::Serialize;
use std::io::Write;
use url::Url;

const ATOM: &str = "http://www.w3.org/2005/Atom";

#[derive(Clone, Debug, Serialize)]
pub struct Catalogue {
    pub title: String,
    pub entries: Vec<Publication>,
    pub next: Option<String>,
    pub search: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Publication {
    pub title: String,
    pub author: String,
    pub href: String,
    pub book: Option<Entry>,
    pub cover: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Resource {
    Feed,
    File,
    Cover,
}

fn child_text(node: Node<'_, '_>, tag: &str) -> String {
    node.children()
        .find(|n| n.has_tag_name((ATOM, tag)))
        .and_then(|n| n.text())
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn link<'a>(node: Node<'a, '_>, relation: &str) -> Option<Node<'a, 'a>> {
    node.children()
        .find(|n| n.has_tag_name((ATOM, "link")) && n.attribute("rel") == Some(relation))
}

fn extension(mime: &str) -> Option<&'static str> {
    match mime.split(';').next()?.trim() {
        "application/epub+zip" => Some("epub"),
        "application/pdf" => Some("pdf"),
        "application/vnd.comicbook+zip" => Some("cbz"),
        "application/vnd.comicbook-rar" | "application/x-cbr" => Some("cbr"),
        _ => None,
    }
}

fn filename(title: &str, ext: &str) -> String {
    let mut name = String::new();
    for c in title.chars() {
        if name.len() + c.len_utf8() > 160 {
            break;
        }
        name.push(if c.is_control() || "<>:\"/\\|?*".contains(c) {
            '_'
        } else {
            c
        });
    }
    let stem = name.trim_matches([' ', '.']);
    format!("{}.{ext}", if stem.is_empty() { "Book" } else { stem })
}

impl Account {
    fn catalogue_root(&self) -> Result<Url> {
        let (prefix, _) = self
            .root
            .path()
            .split_once("/remote.php/dav/files/")
            .ok_or("Connect using the personal WebDAV URL from Nextcloud Files settings.")?;
        self.root
            .join(&format!("{prefix}/index.php/apps/library/opds"))
            .map_err(|e| e.to_string())
    }

    fn catalogue_url(&self, base: &Url, href: &str, kind: Resource) -> Result<Url> {
        let root = self.catalogue_root()?;
        let url = base
            .join(href)
            .map_err(|_| "Invalid Library catalogue link.")?;
        let pretty = root
            .path()
            .strip_suffix("/index.php/apps/library/opds")
            .unwrap();
        let short = format!("{pretty}/apps/library/opds");
        let tail = url
            .path()
            .strip_prefix(root.path())
            .or_else(|| url.path().strip_prefix(&short));
        let valid = match (kind, tail) {
            (Resource::Feed, Some("" | "/")) => true,
            (Resource::File | Resource::Cover, Some(path)) => {
                let segments: Vec<_> = path.split('/').collect();
                matches!(segments.as_slice(), ["",grant,item,end] if grant.parse::<u64>().is_ok() && super::file_id(item).is_some()
                    && *end==if kind==Resource::File {"file"} else {"cover"})
            }
            _ => false,
        };
        if !valid
            || url.origin() != root.origin()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err("The link is outside this Library catalogue.".into());
        }
        Ok(url)
    }

    fn catalogue_get(&self, url: &Url) -> Result<ureq::http::Response<ureq::Body>> {
        let response=self.agent.get(url.as_str()).header("Authorization",&self.auth).call().map_err(|e|match e {
            ureq::Error::StatusCode(401|403) => "Register this account’s app password for OPDS under Library → Personal settings → Reading apps.".to_owned(),
            ureq::Error::StatusCode(404|410) => "This Library page or shared publication is no longer available.".to_owned(),
            _ => format!("Library catalogue request failed: {e}")
        })?;
        if response.status().as_u16() != 200 {
            return Err("Unexpected Library catalogue response.".into());
        }
        Ok(response)
    }

    pub fn catalogue(&self, href: &str, query: Option<&str>) -> Result<Catalogue> {
        let root = self.catalogue_root()?;
        let mut page = self.catalogue_url(&root, href, Resource::Feed)?;
        if let Some(q) = query {
            let q = q.trim();
            if q.is_empty() || q.chars().count() > 100 || q.chars().any(char::is_control) {
                return Err("Enter a search term of 1–100 characters.".into());
            }
            let params: Vec<_> = page
                .query_pairs()
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            if !params.iter().any(|(k, v)| k == "q" && v == "{searchTerms}") {
                return Err("This page has no Library search template.".into());
            }
            page.set_query(None);
            for (k, v) in params {
                page.query_pairs_mut()
                    .append_pair(&k, if k == "q" { q } else { &v });
            }
        }
        let xml = self
            .catalogue_get(&page)?
            .body_mut()
            .with_config()
            .limit(2 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| e.to_string())?;
        self.parse_catalogue(&page, &xml)
    }

    fn parse_catalogue(&self, page: &Url, xml: &str) -> Result<Catalogue> {
        let doc = Document::parse(xml).map_err(|_| "Library returned an unreadable catalogue.")?;
        let feed = doc.root_element();
        if !feed.has_tag_name((ATOM, "feed")) {
            return Err("Expected a Library OPDS feed.".into());
        }
        let target = |n: Node<'_, '_>, kind| {
            self.catalogue_url(page, n.attribute("href")?, kind)
                .ok()
                .map(String::from)
        };
        let mut entries = Vec::new();
        for row in feed.children().filter(|n| n.has_tag_name((ATOM, "entry"))) {
            let title = child_text(row, "title");
            let author = row
                .children()
                .filter(|n| n.has_tag_name((ATOM, "author")))
                .map(|a| child_text(a, "name"))
                .collect::<Vec<_>>()
                .join(", ");
            if let Some(n) = link(row, "http://opds-spec.org/acquisition") {
                let Some(ext) = n.attribute("type").and_then(extension) else {
                    continue;
                };
                let Some(href) = target(n, Resource::File) else {
                    continue;
                };
                let book = Entry {
                    href: href.clone(),
                    name: filename(&title, ext),
                    file_id: None,
                    folder: false,
                    etag: String::new(),
                    bytes: None,
                };
                let cover = link(row, "http://opds-spec.org/image/thumbnail")
                    .and_then(|n| target(n, Resource::Cover));
                entries.push(Publication {
                    title,
                    author,
                    href,
                    book: Some(book),
                    cover,
                });
            } else if let Some(href) =
                link(row, "subsection").and_then(|n| target(n, Resource::Feed))
            {
                entries.push(Publication {
                    title,
                    author,
                    href,
                    book: None,
                    cover: None,
                });
            }
        }
        let search = feed
            .children()
            .filter(|n| {
                n.has_tag_name((ATOM, "link"))
                    && n.attribute("rel") == Some("search")
                    && n.attribute("type") == Some("application/atom+xml")
            })
            .find_map(|n| target(n, Resource::Feed));
        Ok(Catalogue {
            title: child_text(feed, "title"),
            entries,
            search,
            next: link(feed, "next").and_then(|n| target(n, Resource::Feed)),
        })
    }

    pub fn catalogue_download(
        &self,
        href: &str,
        out: &mut impl Write,
        progress: impl FnMut(u64) -> bool,
    ) -> Result<String> {
        let url = self.catalogue_url(&self.catalogue_root()?, href, Resource::File)?;
        let mut response = self.catalogue_get(&url)?;
        let mime = response
            .headers()
            .get("Content-Type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if extension(mime).is_none() {
            return Err("Library returned an unsupported book type.".into());
        }
        let expected = response
            .headers()
            .get("Content-Length")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        let (bytes, digest) = transfer(&mut response.body_mut().as_reader(), out, progress)?;
        if expected.is_some_and(|n| n != bytes) || bytes == 0 {
            return Err("Incomplete Library download.".into());
        }
        Ok(digest)
    }

    pub fn catalogue_cover(&self, href: &str) -> Result<Vec<u8>> {
        let url = self.catalogue_url(&self.catalogue_root()?, href, Resource::Cover)?;
        self.catalogue_get(&url)?
            .body_mut()
            .with_config()
            .limit(2 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_links_keep_installation_and_grant_scope() {
        let a = Account::new(
            "https://books.test/cloud/remote.php/dav/files/u/",
            "u",
            "pw",
        )
        .unwrap();
        let root = a.catalogue_root().unwrap();
        let xml = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Liste</title><link rel="search" type="application/atom+xml" href="?view=lists&amp;group=2&amp;q={searchTerms}"/><link rel="next" href="?after=24"/><entry><title>Bücher / eins</title><author><name>Uwe</name></author><link rel="http://opds-spec.org/acquisition" href="/cloud/apps/library/opds/8/16/file" type="application/epub+zip"/></entry></feed>"#;
        let feed = a.parse_catalogue(&root, xml).unwrap();
        assert_eq!(
            feed.entries[0].book.as_ref().unwrap().name,
            "Bücher _ eins.epub"
        );
        assert!(feed.search.unwrap().contains("group=2"));
        assert!(feed.next.unwrap().ends_with("?after=24"));
        for bad in [
            "https://elsewhere.test/cloud/apps/library/opds/8/16/file",
            "/apps/library/opds/8/16/file",
            "/cloud/apps/library/opds/8/16/cover",
            "/cloud/apps/library/opds/8/16/file/extra",
        ] {
            assert!(a.catalogue_url(&root, bad, Resource::File).is_err());
        }
    }
}
