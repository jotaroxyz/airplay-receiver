fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("FileDescription", "AirPlay Receiver");
        res.set("ProductName", "AirPlay Receiver");
        res.set("LegalCopyright", "GPL-3.0-or-later");
        res.compile().expect("embed Windows resources");
    }
}
