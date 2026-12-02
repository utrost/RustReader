//! Finder can send document-open events before egui creates its first window.
use eframe::egui;
use std::ffi::{c_char, CStr, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

pub fn listen() {
    extern "C" {
        fn rustreader_listen_for_documents();
    }
    // Called on the main thread before AppKit enters its event loop.
    unsafe { rustreader_listen_for_documents() };
}

pub fn attach(ctx: &egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
}

#[no_mangle]
extern "C" fn rustreader_open_file(path: *const c_char) {
    // The Objective-C caller lends the file URL's NUL-terminated filesystem
    // representation for the duration of this call.
    let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
    FILES.lock().unwrap().push(OsStr::from_bytes(bytes).into());
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

pub fn pending() -> Vec<PathBuf> {
    std::mem::take(&mut *FILES.lock().unwrap())
}
