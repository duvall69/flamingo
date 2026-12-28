//! Gives the program its icon: `icon.res` is `1 ICON "icon.ico"` (the launcher's) through the Windows SDK's `rc /nologo`.
fn main() {
    println!("cargo:rerun-if-changed=icon.res");
    println!("cargo:rustc-link-arg-bins={}/icon.res", env!("CARGO_MANIFEST_DIR"));
}
