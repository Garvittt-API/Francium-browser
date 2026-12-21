use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=ui/toolbar.html");
    println!("cargo:rerun-if-changed=ui/styles.css");
    println!("cargo:rerun-if-changed=ui/toolbar.js");
    println!("cargo:rerun-if-changed=ui/newtab.html");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo provides CARGO_MANIFEST_DIR"),
    );
    let assets_dir = manifest_dir.join("assets");
    let icon_path = assets_dir.join("icon.ico");
    if !icon_path.is_file() {
        panic!(
            "Windows application icon is missing: {}",
            icon_path.display()
        );
    }

    let icon_path = icon_path
        .to_str()
        .expect("project path must be valid UTF-8 for the resource compiler");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(icon_path)
        .set("FileDescription", "Francium Browser")
        .set("ProductName", "Francium")
        .set("InternalName", "Francium")
        .set("OriginalFilename", "Francium.exe");
    resource
        .compile()
        .expect("compile Francium Windows resources");
}
