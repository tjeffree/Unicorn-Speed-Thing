//! Everything in `assets/`, built into the exe.
//!
//! Set `UNICORN_ASSETS` to a folder laid out like `assets/` to use its files instead, so a level
//! can be edited and tried without rebuilding.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

fn folder() -> Option<&'static PathBuf> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER.get_or_init(|| std::env::var_os("UNICORN_ASSETS").map(PathBuf::from)).as_ref()
}

/// A file by its path under `assets/`.
pub fn get(name: &str) -> Option<Cow<'static, [u8]>> {
    if let Some(bytes) = folder().and_then(|f| std::fs::read(f.join(name)).ok()) {
        return Some(bytes.into());
    }
    let i = FILES.binary_search_by(|f| f.0.cmp(name)).ok()?;
    Some(FILES[i].1.into())
}

/// The contents of a text file that is known to exist.
pub fn text(name: &str) -> String {
    let bytes = get(name).unwrap_or_else(|| panic!("assets/{name} is missing"));
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Names of the built-in files in a folder, in order.
pub fn names(folder: &str) -> impl Iterator<Item = &'static str> {
    FILES.iter().map(|f| f.0).filter(move |n| n.starts_with(folder))
}
