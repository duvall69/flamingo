//! Lists the programs written by hand that lie in `shaders/fidelity/` (none in the public source: their text comes from the game's own).
use std::{env, fs, path::Path};

fn main() {
    let folder = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("shaders/fidelity");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut found: Vec<(String, String, String)> = fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let hash = name.strip_suffix(".compute.dxil")?.to_owned();
            if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let views = folder.join(format!("{hash}.compute.views"));
            let views = if views.is_file() { format!("include_str!({:?})", views.display().to_string()) } else { "\"\"".into() };
            Some((hash, entry.path().display().to_string(), views))
        })
        .collect();
    found.sort();
    let mut list = String::from("&[");
    for (hash, code, views) in found {
        list.push_str(&format!("(0x{hash}, Written {{ code: include_bytes!({code:?}), views: {views} }}),\n"));
    }
    list.push(']');
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("written.rs"), list).unwrap();
}
