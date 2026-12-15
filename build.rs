fn main() {
    // Icon and version info for the Windows exe. Nothing to do elsewhere.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/couch-hex.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
    println!("cargo:rerun-if-changed=assets/couch-hex.rc");
    println!("cargo:rerun-if-changed=assets/couch-hex.ico");
    println!("cargo:rerun-if-changed=assets/couch-hex.manifest");
}
