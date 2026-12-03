//! Embeds the Windows resources into the executable: the app icon (`assets/icon/gitti.ico`)
//! as resource 1 and the version information (`win_resource.rs`).
//! On every platform it warns when the icon SVGs changed without rerunning `cargo xtask icons`,
//! and records the git commit the binary is built from (`build_info.rs`).

use std::path::PathBuf;

include!("icon_hash.rs");
include!("build_info.rs");
include!("win_resource.rs");

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    emit_build_info(&manifest_dir);
    let ico = manifest_dir.join("../../assets/icon/gitti.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    warn_if_icons_stale(&manifest_dir.join("../../assets/icon"));
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    embed_windows_resources(&ico, "gitti", "gitti - git GUI");
}
