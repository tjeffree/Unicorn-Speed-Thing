//! The game around the levels: story, menus, records and drawing.

pub mod adventures;
pub mod aloft;
pub mod app;
pub mod biome;
pub mod blocks;
pub mod build;
pub mod carnival;
pub mod clip;
pub mod crowd;
pub mod cushion;
pub mod gifts;
pub mod hud;
pub mod joins;
pub mod lakeside;
pub mod lively;
pub mod map;
pub mod menu;
pub mod nightsky;
pub mod outro;
pub mod pages;
pub mod photo;
pub mod play;
pub mod review;
pub mod save;
pub mod story;
pub mod tail;
pub mod tent;
pub mod trace;
pub mod update;
pub mod view;
pub mod water;

use crate::engine::assets;
use crate::sim::level::{Level, id_of};
use std::sync::Arc;

fn read(folder: &str) -> Result<Vec<Arc<Level>>, String> {
    let files = assets::names(folder).filter(|n| n.ends_with(".lvl"));
    files.map(|n| Level::parse(id_of(n), &assets::text(n)).map(Arc::new)).collect()
}

/// Every level of the story, in order.
pub fn levels() -> Result<Vec<Arc<Level>>, String> {
    read("levels/")
}

/// Every course of the carnival, in order.
pub fn courses() -> Result<Vec<Arc<Level>>, String> {
    read("courses/")
}

/// Every level there is, for tests that go through them all.
#[cfg(test)]
pub(crate) fn every_level() -> Vec<Arc<Level>> {
    [levels(), courses(), stars()].into_iter().flat_map(Result::unwrap).collect()
}

/// Whether the night sky is in this build: see `[features]` in `Cargo.toml`. Without it there are no levels of it, so its page
/// never opens, and the level builder neither has its parts and places nor takes a level that has any.
pub const HAS_SKY: bool = cfg!(feature = "sky");

/// Whether the chapter on water is in this build. Without it there are no levels of it, and its page never opens.
pub const HAS_WATER: bool = cfg!(feature = "water");

/// Every level of the chapter on water, in order. None if it is not in this build.
pub fn lakes() -> Result<Vec<Arc<Level>>, String> {
    read("water/")
}

/// Every level of the night sky, in order. None if it is not in this build.
pub fn stars() -> Result<Vec<Arc<Level>>, String> {
    read("sky/")
}
