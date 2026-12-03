// Shared by the build scripts of gitti and gitty (`include!`): the Windows resources of the
// executable. Resource 1 is the app icon (Explorer and the taskbar show it, gpui loads it
// for its windows); the version information shows in the file's Properties ▸ Details, and
// code signing (SignPath) checks its product name and version.

/// Writes `<OUT_DIR>/app.rc` (icon `ico` + version information) and links it into the
/// executable. The product is `gitti` for both binaries (one project, one release);
/// `file_name` (`gitti` / `gitty`) and `description` name the file. FileVersion is the
/// crate's own version. ProductVersion is `GITTI_PRODUCT_VERSION` when set — the release
/// workflow sets it to the release's version, so every signed file of a release carries
/// the same one — otherwise the crate's version.
fn embed_windows_resources(ico: &std::path::Path, file_name: &str, description: &str) {
    println!("cargo:rerun-if-env-changed=GITTI_PRODUCT_VERSION");
    let file_version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let product_version = std::env::var("GITTI_PRODUCT_VERSION")
        .ok()
        .map(|v| rc_safe(&v))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| file_version.clone());
    let ico = ico.display().to_string().replace('\\', "/");
    let rc = format!(
        r#"1 ICON "{ico}"
1 VERSIONINFO
FILEVERSION {file_num}
PRODUCTVERSION {product_num}
FILEFLAGSMASK 0x3f
FILEFLAGS 0x0
FILEOS 0x40004
FILETYPE 0x1
FILESUBTYPE 0x0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{file_version}"
      VALUE "InternalName", "{file_name}"
      VALUE "OriginalFilename", "{file_name}.exe"
      VALUE "ProductName", "gitti"
      VALUE "ProductVersion", "{product_version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        file_num = numeric_version(&file_version),
        product_num = numeric_version(&product_version),
    );
    let path = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.rc");
    std::fs::write(&path, rc).unwrap();
    embed_resource::compile(&path, embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}

/// The characters a version may bring into a quoted .rc string (no quotes, no backslashes).
fn rc_safe(version: &str) -> String {
    version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        .collect()
}

/// `1.2.3-beta.4` → `1,2,3,0`: the numeric form of VERSIONINFO (four 16-bit parts; the
/// pre-release / build suffix is dropped, a missing or odd part counts as 0).
fn numeric_version(version: &str) -> String {
    let core = version.split(['-', '+']).next().unwrap_or_default();
    let mut parts: Vec<u16> = core.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    parts.resize(4, 0);
    parts[..4]
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(",")
}
