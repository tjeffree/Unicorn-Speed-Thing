//! Lists everything in `assets/`, so all of it is built into the game without being named one by
//! one, and gives the exe its icon.

use std::path::{Path, PathBuf};
use std::{env, fs};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    println!("cargo::rerun-if-changed={}", dir.display());
    for f in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let p = f.unwrap().path();
        if p.is_dir() { walk(&p, out) } else { out.push(p) }
    }
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets");
    let mut files = Vec::new();
    walk(&root, &mut files);
    let mut list: Vec<(String, PathBuf)> = files
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| ["png", "wav", "ogg", "ttf", "json", "lvl", "song"].iter().any(|k| e == *k)))
        .map(|p| (p.strip_prefix(&root).unwrap().to_str().unwrap().replace('\\', "/"), p))
        .collect();
    list.sort();
    // See `[features]` in Cargo.toml.
    for (feature, folder) in [("CARGO_FEATURE_SKY", "sky/"), ("CARGO_FEATURE_WATER", "water/")] {
        if env::var_os(feature).is_none() {
            list.retain(|f| !f.0.starts_with(folder));
        }
    }
    let mut out = String::from("static FILES: &[(&str, &[u8])] = &[\n");
    for (name, path) in &list {
        out += &format!("    ({name:?}, include_bytes!({:?})),\n", path.to_str().unwrap());
    }
    out += "];\n";
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("assets.rs"), out).unwrap();
    icon();
}

/// Explorer and the taskbar show the icon found inside the exe. `main.rs` loads it by its number.
fn icon() {
    println!("cargo::rerun-if-changed=assets/icon.ico");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() || !Path::new("assets/icon.ico").exists() {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon_with_id("assets/icon.ico", "1")
        .set("FileDescription", "Unicorn Speed Thing")
        .set("ProductName", "Unicorn Speed Thing")
        .compile()
        .expect("could not put the icon into the exe");
}
