//! Gives the program its icon, version details and DPI awareness.

fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon("icon.ico")
        .set_manifest_file("app.manifest")
        .set("ProductName", "LoopWin")
        .set("FileDescription", "LoopWin")
        .compile()
        .expect("could not embed the icon and manifest");
}
