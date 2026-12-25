//! Folder browsing and revision-checked file transfers for Nextcloud Files.
mod catalogue;
mod edited_book;
use base64::{engine::general_purpose::STANDARD, Engine};
pub use catalogue::{Catalogue, Publication};
pub use edited_book::EditedCopy;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::time::Duration;
use url::Url;

type Result<T> = std::result::Result<T, String>;
const DAV: &str = "DAV:";
const NS: &str = r#"xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns""#;
const PROPS: &str =
    "<d:prop><d:resourcetype/><d:getetag/><d:getcontentlength/><oc:fileid/></d:prop>";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub file_id: Option<u64>,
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

impl Entry {
    pub fn has_strong_revision(&self) -> bool {
        require_revision(&self.etag).is_ok()
    }
}

fn file_id(text: &str) -> Option<u64> {
    text.bytes()
        .all(|c| c.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
        .filter(|id| *id != 0)
}

fn require_revision(tag: &str) -> Result<()> {
    let quoted = tag.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
    if quoted.is_some_and(|s| !s.bytes().any(|b| b <= 32 || b == 127 || b == b'"')) {
        Ok(())
    } else {
        Err("Download this book again to obtain a strong server revision before syncing.".into())
    }
}

fn server_root(address: &str) -> Result<Url> {
    let mut root = Url::parse(address.trim()).map_err(|_| "Enter a complete HTTPS WebDAV URL.")?;
    if root.scheme() == "http" {
        return Err("This address uses plain HTTP. Ask your administrator for an HTTPS WebDAV address reachable on this Wi-Fi or through a VPN on this device.".into());
    }
    if root.scheme() != "https"
        || !root.username().is_empty()
        || root.password().is_some()
        || root.fragment().is_some()
        || root.query().is_some()
    {
        return Err("Use the HTTPS WebDAV URL from Nextcloud Files settings.".into());
    }
    if !root.path().ends_with('/') {
        root.path_segments_mut()
            .map_err(|_| "Invalid folder URL")?
            .push("");
    }
    Ok(root)
}

#[cfg(feature = "fixture-ca")]
impl Account {
    /// Trust only the caller's disposable server certificate during installed integration tests.
    pub fn with_fixture_certificate(mut self, der: &[u8]) -> Self {
        use ureq::tls::{Certificate, RootCerts, TlsConfig};
        self.agent = ureq::Agent::config_builder()
            .allow_non_standard_methods(true)
            .max_redirects(0)
            .proxy(None)
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::new_with_certs(&[
                        Certificate::from_der(der).to_owned()
                    ]))
                    .build(),
            )
            .build()
            .into();
        self
    }
}

fn dav_agent() -> ureq::Agent {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let config = ureq::Agent::config_builder()
        .allow_non_standard_methods(true)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(90)))
        .build();
    config.into()
}

/// Check reachability with the same trust roots as file transfers, before requesting a password.
pub fn check_address(address: &str) -> Result<()> {
    let root = server_root(address)?;
    check_server(&dav_agent(), &root)
}

fn check_server(agent: &ureq::Agent, root: &Url) -> Result<()> {
    let request = ureq::http::Request::builder()
        .method("PROPFIND")
        .uri(root.as_str())
        .header("Depth", "0")
        .body(())
        .map_err(|_| "Enter a complete HTTPS WebDAV URL.")?;
    match agent.run(request) {
        Ok(response) if response.status().as_u16() == 207 => Ok(()),
        Err(ureq::Error::StatusCode(401 | 403)) => Ok(()),
        Ok(_) | Err(ureq::Error::StatusCode(404 | 405)) => Err(
            "The server answered, but this address did not accept WebDAV. Copy the full WebDAV URL from Nextcloud Files settings.".into()),
        Err(ureq::Error::StatusCode(status)) => Err(format!("The server returned HTTP {status}. Check the WebDAV address or try again later.")),
        Err(error) => Err(connection_error(error)),
    }
}

fn connection_error(error: ureq::Error) -> String {
    use ureq::Error;
    let tls = match &error {
        Error::Tls(_) | Error::Rustls(_) => true,
        Error::Io(io) => io
            .get_ref()
            .is_some_and(|cause| cause.is::<rustls::Error>()),
        _ => false,
    };
    if tls {
        "Could not verify the HTTPS connection. Check the device clock and ask your administrator to check the certificate, hostname and certificate chain.".into()
    } else {
        "Could not reach the HTTPS server. Check Wi-Fi or VPN access and ask your administrator for a WebDAV address reachable from this device.".into()
    }
}

impl Account {
    pub fn new(address: &str, user: &str, password: &str) -> Result<Self> {
        let root = server_root(address)?;
        if user.is_empty() || user.contains(':') || password.is_empty() {
            return Err("Enter the Nextcloud username and app password.".into());
        }
        Ok(Self {
            root,
            auth: format!("Basic {}", STANDARD.encode(format!("{user}:{password}"))),
            agent: dav_agent(),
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
        let xml = self.properties(&parent, "1")?;
        self.entries(&parent, &xml, false)
    }

    fn properties(&self, url: &Url, depth: &str) -> Result<String> {
        let request = ureq::http::Request::builder()
            .method("PROPFIND")
            .uri(url.as_str())
            .header("Authorization", &self.auth)
            .header("Depth", depth)
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(format!("<d:propfind {NS}>{PROPS}</d:propfind>"))
            .map_err(|e| e.to_string())?;
        self.multistatus(request)
    }

    fn multistatus(&self, request: ureq::http::Request<String>) -> Result<String> {
        let mut response = self
            .agent
            .run(request)
            .map_err(|e| format!("Nextcloud could not read this location: {e}"))?;
        if response.status().as_u16() != 207 {
            return Err(format!(
                "Expected WebDAV folder listing, received HTTP {}.",
                response.status()
            ));
        }
        response
            .body_mut()
            .with_config()
            .limit(32 << 20)
            .read_to_string()
            .map_err(|e| e.to_string())
    }

    /// Exchange locations only with the Library API on the configured Nextcloud installation.
    pub fn library_passage(
        &self,
        file: &str,
        revision: &str,
        body: Option<&str>,
    ) -> Result<String> {
        self.library_request(file, revision, body, false)
    }

    /// List, preview or confirm an append to linked notes with separate device authorization.
    pub fn library_notes(&self, file: &str, revision: &str, body: Option<&str>) -> Result<String> {
        self.library_request(file, revision, body, true)
    }

    fn library_request(
        &self,
        file: &str,
        revision: &str,
        body: Option<&str>,
        notes: bool,
    ) -> Result<String> {
        let endpoint = if notes { "notes" } else { "place" };
        let limit = if notes { 65536 } else { 8192 };
        let id = file_id(file).ok_or("Invalid Nextcloud file ID.")?;
        if revision.len() != 64
            || !revision.bytes().all(|b| b.is_ascii_hexdigit())
            || body.is_some_and(|s| s.len() > limit)
        {
            return Err("Invalid Library passage.".into());
        }
        let (prefix, tail) = self
            .root
            .path()
            .split_once("/remote.php/dav/files/")
            .ok_or("Use the personal WebDAV URL from Nextcloud Files settings.")?;
        if tail.trim_matches('/').is_empty() {
            return Err("Use a personal WebDAV URL.".into());
        }
        let mut url = self.root.clone();
        url.set_path(&format!(
            "{prefix}/index.php/apps/library/api/v1/rustreader/{id}/{endpoint}"
        ));
        url.query_pairs_mut().append_pair("revision", revision);
        let response = match body {
            Some(json) => self
                .agent
                .post(url.as_str())
                .header("Authorization", &self.auth)
                .header("Content-Type", "application/json")
                .send(json),
            None => self
                .agent
                .get(url.as_str())
                .header("Authorization", &self.auth)
                .call(),
        };
        let mut response=response.map_err(|e|match e{
            ureq::Error::StatusCode(401|403) if notes => "Register this app password for RustReader linked notes in Library’s Reading apps settings.".into(),
            ureq::Error::StatusCode(409) if notes => "The note or book changed. Review the current destination before appending.".into(),
            ureq::Error::StatusCode(404) if notes => "The book, linked note or Library notes service is unavailable.".into(),
            ureq::Error::StatusCode(401|403)=>"Register this app password for RustReader passage exchange in Library Reading apps.".into(),
            ureq::Error::StatusCode(409)=>"The edition or synced place changed. Pull the published place before trying again.".into(),
            ureq::Error::StatusCode(404)=>"The Library book or passage service is unavailable.".into(),
            _=>format!("Library passage request failed: {e}")
        })?;
        if response.status().as_u16() != 200 {
            return Err("Unexpected Library response.".into());
        }
        response
            .body_mut()
            .with_config()
            .limit(65536)
            .read_to_string()
            .map_err(|e| e.to_string())
    }

    /// Validate the current resource even when the caller can reuse local bytes.
    pub fn refresh(&self, selected: &Entry) -> Result<Entry> {
        let url = self.location(&selected.href)?;
        let parent = url.join(".").map_err(|e| e.to_string())?;
        let xml = self.properties(&url, "0")?;
        self.entries(&parent, &xml, false)?
            .into_iter()
            .find(|e| {
                !e.folder
                    && e.name == selected.name
                    && (selected.file_id.is_none() || selected.file_id == e.file_id)
            })
            .ok_or_else(|| {
                "This book moved, was replaced, or is no longer available. Refresh the folder."
                    .into()
            })
    }

    /// Resolve Nextcloud's /f/<fileid> permalink in the configured user's DAV tree.
    pub fn resolve_link(&self, link: &str) -> Result<Entry> {
        let (prefix, scope) = self
            .root
            .path()
            .split_once("/remote.php/dav/")
            .filter(|(_, s)| s.starts_with("files/"))
            .ok_or(
                "Use the personal WebDAV URL from Nextcloud Files settings to open a file link.",
            )?;
        let link = link.trim();
        let https;
        let link = if let Some(tail) = link.strip_prefix("rustreader://") {
            https = format!("https://{tail}");
            &https
        } else {
            link
        };
        let url =
            Url::parse(link).map_err(|_| "Enter a Nextcloud file link ending in /f/<number>.")?;
        if url.origin() != self.root.origin()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("Choose a file link from the connected Nextcloud server.".into());
        }
        let path = url.path().strip_prefix(prefix).unwrap_or("");
        let id = path
            .strip_prefix("/f/")
            .or_else(|| path.strip_prefix("/index.php/f/"))
            .and_then(file_id)
            .ok_or("Enter a file link from this Nextcloud installation ending in /f/<number>.")?;
        let endpoint = self
            .root
            .join(&format!("{prefix}/remote.php/dav/"))
            .map_err(|e| e.to_string())?;
        let scope = scope
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let body = format!("<d:searchrequest {NS}><d:basicsearch><d:select>{PROPS}</d:select>\
            <d:from><d:scope><d:href>/{scope}</d:href><d:depth>infinity</d:depth></d:scope></d:from>\
            <d:where><d:eq><d:prop><oc:fileid/></d:prop><d:literal>{id}</d:literal></d:eq></d:where>\
            </d:basicsearch></d:searchrequest>");
        let request = ureq::http::Request::builder()
            .method("SEARCH")
            .uri(endpoint.as_str())
            .header("Authorization", &self.auth)
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(body)
            .map_err(|e| e.to_string())?;
        let xml = self.multistatus(request)?;
        self.entries(&self.root, &xml, true)?
            .into_iter()
            .find(|e| !e.folder && e.file_id == Some(id))
            .ok_or_else(|| {
                "This file is unavailable to the connected account or has an unsupported format."
                    .into()
            })
    }

    fn entries(&self, parent: &Url, xml: &str, nested: bool) -> Result<Vec<Entry>> {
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
            if segment.is_empty() || (!nested && segment.contains('/')) {
                continue;
            }
            let segment = segment.rsplit('/').next().unwrap_or(segment);
            let name = percent_decode_str(segment).decode_utf8_lossy().into_owned();
            let mut folder = false;
            let mut bytes = None;
            let mut etag = String::new();
            let mut id = None;
            let mut found = false;
            for stat in row.children().filter(|n| n.has_tag_name((DAV, "propstat"))) {
                let status = child(stat, "status").and_then(|n| n.text()).unwrap_or("");
                if status.split_whitespace().nth(1) != Some("200") {
                    continue;
                }
                let Some(prop) = child(stat, "prop") else {
                    continue;
                };
                found = true;
                if let Some(value) = prop
                    .children()
                    .find(|n| n.has_tag_name(("http://owncloud.org/ns", "fileid")))
                {
                    id = value.text().and_then(file_id);
                }
                folder |=
                    child(prop, "resourcetype").is_some_and(|n| child(n, "collection").is_some());
                if let Some(value) = child(prop, "getetag").and_then(|n| n.text()) {
                    etag = value.to_owned();
                }
                if let Some(value) = child(prop, "getcontentlength").and_then(|n| n.text()) {
                    bytes = value.trim().parse().ok();
                }
            }
            if !found
                || !folder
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
                file_id: id,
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

    /// Replace the specific revision downloaded by this device. A server may
    /// omit the new ETag after PUT; a fresh download then establishes a new baseline.
    pub fn upload(&self, href: &str, baseline: &str, source: &std::fs::File) -> Result<String> {
        let url = self.location(href)?;
        require_revision(baseline)?;
        let response = self
            .agent
            .put(url.as_str())
            .header("Authorization", &self.auth)
            .header("If-Match", baseline)
            .header("Content-Type", "application/octet-stream")
            .send(source)
            .map_err(|e| match e {
                ureq::Error::StatusCode(412 | 409 | 404) => {
                    "The server copy changed or was removed. Your local file is preserved.".into()
                }
                other => format!("Upload failed: {other}"),
            })?;
        if !matches!(response.status().as_u16(), 200 | 204) {
            return Err(format!(
                "Unexpected upload response: HTTP {}",
                response.status()
            ));
        }
        Ok(response
            .headers()
            .get("ETag")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned())
    }

    /// Move within the original folder, only if the source revision still matches
    /// and the destination is vacant.
    pub fn rename(&self, entry: &Entry, name: &str) -> Result<Entry> {
        let baseline = entry.etag.as_str();
        require_revision(baseline)?;
        let source = self.location(&entry.href)?;
        let old_name = source
            .path_segments()
            .and_then(|mut s| s.next_back())
            .unwrap_or("");
        let extension = |s: &str| s.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase());
        if old_name.is_empty()
            || name.trim().is_empty()
            || name.contains(['/', '\\'])
            || name.chars().any(char::is_control)
            || extension(name).is_none()
            || extension(name) != extension(&percent_decode_str(old_name).decode_utf8_lossy())
        {
            return Err(
                "Choose a filename with the original book extension in the same folder.".into(),
            );
        }
        let mut dest = source.clone();
        dest.path_segments_mut()
            .map_err(|_| "Invalid remote folder.")?
            .pop()
            .push(name);
        let destination = self.location(dest.as_str())?;
        let request = ureq::http::Request::builder()
            .method("MOVE")
            .uri(source.as_str())
            .header("Authorization", &self.auth)
            .header("If-Match", baseline)
            .header("Destination", destination.as_str())
            .header("Overwrite", "F")
            .body(())
            .map_err(|e| e.to_string())?;
        let response = self.agent.run(request).map_err(|e| match e {
            ureq::Error::StatusCode(412 | 409 | 404) => {
                "Rename declined. The destination exists or the original remote file changed."
                    .into()
            }
            other => format!(
                "Could not confirm the remote rename: {other}. Refresh the folder before retrying."
            ),
        })?;
        if response.status().as_u16() != 201 {
            return Err(format!(
                "Unexpected MOVE response: HTTP {}. Refresh the folder.",
                response.status()
            ));
        }
        // A server can generate a different revision for the destination.
        let tag = response
            .headers()
            .get("ETag")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        Ok(Entry {
            file_id: entry.file_id,
            href: destination.into(),
            name: name.into(),
            folder: false,
            etag: tag.into(),
            bytes: None,
        })
    }

    /// Some DAV servers omit the new ETag after PUT or MOVE. Only adopt a
    /// discovered ETag after verifying the bytes of that exact revision.
    pub fn verified_revision(&self, entry: &Entry, digest: &str) -> Result<String> {
        if require_revision(&entry.etag).is_ok() {
            return Ok(entry.etag.clone());
        }
        let parent = self
            .location(&entry.href)?
            .join(".")
            .map_err(|e| e.to_string())?;
        let listed = self
            .list(parent.as_str())?
            .into_iter()
            .find(|e| {
                !e.folder
                    && e.name == entry.name
                    && (entry.file_id.is_none() || e.file_id == entry.file_id)
            })
            .ok_or("Could not locate the synced book. Refresh the folder.")?;
        require_revision(&listed.etag)?;
        if self.download(&listed, &mut std::io::sink(), |_| true)? != digest {
            return Err(
                "The remote contents changed. Download and review before syncing again.".into(),
            );
        }
        Ok(listed.etag)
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
    fn a_file_link_belongs_to_one_installation_and_contains_only_an_id() {
        let a = Account::new(
            "https://books.test/cloud/remote.php/dav/files/me/",
            "me",
            "test",
        )
        .unwrap();
        for link in [
            "https://elsewhere.test/cloud/f/7",
            "https://books.test/other/f/7",
            "http://books.test/cloud/f/7",
            "rustreader://books.test:444/cloud/f/7",
            "https://other@books.test/cloud/f/7",
            "https://books.test/cloud/f/7?download=1",
            "https://books.test/cloud/f/7#secret",
            "https://books.test/cloud/f/0",
            "https://books.test/cloud/f/7/book.pdf",
            "https://books.test/cloud/f/+7",
        ] {
            let error = a.resolve_link(link).unwrap_err();
            assert!(
                !error.contains("could not read"),
                "unexpected network request for {link}"
            );
        }
    }

    #[test]
    fn stale_and_unsuccessful_properties_cannot_supply_a_file_id() {
        let a = Account::new(
            "https://books.test/cloud/remote.php/dav/files/me/",
            "me",
            "test",
        )
        .unwrap();
        let xml = r#"<multistatus xmlns="DAV:" xmlns:o="http://owncloud.org/ns">
          <response><href>removed.pdf</href><propstat><prop><o:fileid>6</o:fileid></prop><status>HTTP/1.1 403 Forbidden</status></propstat></response>
          <response><href>book.pdf</href><propstat><prop><o:fileid>7</o:fileid></prop><status>HTTP/1.1 200 OK</status></propstat><propstat><prop><o:fileid>8</o:fileid></prop><status>HTTP/1.1 404 Not Found</status></propstat></response>
          </multistatus>"#;
        let entries = a.entries(&a.root, xml, false).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].file_id, Some(7));
    }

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
        let entries = a.entries(&a.root, &xml, false).unwrap();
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

    fn disposable_account() -> Account {
        let var = |key| std::env::var(key).unwrap();
        let user = var("RR_TEST_DAV_USER");
        let server = var("RR_TEST_DAV_SERVER");
        let root = format!("{server}/remote.php/dav/files/{user}/");
        let mut a = Account::new(&root, &user, &var("RR_TEST_DAV_PASSWORD")).unwrap();
        let der = std::fs::read(var("RR_TEST_DAV_CERT")).unwrap();
        a.agent = ureq::Agent::config_builder()
            .allow_non_standard_methods(true)
            .max_redirects(0)
            .proxy(None)
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::new_with_certs(&[
                        Certificate::from_der(&der).to_owned()
                    ]))
                    .build(),
            )
            .build()
            .into();
        a
    }

    #[test]
    #[ignore = "requires a paginated disposable Library catalogue"]
    fn browses_disposable_catalogue() {
        let a = disposable_account();
        let root = a.catalogue("", None).unwrap();
        let find = |feed: &Catalogue, title: &str| {
            feed.entries
                .iter()
                .find(|row| row.title == title)
                .unwrap()
                .href
                .clone()
        };
        let start = std::time::Instant::now();
        let first = a.catalogue(&find(&root, "Books"), None).unwrap();
        eprintln!(
            "First book page: {:?}, {} entries",
            start.elapsed(),
            first.entries.len()
        );
        assert_eq!(first.entries.len(), 24);
        let second = a.catalogue(first.next.as_deref().unwrap(), None).unwrap();
        assert!(!second.entries.is_empty());
        assert!(second
            .entries
            .iter()
            .all(|row| first.entries.iter().all(|old| old.href != row.href)));
        let lists = a.catalogue(&find(&root, "Lists"), None).unwrap();
        let scope = a
            .catalogue(&find(&lists, &std::env::var("RR_TEST_LIST").unwrap()), None)
            .unwrap();
        let title = std::env::var("RR_TEST_BOOK").unwrap();
        let hits = a
            .catalogue(scope.search.as_deref().unwrap(), Some(&title))
            .unwrap();
        let mut bytes = Vec::new();
        let digest = a
            .catalogue_download(&find(&hits, &title), &mut bytes, |_| true)
            .unwrap();
        assert_eq!(digest, std::env::var("RR_TEST_BOOK_SHA256").unwrap());
    }

    #[test]
    #[ignore = "requires a disposable Library share before or after revocation"]
    fn rechecks_shared_acquisition() {
        let a = disposable_account();
        let href = std::env::var("RR_TEST_SHARED_ACQUISITION").unwrap();
        let mut bytes = Vec::new();
        let result = a.catalogue_download(&href, &mut bytes, |_| true);
        if std::env::var_os("RR_TEST_REVOKED").is_some() {
            assert!(result.is_err());
            assert!(bytes.is_empty());
        } else {
            assert_eq!(
                result.unwrap(),
                std::env::var("RR_TEST_BOOK_SHA256").unwrap()
            );
        }
        let owner_file = std::env::var("RR_TEST_OWNER_FILE").unwrap();
        let revision = std::env::var("RR_TEST_OWNER_REVISION").unwrap();
        assert!(a.library_passage(&owner_file, &revision, None).is_err());
    }

    #[test]
    #[ignore = "requires the disposable Library passage endpoint and fixture certificate"]
    fn exchanges_disposable_library_passage() {
        let a = disposable_account();
        let fixture = std::env::var("RR_TEST_PASSAGE").unwrap();
        let token: serde_json::Value =
            serde_json::from_slice(&std::fs::read(fixture).unwrap()).unwrap();
        let file = token["edition"]["file"].as_str().unwrap();
        let revision = token["edition"]["revision"].as_str().unwrap();
        let body = a.library_passage(file, revision, None).unwrap();
        let remote: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(remote["protocol"], "library-passage");
        let payload =
            serde_json::json!({"generation":remote["generation"],"passage":token}).to_string();
        let after = a.library_passage(file, revision, Some(&payload)).unwrap();
        let written: serde_json::Value = serde_json::from_str(&after).unwrap();
        let actual: serde_json::Value =
            serde_json::from_str(&a.library_passage(file, revision, None).unwrap()).unwrap();
        assert_eq!(actual["generation"], written["generation"]);
        assert_eq!(actual["places"][0]["passage"]["point"], token["point"]);
    }

    #[test]
    #[ignore = "run via tests/check_nextcloud_identity.py with a disposable Nextcloud"]
    fn resolves_disposable_nextcloud_file() {
        let var = |key| std::env::var(key).unwrap();
        let server = var("RR_TEST_DAV_SERVER");
        let a = disposable_account();
        let root = a.root().to_string();
        let id: u64 = var("RR_TEST_DAV_ID").parse().unwrap();
        let link = format!("{}/f/{id}", server.replacen("https://", "rustreader://", 1));
        let resolved = a.resolve_link(&link);
        let expected = var("RR_TEST_DAV_PATH");
        if expected.is_empty() {
            assert!(resolved.is_err(), "access survived removal of the share");
        } else {
            let entry = resolved.unwrap();
            assert_eq!(entry.href, format!("{root}{expected}"));
            let current = a.refresh(&entry).unwrap();
            assert_eq!(current.file_id, Some(id));
            assert!(current.has_strong_revision());
            std::fs::write(
                var("RR_TEST_DAV_ENTRY"),
                serde_json::to_vec(&current).unwrap(),
            )
            .unwrap();
            if let Ok(path) = std::env::var("RR_TEST_DAV_BYTES") {
                let mut file = std::fs::File::create(path).unwrap();
                assert_eq!(
                    a.download(&current, &mut file, |_| true).unwrap(),
                    var("RR_TEST_DAV_DIGEST")
                );
            }
        }
        if let Ok(path) = std::env::var("RR_TEST_DAV_STALE") {
            let entry = Entry {
                href: format!("{root}{path}"),
                name: path.rsplit('/').next().unwrap().into(),
                file_id: Some(id),
                folder: false,
                etag: String::new(),
                bytes: None,
            };
            assert!(
                a.refresh(&entry).is_err(),
                "stale listing opened a different or revoked file"
            );
        }
    }

    #[test]
    fn address_check_explains_plain_http_and_malformed_urls_before_connecting() {
        assert!(check_address("http://192.168.1.1/dav")
            .unwrap_err()
            .contains("plain HTTP"));
        assert!(check_address("not a URL")
            .unwrap_err()
            .contains("complete HTTPS"));
        assert!(check_address("https://name:secret@localhost/")
            .unwrap_err()
            .contains("WebDAV URL"));
        assert!(connection_error(ureq::Error::HostNotFound).contains("Wi-Fi or VPN"));
    }

    #[test]
    fn address_check_reports_untrusted_certificates() {
        let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = format!("https://localhost:{}/", socket.local_addr().unwrap().port());
        let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let _ = rustls::crypto::ring::default_provider().install_default();
        let agent = ureq::Agent::config_builder()
            .allow_non_standard_methods(true)
            .proxy(None)
            .build()
            .new_agent();
        let server = Arc::new(
            rustls::ServerConfig::builder()
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert.cert.der().clone()],
                    PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()).into(),
                )
                .unwrap(),
        );
        let handle = thread::spawn(move || {
            let (mut tcp, _) = socket.accept().unwrap();
            let mut connection = rustls::ServerConnection::new(server).unwrap();
            let _ = connection.complete_io(&mut tcp);
        });
        let message = check_server(&agent, &server_root(&addr).unwrap()).unwrap_err();
        handle.join().unwrap();
        assert!(message.contains("certificate"), "{message}");
    }

    #[test]
    fn browses_uploads_and_renames_only_matching_revisions_over_tls() {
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
        let port = socket.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            for step in -1..7 {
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
                if step == -1 {
                    assert!(header.starts_with("propfind /cloud/dav/ "));
                    assert!(header.contains("depth: 0"));
                    assert!(!header.contains("authorization:"));
                    stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
                    stream.flush().unwrap();
                    continue;
                }
                assert!(header.contains("authorization: basic cmvhzgvyonrlc3q="));
                let length = header
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let mut received = vec![0; length];
                input.read_exact(&mut received).unwrap();
                let (status, body) = if step == 0 {
                    assert!(header.starts_with("propfind /cloud/dav/ "));
                    assert!(header.contains("depth: 1"));
                    (
                        "207 Multi-Status",
                        r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/cloud/dav/B%C3%BCcher%20A.pdf</d:href><d:propstat><d:prop><d:getetag>"v1"</d:getetag><d:getcontentlength>7</d:getcontentlength></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
                    )
                } else if step >= 5 {
                    assert!(header.starts_with("move /cloud/dav/b%c3%bccher%20a.pdf "));
                    assert!(header.contains("if-match: \"v2\""));
                    assert!(header.contains("overwrite: f"));
                    assert!(header.contains(&format!(
                        "destination: https://localhost:{port}/cloud/dav/m%c3%bcller,%20anna.pdf"
                    )));
                    if step == 5 {
                        ("412 Precondition Failed", "")
                    } else {
                        ("201 Created", "")
                    }
                } else if step >= 3 {
                    assert!(header.starts_with("put /cloud/dav/b%c3%bccher%20a.pdf "));
                    assert!(header.contains("if-match: \"v1\""));
                    assert_eq!(received, b"edited");
                    if step == 3 {
                        ("412 Precondition Failed", "")
                    } else {
                        ("204 No Content", "")
                    }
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
                    "HTTP/1.1 {status}\r\nConnection: close\r\nETag: \"v2\"\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                stream.flush().unwrap();
            }
        });
        check_server(&account.agent, &account.root).unwrap();
        let entries = account.list(account.root()).unwrap();
        assert_eq!(entries[0].name, "Bücher A.pdf");
        let mut bytes = Vec::new();
        let hash = account.download(&entries[0], &mut bytes, |_| true).unwrap();
        assert_eq!(hash, format!("{:x}", Sha256::digest(b"PDFdata")));
        assert_eq!(bytes, b"PDFdata");
        assert!(account
            .download(&entries[0], &mut Vec::new(), |_| true)
            .is_err());
        let path = std::env::temp_dir().join(format!("rr-dav-test-{}-{port}", std::process::id()));
        let mut saved = std::fs::File::create_new(&path).unwrap();
        saved.write_all(b"edited").unwrap();
        drop(saved);
        let upload =
            |tag| account.upload(&entries[0].href, tag, &std::fs::File::open(&path).unwrap());
        for tag in ["", "*", "W/\"weak\""] {
            assert!(upload(tag).is_err());
        }
        assert!(upload("\"v1\"").is_err());
        assert_eq!(upload("\"v1\"").unwrap(), "\"v2\"");
        std::fs::remove_file(path).unwrap();
        let mut synced = entries[0].clone();
        synced.etag = "\"v2\"".into();
        let rename = |name| account.rename(&synced, name);
        assert!(rename("../other.pdf").is_err());
        assert!(rename("other.epub").is_err());
        assert!(rename("Müller, Anna.pdf").is_err());
        let moved = rename("Müller, Anna.pdf").unwrap();
        assert_eq!(moved.name, "Müller, Anna.pdf");
        assert!(moved.href.ends_with("/M%C3%BCller,%20Anna.pdf"));
        assert_eq!(moved.etag, "\"v2\"");
        handle.join().unwrap();
    }
}
