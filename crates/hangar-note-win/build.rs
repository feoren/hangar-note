//! Embeds the application manifest into the binary.
//!
//! Per-Monitor DPI v2 comes from the manifest rather than from `SetProcessDpiAwarenessContext`
//! alone, as Microsoft recommends: the manifest applies before the first instruction runs, so no
//! window, DLL or system dialog can be created with the wrong awareness, and a second call that
//! fails is not possible. The MSVC linker embeds it itself (`/MANIFEST:EMBED`), so no resource
//! compiler and no build dependency is needed. Other toolchains get no manifest; the binary then
//! sets the awareness at runtime (`win::system::ensure_per_monitor_v2`).

fn main() {
    println!("cargo:rerun-if-changed=hangar-note-win.manifest");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" || env != "msvc" {
        return;
    }
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let manifest = std::path::Path::new(&dir).join("hangar-note-win.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifest.display()
    );
}
