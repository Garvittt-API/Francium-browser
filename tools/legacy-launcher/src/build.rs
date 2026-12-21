use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/build.rs");

    if !env::var("CARGO_CFG_TARGET_OS")
        .as_deref()
        .is_ok_and(|os| os == "windows")
    {
        return;
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is required"));
    let icon_path = out_dir.join("francium.ico");
    let rc_path = out_dir.join("francium.rc");
    let res_path = out_dir.join("francium.res");

    write_icon(&icon_path);

    let icon_for_rc = icon_path.to_string_lossy().replace('\\', "/");
    let resource = format!(
        r#"1 ICON "{icon_for_rc}"
1 VERSIONINFO
FILEVERSION 1,0,0,0
PRODUCTVERSION 1,0,0,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Francium launcher\0"
      VALUE "FileVersion", "1.0.0\0"
      VALUE "InternalName", "Francium\0"
      VALUE "OriginalFilename", "Francium.exe\0"
      VALUE "ProductName", "Francium\0"
      VALUE "ProductVersion", "1.0.0\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );
    fs::write(&rc_path, resource).expect("failed to write Windows resource file");

    let rc = find_resource_compiler()
        .expect("Windows SDK rc.exe was not found. Install the Windows SDK resource compiler.");
    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .unwrap_or_else(|error| panic!("failed to run {}: {error}", rc.display()));

    if !status.success() {
        panic!("Windows resource compiler failed with status {status}");
    }

    println!("cargo:rustc-link-arg={}", res_path.display());
}

fn find_resource_compiler() -> Option<PathBuf> {
    if let Some(path) = env::var_os("WindowsSdkVerBinPath") {
        let root = PathBuf::from(path);
        for arch in ["x64", "x86"] {
            let candidate = root.join(arch).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let mut roots = Vec::new();
    if let Some(path) = env::var_os("WindowsSdkDir") {
        roots.push(PathBuf::from(path).join("bin"));
    }
    if let Some(path) = env::var_os("ProgramFiles(x86)") {
        roots.push(
            PathBuf::from(path)
                .join("Windows Kits")
                .join("10")
                .join("bin"),
        );
    }
    if let Some(path) = env::var_os("ProgramFiles") {
        roots.push(
            PathBuf::from(path)
                .join("Windows Kits")
                .join("10")
                .join("bin"),
        );
    }

    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let mut versions: Vec<PathBuf> = fs::read_dir(&root)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for version in versions {
            for arch in ["x64", "x86"] {
                let candidate = version.join(arch).join("rc.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    None
}

fn write_icon(path: &Path) {
    const SIZE: usize = 32;
    const PIXEL_BYTES: usize = SIZE * SIZE * 4;
    const MASK_ROW_BYTES: usize = ((SIZE + 31) / 32) * 4;
    const MASK_BYTES: usize = MASK_ROW_BYTES * SIZE;
    const IMAGE_BYTES: usize = 40 + PIXEL_BYTES + MASK_BYTES;

    let mut icon = Vec::with_capacity(22 + IMAGE_BYTES);
    icon.extend_from_slice(&0u16.to_le_bytes());
    icon.extend_from_slice(&1u16.to_le_bytes());
    icon.extend_from_slice(&1u16.to_le_bytes());
    icon.push(SIZE as u8);
    icon.push(SIZE as u8);
    icon.push(0);
    icon.push(0);
    icon.extend_from_slice(&1u16.to_le_bytes());
    icon.extend_from_slice(&32u16.to_le_bytes());
    icon.extend_from_slice(&(IMAGE_BYTES as u32).to_le_bytes());
    icon.extend_from_slice(&22u32.to_le_bytes());

    icon.extend_from_slice(&40u32.to_le_bytes());
    icon.extend_from_slice(&(SIZE as i32).to_le_bytes());
    icon.extend_from_slice(&((SIZE * 2) as i32).to_le_bytes());
    icon.extend_from_slice(&1u16.to_le_bytes());
    icon.extend_from_slice(&32u16.to_le_bytes());
    icon.extend_from_slice(&0u32.to_le_bytes());
    icon.extend_from_slice(&((PIXEL_BYTES + MASK_BYTES) as u32).to_le_bytes());
    icon.extend_from_slice(&0i32.to_le_bytes());
    icon.extend_from_slice(&0i32.to_le_bytes());
    icon.extend_from_slice(&0u32.to_le_bytes());
    icon.extend_from_slice(&0u32.to_le_bytes());

    for y in (0..SIZE).rev() {
        for x in 0..SIZE {
            let dx = x as i32 - 15;
            let dy = y as i32 - 15;
            let radius = dx * dx + dy * dy;
            let (blue, green, red, alpha) = if radius <= 190 {
                if (x + y) % 8 < 3 {
                    (208, 206, 49, 255)
                } else {
                    (132, 190, 31, 255)
                }
            } else {
                (0, 0, 0, 0)
            };
            icon.extend_from_slice(&[blue, green, red, alpha]);
        }
    }
    icon.resize(22 + IMAGE_BYTES, 0);
    fs::write(path, icon).expect("failed to write launcher icon");
}
