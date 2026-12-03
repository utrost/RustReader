#[cfg(windows)]
fn windows_resources() {
    use std::{env, fs, path::PathBuf, process::Command};
    println!("cargo:rerun-if-changed=packaging/windows.rc");
    println!("cargo:rerun-if-changed=packaging/icons/rustreader.ico");
    let sdk = find_msvc_tools::find_windows_sdk(&env::var("CARGO_CFG_TARGET_ARCH").unwrap())
        .expect("Windows SDK required for the packaged reader");
    let compiler = sdk
        .path()
        .map(|dir| dir.join("rc.exe"))
        .find(|path| path.is_file())
        .expect("Windows SDK resource compiler");
    let directory = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = env!("CARGO_PKG_VERSION");
    let numbers = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
        "0",
    ]
    .join(",");
    let resource = directory.join("rustreader.res");
    let source = directory.join("rustreader.rc");
    let template = fs::read_to_string("packaging/windows.rc").unwrap();
    fs::write(
        &source,
        template
            .replace("RR_FILE_VERSION", &numbers)
            .replace("RR_VERSION_STRING", &format!("\"{version}\"")),
    )
    .unwrap();
    let status = Command::new(compiler)
        .args(["/nologo", "/fo"])
        .arg(&resource)
        .arg(source)
        .status()
        .expect("run rc.exe");
    assert!(
        status.success(),
        "compile reader icon and version information"
    );
    println!("cargo:rustc-link-arg-bin=rustreader={}", resource.display());
}

fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        windows_resources();
    }
    println!("cargo:rerun-if-changed=packaging/macos-open.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("packaging/macos-open.m")
            .flag("-fobjc-arc")
            .compile("rustreader_open_documents");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
