//! Read-only, folder-at-a-time WebDAV access for Nextcloud Files.
use base64::{engine::general_purpose::STANDARD, Engine};
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::time::Duration;
use url::Url;

type Result<T> = std::result::Result<T, String>;
const DAV: &str = "DAV:";
const PROPS: &str = r#"<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getetag/><d:getcontentlength/></d:prop></d:propfind>"#;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub href: String,
    pub name: String,
    pub folder: bool,
    pub etag: String,
    pub bytes: Option<u64>,
}

pub struct Account {
    root: Url,
    auth: String,
    agent: ureq::Agent,
}

impl Account {
    pub fn new(address: &str, user: &str, password: &str) -> Result<Self> {
        let mut root =
            Url::parse(address.trim()).map_err(|_| "Enter a complete HTTPS WebDAV URL.")?;
        if root.scheme() != "https"
            || !root.username().is_empty()
            || root.password().is_some()
            || root.fragment().is_some()
            || root.query().is_some()
        {
            return Err("Use the HTTPS WebDAV URL from Nextcloud Files settings.".into());
        }
        if user.is_empty() || user.contains(':') || password.is_empty() {
            return Err("Enter the Nextcloud username and app password.".into());
        }
        if !root.path().ends_with('/') {
            root.path_segments_mut()
                .map_err(|_| "Invalid folder URL")?
                .push("");
        }
        let _ = rustls::crypto::ring::default_provider().install_default();
        let config = ureq::Agent::config_builder()
            .allow_non_standard_methods(true)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(Some(Duration::from_secs(90)))
            .build();
        Ok(Self {
            root,
            auth: format!("Basic {}", STANDARD.encode(format!("{user}:{password}"))),
            agent: config.into(),
        })
    }

    pub fn root(&self) -> &str {
        self.root.as_str()
    }

    fn location(&self, href: &str) -> Result<Url> {
        let url = self
            .root
            .join(href)
            .map_err(|_| "Invalid remote location.")?;
        if url.origin() != self.root.origin()
            || !url.path().starts_with(self.root.path())
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path_segments().into_iter().flatten().any(|segment| {
                let s = percent_decode_str(segment).decode_utf8_lossy();
                s == "." || s == ".." || s.contains(['/', '\\']) || s.chars().any(char::is_control)
            })
        {
            return Err("The file is outside the configured WebDAV folder.".into());
        }
        Ok(url)
    }

    pub fn list(&self, folder: &str) -> Result<Vec<Entry>> {
        let parent = self.location(folder)?;
        let request = ureq::http::Request::builder()
            .method("PROPFIND")
            .uri(parent.as_str())
            .header("Authorization", &self.auth)
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(PROPS)
            .map_err(|e| e.to_string())?;
        let mut response = self
            .agent
            .run(request)
            .map_err(|e| format!("Could not list folder: {e}"))?;
        if response.status().as_u16() != 207 {
            return Err(format!(
                "Expected WebDAV folder listing, received HTTP {}.",
                response.status()
            ));
        }
        let xml = response
            .body_mut()
            .with_config()
            .limit(32 << 20)
            .read_to_string()
            .map_err(|e| e.to_string())?;
        self.entries(&parent, &xml)
    }

    fn entries(&self, parent: &Url, xml: &str) -> Result<Vec<Entry>> {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        if !doc.root_element().has_tag_name((DAV, "multistatus")) {
            return Err("Invalid WebDAV folder listing.".into());
        }
        fn child<'a, 'b>(
            n: roxmltree::Node<'a, 'b>,
            name: &str,
        ) -> Option<roxmltree::Node<'a, 'b>> {
            n.children().find(|n| n.has_tag_name((DAV, name)))
        }
        let mut entries = Vec::new();
        for row in doc
            .root_element()
            .children()
            .filter(|n| n.has_tag_name((DAV, "response")))
        {
            let Some(raw) = child(row, "href").and_then(|n| n.text()) else {
                continue;
            };
            let Ok(url) = parent.join(raw) else { continue };
            if self.location(url.as_str()).is_err() {
                continue;
            }
            let Some(segment) = url.path().trim_end_matches('/').strip_prefix(parent.path()) else {
                continue;
            };
            if segment.is_empty() || segment.contains('/') {
                continue;
            }
            let name = percent_decode_str(segment).decode_utf8_lossy().into_owned();
            let mut folder = false;
            let mut bytes = None;
            let mut etag = String::new();
            for stat in row.children().filter(|n| n.has_tag_name((DAV, "propstat"))) {
                let status = child(stat, "status").and_then(|n| n.text()).unwrap_or("");
                if status.split_whitespace().nth(1) != Some("200") {
                    continue;
                }
                let Some(prop) = child(stat, "prop") else {
                    continue;
                };
                folder |=
                    child(prop, "resourcetype").is_some_and(|n| child(n, "collection").is_some());
                if let Some(value) = child(prop, "getetag").and_then(|n| n.text()) {
                    etag = value.to_owned();
                }
                if let Some(value) = child(prop, "getcontentlength").and_then(|n| n.text()) {
                    bytes = value.trim().parse().ok();
                }
            }
            if !folder
                && !name.rsplit_once('.').is_some_and(|(_, ext)| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "pdf" | "epub" | "cbz" | "cbr"
                    )
                })
            {
                continue;
            }
            let mut href = url.to_string();
            if folder && !href.ends_with('/') {
                href.push('/');
            }
            entries.push(Entry {
                href,
                name,
                folder,
                etag,
                bytes,
            });
        }
        entries.sort_by_cached_key(|e| (!e.folder, e.name.to_lowercase()));
        Ok(entries)
    }

    pub fn download(
        &self,
        entry: &Entry,
        out: &mut impl Write,
        progress: impl FnMut(u64) -> bool,
    ) -> Result<String> {
        let url = self.location(&entry.href)?;
        let mut request = self
            .agent
            .get(url.as_str())
            .header("Authorization", &self.auth);
        if entry.etag.starts_with('"') {
            request = request.header("If-Match", &entry.etag);
        }
        let mut response = request
            .call()
            .map_err(|e| format!("Could not download book: {e}"))?;
        if response.status().as_u16() != 200 {
            return Err(format!("Unexpected HTTP {}.", response.status()));
        }
        let expected = response
            .headers()
            .get("Content-Length")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.parse().ok());
        let (size, digest) = transfer(&mut response.body_mut().as_reader(), out, progress)?;
        if expected.is_some_and(|n: u64| size != n)
            || entry.bytes.is_some_and(|n| size != n)
            || size == 0
        {
            return Err("Incomplete download. Refresh the folder and retry.".into());
        }
        Ok(digest)
    }
}

pub fn transfer(
    input: &mut impl Read,
    out: &mut impl Write,
    mut progress: impl FnMut(u64) -> bool,
) -> Result<(u64, String)> {
    let mut buffer = [0; 65536];
    let mut size = 0;
    let mut hash = Sha256::new();
    while progress(size) {
        let n = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok((size, format!("{:x}", hash.finalize())));
        }
        out.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        hash.update(&buffer[..n]);
        size += n as u64;
    }
    Err("Download cancelled.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lists_only_direct_books_and_folders_inside_account() {
        let a = Account::new("https://example.org/cloud/dav/files/Uwe", "Uwe", "secret").unwrap();
        let row = |href, typ| {
            format!("<response><href>{href}</href><propstat><status>HTTP/1.1 200 OK</status><prop><resourcetype>{typ}</resourcetype><getetag>123</getetag></prop></propstat></response>")
        };
        let xml = format!(
            "<multistatus xmlns='DAV:'>{}</multistatus>",
            [
                row(a.root(), ""),
                row("B%C3%BCcher/", "<collection/>"),
                row("a%20b.PDF", ""),
                row("skip.txt", ""),
                row("nested/x.pdf", ""),
                row("https://other.example/x.pdf", ""),
                row("..%2fother.pdf", "")
            ]
            .join("")
        );
        let entries = a.entries(&a.root, &xml).unwrap();
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["Bücher", "a b.PDF"]
        );
        assert!(entries[0].href.ends_with("B%C3%BCcher/"));
        assert!(Account::new("http://example.org", "u", "s").is_err());
    }
}

#[cfg(test)]
mod transport_tests {
    use super::*;
    use rustls::pki_types::PrivatePkcs8KeyDer;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::Arc,
        thread,
    };
    use ureq::tls::{Certificate, RootCerts, TlsConfig};

    #[test]
    fn authenticated_listing_and_conditional_download_over_tls() {
        let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = format!(
            "https://localhost:{}/cloud/dav/",
            socket.local_addr().unwrap().port()
        );
        let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let key = PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der());
        let mut account = Account::new(&address, "reader", "test").unwrap();
        let chain = vec![cert.cert.der().clone()];
        let root = Certificate::from_der(chain[0].as_ref()).to_owned();
        account.agent = ureq::Agent::config_builder()
            .allow_non_standard_methods(true)
            .proxy(None)
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::new_with_certs(&[root]))
                    .build(),
            )
            .build()
            .into();
        let server = Arc::new(
            rustls::ServerConfig::builder()
                .with_no_client_auth()
                .with_single_cert(chain, key.into())
                .unwrap(),
        );
        let handle = thread::spawn(move || {
            for step in 0..3 {
                let (tcp, _) = socket.accept().unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
                let mut stream = rustls::StreamOwned::new(
                    rustls::ServerConnection::new(server.clone()).unwrap(),
                    tcp,
                );
                let mut input = BufReader::new(&mut stream);
                let mut header = String::new();
                loop {
                    let before = header.len();
                    assert!(input.read_line(&mut header).unwrap() > 0);
                    if header[before..].trim().is_empty() {
                        break;
                    }
                }
                let header = header.to_lowercase();
                assert!(header.contains("authorization: basic cmvhzgvyonrlc3q="));
                let length = header
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                input.read_exact(&mut vec![0; length]).unwrap();
                let (status, body) = if step == 0 {
                    assert!(header.starts_with("propfind /cloud/dav/ "));
                    assert!(header.contains("depth: 1"));
                    (
                        "207 Multi-Status",
                        r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/cloud/dav/B%C3%BCcher%20A.pdf</d:href><d:propstat><d:prop><d:getetag>"v1"</d:getetag><d:getcontentlength>7</d:getcontentlength></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
                    )
                } else {
                    assert!(header.starts_with("get /cloud/dav/b%c3%bccher%20a.pdf "));
                    assert!(header.contains("if-match: \"v1\""));
                    if step == 1 {
                        ("200 OK", "PDFdata")
                    } else {
                        ("412 Precondition Failed", "replaced")
                    }
                };
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                stream.flush().unwrap();
            }
        });
        let entries = account.list(account.root()).unwrap();
        assert_eq!(entries[0].name, "Bücher A.pdf");
        let mut bytes = Vec::new();
        let hash = account.download(&entries[0], &mut bytes, |_| true).unwrap();
        assert_eq!(hash, format!("{:x}", Sha256::digest(b"PDFdata")));
        assert_eq!(bytes, b"PDFdata");
        assert!(account
            .download(&entries[0], &mut Vec::new(), |_| true)
            .is_err());
        handle.join().unwrap();
    }
}
