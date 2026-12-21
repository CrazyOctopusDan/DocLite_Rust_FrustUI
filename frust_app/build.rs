fn main() {
    println!("cargo:rerun-if-changed=assets/doclite.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/doclite.ico");
    res.set("ProductName", "DocLite");
    res.set("FileDescription", "DocLite");
    res.set("OriginalFilename", "doclite.exe");
    res.compile()
        .expect("failed to embed Windows icon resource (assets/doclite.ico)");
}