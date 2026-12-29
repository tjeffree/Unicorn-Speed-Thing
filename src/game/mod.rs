//! The game around the levels: story, menus, records and drawing.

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
pub mod map;
pub mod menu;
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
pub mod view;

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
