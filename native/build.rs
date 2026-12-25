//! Gives the program its icon and its name. `assets/icon.ico` holds `assets/icon.svg` in nine sizes.
fn main() {
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("../assets/icon.ico", "1").set("ProductName", "CS2 Demo Viewer").set("FileDescription", "CS2 Demo Viewer");
    if let Err(e) = r.compile() { println!("cargo:warning=built without an icon: {e}"); }
}
