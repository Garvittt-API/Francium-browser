use std::fs;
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
    fs::create_dir_all(&assets_dir).expect("create assets directory");
    if !icon_path.is_file() {
        fs::write(&icon_path, generate_icon()).expect("write assets/icon.ico");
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

fn generate_icon() -> Vec<u8> {
    let images = [icon_image(32), icon_image(256)];
    let header_size = 6 + images.len() * 16;
    let mut output = Vec::new();
    output.extend_from_slice(&0u16.to_le_bytes());
    output.extend_from_slice(&1u16.to_le_bytes());
    output.extend_from_slice(&(images.len() as u16).to_le_bytes());

    let mut offset = header_size as u32;
    for (index, image) in images.iter().enumerate() {
        let size = if index == 0 { 32 } else { 256 };
        output.push(if size == 256 { 0 } else { size as u8 });
        output.push(if size == 256 { 0 } else { size as u8 });
        output.push(0);
        output.push(0);
        output.extend_from_slice(&1u16.to_le_bytes());
        output.extend_from_slice(&32u16.to_le_bytes());
        output.extend_from_slice(&(image.len() as u32).to_le_bytes());
        output.extend_from_slice(&offset.to_le_bytes());
        offset += image.len() as u32;
    }
    for image in images {
        output.extend_from_slice(&image);
    }
    output
}

fn icon_image(size: usize) -> Vec<u8> {
    let pixel_bytes = size * size * 4;
    let mask_row_bytes = ((size + 31) / 32) * 4;
    let mask_bytes = mask_row_bytes * size;
    let mut image = Vec::with_capacity(40 + pixel_bytes + mask_bytes);
    image.extend_from_slice(&40u32.to_le_bytes());
    image.extend_from_slice(&(size as i32).to_le_bytes());
    image.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    image.extend_from_slice(&1u16.to_le_bytes());
    image.extend_from_slice(&32u16.to_le_bytes());
    image.extend_from_slice(&0u32.to_le_bytes());
    image.extend_from_slice(&((pixel_bytes + mask_bytes) as u32).to_le_bytes());
    image.extend_from_slice(&0i32.to_le_bytes());
    image.extend_from_slice(&0i32.to_le_bytes());
    image.extend_from_slice(&0u32.to_le_bytes());
    image.extend_from_slice(&0u32.to_le_bytes());

    let scale = size / 32;
    for y in (0..size).rev() {
        for x in 0..size {
            let margin = 4 * scale;
            let stem = (8 * scale..13 * scale).contains(&x) && (5 * scale..27 * scale).contains(&y);
            let top = (8 * scale..24 * scale).contains(&x) && (5 * scale..10 * scale).contains(&y);
            let middle =
                (8 * scale..21 * scale).contains(&x) && (14 * scale..19 * scale).contains(&y);
            let inside =
                (margin..size - margin).contains(&x) && (margin..size - margin).contains(&y);
            let (blue, green, red) = if stem || top || middle {
                (72, 218, 255)
            } else if inside {
                (43, 38, 29)
            } else {
                (26, 19, 13)
            };
            image.extend_from_slice(&[blue, green, red, 255]);
        }
    }
    image.resize(40 + pixel_bytes + mask_bytes, 0);
    image
}
