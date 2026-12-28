//! Icon and version of the Windows program.

fn main() {
    println!("cargo:rerun-if-changed=../../Assets/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../../Assets/app.ico").set("ProductName", "FlairX Mod Manager");
    r.set("FileDescription", "FlairX Mod Manager Launcher");
    if let Err(e) = r.compile() {
        println!("cargo:warning=no icon: {e}");
    }
}
