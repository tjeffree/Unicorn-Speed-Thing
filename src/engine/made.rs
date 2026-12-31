//! Small pictures the game makes for itself while it runs, out of the ones it came with. They have a sheet of their own on
//! the graphics card, after all the others.
//!
//! Each has a number that says exactly what it shows, so that the same one is never made twice. It stays for as long as
//! anybody holds on to it, and its place is given away only when there is no other left.

use super::art::{LAYER, Sprite};
use super::gfx::{FINE, SPRITE};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// They are this many pixels square.
pub const SIDE: usize = 32;
const ACROSS: usize = LAYER as usize / SIDE;
/// How many there is room for.
const ROOM: usize = ACROSS * ACROSS;

/// Row by row from the top, with their colours already multiplied by how solid they are.
pub type Pixels = [[u8; 4]; SIDE * SIDE];

/// One of the pictures. It is there for as long as this is.
pub type Made = Arc<Sprite>;

/// A picture that is not on the graphics card yet, and its place there.
pub struct Fresh {
    pub sprite: Sprite,
    pub pixels: Box<Pixels>,
}

/// The corner of a place on the sheet.
type Corner = (u16, u16);

struct Shelf {
    /// Also of what turned out to need no picture.
    known: HashMap<u128, Option<Made>>,
    free: Vec<Corner>,
    fresh: HashMap<Corner, Fresh>,
    /// There was no room, and nobody can have let go of any since.
    full: bool,
}

impl Default for Shelf {
    fn default() -> Self {
        let corner = |n: usize| ((n % ACROSS * SIDE) as u16, (n / ACROSS * SIDE) as u16);
        Self { known: HashMap::new(), free: (0..ROOM).rev().map(corner).collect(), fresh: HashMap::new(), full: false }
    }
}

impl Shelf {
    /// Forgets whatever nobody holds on to.
    fn sweep(&mut self) {
        let Self { known, free, fresh, .. } = self;
        known.retain(|_, m| {
            let Some(m) = m.as_ref() else { return false };
            if Arc::strong_count(m) > 1 {
                return true;
            }
            let corner = (m.uv[0], m.uv[1]);
            fresh.remove(&corner);
            free.push(corner);
            false
        });
    }

    fn place(&mut self) -> Option<Corner> {
        // Looking takes a while, so if it was for nothing, not for every single one.
        if self.free.is_empty() && !self.full {
            self.sweep();
            self.full = self.free.is_empty();
        }
        self.free.pop()
    }
}

#[derive(Default)]
pub struct Making {
    shelf: Mutex<Shelf>,
}

impl Making {
    /// Before each level: somebody may have let go of some pictures since there was no room.
    pub fn begin(&self) {
        self.lock().full = false;
    }

    fn lock(&self) -> MutexGuard<'_, Shelf> {
        // Nothing in here can be left half done, so it is good even if somebody gave up while they had it.
        self.shelf.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The picture with this number, on the sheet after so many others. If it is not there yet, `draw` makes it, or says
    /// that none is needed. In the unlikely case that there is no room, there is none either.
    pub fn get(&self, sheet: usize, number: u128, draw: impl FnOnce() -> Option<Box<Pixels>>) -> Option<Made> {
        let mut shelf = self.lock();
        if let Some(m) = shelf.known.get(&number) {
            return m.clone();
        }
        if shelf.known.len() > ROOM * 8 {
            shelf.sweep();
        }
        // Drawing takes much longer than all of this, so not without knowing that there is room.
        let corner = shelf.place()?;
        let made = draw().map(|pixels| {
            let (x, y) = corner;
            let sprite = Sprite { kind: SPRITE | FINE | (sheet as u32) << 8, uv: [x, y, x + SIDE as u16, y + SIDE as u16], tint: [255; 3] };
            shelf.fresh.insert(corner, Fresh { sprite, pixels });
            Arc::new(sprite)
        });
        if made.is_none() {
            shelf.free.push(corner);
        }
        shelf.known.insert(number, made.clone());
        made
    }

    /// What has been made since this was last asked, for the graphics card.
    pub fn take_new(&self) -> Vec<Fresh> {
        std::mem::take(&mut self.lock().fresh).into_values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(n: u128) -> Option<Box<Pixels>> {
        Some(Box::new([[n as u8; 4]; SIDE * SIDE]))
    }

    #[test]
    fn the_same_picture_is_made_once() {
        let m = Making::default();
        let a = m.get(3, 7, || plain(7)).unwrap();
        let b = m.get(3, 7, || panic!("it is there already")).unwrap();
        assert_eq!((a.clone(), a.kind >> 8 & 0xff), (b, 3));
        assert!(m.get(3, 8, || None).is_none());
        assert!(m.get(3, 8, || panic!("it is known that there is none")).is_none());
        assert_ne!(m.get(3, 9, || plain(9)).unwrap(), a);
        let new = m.take_new();
        assert_eq!(new.len(), 2);
        assert!(new.iter().any(|f| f.sprite == *a && f.pixels[0] == [7; 4]));
        assert!(m.take_new().is_empty(), "they are only handed over once");
    }

    /// However many are made, those that somebody still shows keep their places to themselves.
    #[test]
    fn there_is_always_room_and_nothing_in_use_is_painted_over() {
        let m = Making::default();
        let kept: Vec<_> = (0..500).map(|n| m.get(1, n, || plain(n)).unwrap()).collect();
        let mut places = std::collections::HashSet::new();
        assert!(kept.iter().all(|k| places.insert(k.uv)));
        m.take_new();
        for n in 1000..1000 + ROOM as u128 * 3 {
            let one = m.get(1, n, || plain(n)).unwrap_or_else(|| panic!("no room for number {n}"));
            assert!(!places.contains(&one.uv), "number {n} is on top of one in use");
        }
        for (n, k) in kept.iter().enumerate() {
            assert_eq!(m.get(1, n as u128, || panic!("number {n} is gone")).unwrap(), *k);
        }
    }

    #[test]
    fn with_everything_in_use_there_is_none_and_nothing_is_drawn_for_nothing() {
        let m = Making::default();
        let mut all: Vec<_> = (0..ROOM as u128).map(|n| m.get(1, n, || plain(n)).unwrap()).collect();
        let more = ROOM as u128..ROOM as u128 + 1000;
        assert!(more.clone().all(|n| m.get(1, n, || panic!("there is no room for it")).is_none()));
        all.truncate(100);
        m.begin();
        assert!(more.clone().all(|n| m.get(1, n, || plain(n)).is_some()), "there is room again for the next level");
    }
}
