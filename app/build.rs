fn main() {
    println!("cargo:rerun-if-changed=assets/doclite.ico");

    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/doclite.ico");
        res.set("FileDescription", "Doc Lite");
        res.set("ProductName", "Doc Lite");
        res.set("OriginalFilename", "doclite.exe");
        res.set("FileVersion", "0.4.7.0");
        res.set("ProductVersion", "0.4.7.0");
        res.compile().expect("embed windows resources");
    }
}
