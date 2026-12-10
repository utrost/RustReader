"""Verify file-ID handoffs, moves, replacements and revoked shares on a disposable Nextcloud."""
import argparse
import base64
from contextlib import ExitStack
import hashlib
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import ssl
import subprocess
import sys
import tempfile
import threading
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]


def fixture_proxy(upstream, directory):
    # The fixture exposes HTTP on loopback. Keep HTTPS mandatory in the reader
    # and trust a one-run certificate only in the Rust integration test process.
    cert, key, der = (directory / n for n in ("cert.pem", "key.pem", "cert.der"))
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                    "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1",
                    "-addext", "basicConstraints=critical,CA:FALSE", "-keyout", key, "-out", cert],
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run(["openssl", "x509", "-in", cert, "-outform", "DER", "-out", der], check=True)

    class Proxy(BaseHTTPRequestHandler):
        def forward(self):
            if self.command == "GET":
                self.server.downloads += 1
            if self.command == "PROPFIND" and self.headers.get("Depth") == "1":
                self.server.folder_listings += 1
            body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
            headers = {k: self.headers[k] for k in ("Authorization", "If-Match", "Depth", "Content-Type")
                       if k in self.headers}
            connection = http.client.HTTPConnection("127.0.0.1", upstream, timeout=30)
            try:
                connection.request(self.command, self.path, body, headers)
                response = connection.getresponse()
                data = response.read()
                self.send_response(response.status)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
            finally:
                connection.close()

        do_PROPFIND = do_SEARCH = do_GET = do_POST = forward

        def log_message(self, *args):
            pass

    proxy = ThreadingHTTPServer(("127.0.0.1", 0), Proxy)
    proxy.downloads = 0
    proxy.folder_listings = 0
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(cert, key)
    proxy.socket = tls.wrap_socket(proxy.socket, server_side=True)
    threading.Thread(target=proxy.serve_forever, daemon=True).start()
    return proxy, der


def run(container):
    label = subprocess.check_output(["docker", "inspect", "--format",
        '{{index .Config.Labels "library.disposable"}}', container], text=True).strip()
    if label != "personal-lists":
        raise ValueError("Use a disposable Nextcloud created by Library's dev-lists-instance.sh")
    binding = subprocess.check_output(["docker", "port", container, "80/tcp"], text=True).strip()
    host, port = binding.split(":")
    if host != "127.0.0.1":
        raise ValueError("Expected a loopback-only disposable instance")
    origin = f"http://{binding}"
    occ = ["docker", "exec", "-u", "www-data"]
    sharing = "/ocs/v2.php/apps/files_sharing/api/v1/shares"
    with ExitStack() as stack:
        temp = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        for folder in ("downloads", "records"):
            (temp / folder).mkdir()
        proxy, der = fixture_proxy(int(port), temp)
        stack.callback(proxy.server_close)
        stack.callback(proxy.shutdown)
        server = f"https://127.0.0.1:{proxy.server_port}"
        users = {}
        for role in ("owner", "guest"):
            user, pwd = "rr-" + role + "-" + secrets.token_hex(4), secrets.token_urlsafe(24)
            subprocess.run([*occ, "-e", "OC_PASS", container, "php", "occ",
                            "user:add", "--password-from-env", user], env={**os.environ, "OC_PASS": pwd},
                           check=True, stdout=subprocess.DEVNULL)
            stack.callback(subprocess.run, [*occ, container, "php", "occ", "user:delete", user],
                           check=True, stdout=subprocess.DEVNULL)
            users[role] = user, pwd
        owner, guest = users["owner"][0], users["guest"][0]
        dav = f"/remote.php/dav/files/{owner}"

        def request(method, path, body=None, headers=None):
            auth = base64.b64encode(f"{owner}:{users['owner'][1]}".encode()).decode()
            req = urllib.request.Request(origin + path, data=body, method=method,
                headers={"Authorization": "Basic " + auth, "OCS-APIRequest": "true", **(headers or {})})
            with urllib.request.urlopen(req, timeout=30) as reply:
                return reply.read()

        def revision(path):
            props = b'<d:propfind xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns"><d:prop><oc:fileid/><d:getetag/></d:prop></d:propfind>'
            xml = request("PROPFIND", dav + "/" + path, props, {"Depth": "0", "Content-Type": "application/xml"})
            tree = ET.fromstring(xml)
            return tree.findtext(".//{http://owncloud.org/ns}fileid"), tree.findtext(".//{DAV:}getetag")

        def check(role, fid, path, data, page, history, *, download=True, stale=None):
            user, pwd = users[role]
            config = {"RR_TEST_DAV_SERVER": server, "RR_TEST_DAV_CERT": str(der),
                      "RR_TEST_DAV_USER": user, "RR_TEST_DAV_PASSWORD": pwd,
                      "RR_TEST_DAV_ID": fid, "RR_TEST_DAV_PATH": path,
                      "RR_TEST_DAV_DIGEST": hashlib.sha256(data).hexdigest(),
                      "RR_TEST_DAV_ENTRY": str(temp / "entry.json"), "RR_TEST_DESKTOP": str(temp),
                      "RR_TEST_PAGE": str(page), "RR_TEST_HISTORY": str(history),
                      "XDG_DATA_HOME": str(temp / "data"), "XDG_CACHE_HOME": str(temp / "cache")}
            if download:
                config["RR_TEST_DAV_BYTES"] = str(temp / "incoming.pdf")
            if stale:
                config["RR_TEST_DAV_STALE"] = stale
            start = proxy.downloads
            subprocess.run(["cargo", "test", "--locked", "-p", "reader-cloud",
                            "transport_tests::resolves_disposable_nextcloud_file", "--", "--exact", "--ignored"],
                           cwd=ROOT, env={**os.environ, **config}, check=True)
            assert proxy.downloads - start == int(download)
            assert proxy.folder_listings == 0, "Opening a file link enumerated a folder"
            if path and sys.platform.startswith("linux"):
                subprocess.run(["cargo", "test", "--locked", "--bin", "rustreader",
                                "cloud::tests::opens_disposable_nextcloud_book", "--", "--exact", "--ignored"],
                               cwd=ROOT, env={**os.environ, **config}, check=True)

        atlas = ROOT / "tests/fixtures/atlas.pdf"
        subprocess.run(["pdfunite", *([atlas] * 8), temp / "original.pdf"], check=True)
        original = (temp / "original.pdf").read_bytes()
        replacement = (ROOT / "tests/fixtures/references.pdf").read_bytes()
        request("PUT", dav + "/book.pdf", original)
        fid, tag = revision("book.pdf")
        check("owner", fid, "book.pdf", original, 1, 1)
        request("MKCOL", dav + "/Shelf")
        request("MOVE", dav + "/book.pdf", headers={"Destination": origin + dav + "/Shelf/renamed.pdf", "Overwrite": "F"})
        moved_id, moved_tag = revision("Shelf/renamed.pdf")
        assert moved_id == fid
        request("PUT", dav + "/book.pdf", replacement)
        other, _ = revision("book.pdf")
        assert fid != other
        check("owner", fid, "Shelf/renamed.pdf", original, 20, 1, download=tag != moved_tag, stale="book.pdf")
        check("owner", fid, "Shelf/renamed.pdf", original, 20, 1, download=False)
        check("owner", other, "book.pdf", replacement, 1, 2)

        params = urllib.parse.urlencode({"path": "/Shelf/renamed.pdf", "shareType": 0,
                                        "shareWith": guest, "permissions": 1}).encode()
        result = json.loads(request("POST", sharing + "?format=json", params))
        share = result["ocs"]["data"]
        recipient_path = share["file_target"].lstrip("/")
        check("guest", fid, recipient_path, original, 1, 3)
        request("DELETE", sharing + "/" + share["id"] + "?format=json")
        check("guest", fid, "", original, None, None, download=False, stale=recipient_path)
        print(f"Verified grant, move, replacement and revocation. Move kept ETag: {tag == moved_tag}.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--container", required=True)
    run(parser.parse_args().container)
