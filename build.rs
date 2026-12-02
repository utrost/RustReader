fn main() {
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
