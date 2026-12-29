//! Text on the clipboard, for passing things on to other people and other programs.

/// The real clipboard, or one that only we can see, for tests and for pictures: whoever sits at this machine may have
/// something on theirs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clipboard {
    System,
    Pretend(String),
}

impl Default for Clipboard {
    fn default() -> Self {
        Self::Pretend(String::new())
    }
}

impl Clipboard {
    /// The text on it, if there is any.
    pub fn get(&self) -> Option<String> {
        match self {
            Self::System => system::get(),
            Self::Pretend(text) => Some(text.clone()),
        }
        .filter(|t| !t.is_empty())
    }

    /// Puts text on it in place of whatever was there, and says whether that worked.
    pub fn set(&mut self, text: &str) -> bool {
        match self {
            Self::System => system::set(text),
            Self::Pretend(old) => {
                text.clone_into(old);
                true
            }
        }
    }
}

/// Nothing longer than this many bytes is read. What we have use for is a few thousand.
#[cfg(any(windows, test))]
const MOST: usize = 4 << 20;

/// How many whole UTF-16 units to look at in a block of memory of so many bytes.
#[cfg(any(windows, test))]
fn units_in(bytes: usize) -> usize {
    bytes.min(MOST) / 2
}

/// Text up to the zero it should end in, or all of it if it does not.
#[cfg(any(windows, test))]
fn up_to_zero(units: &[u16]) -> String {
    let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

#[cfg(windows)]
mod system {
    use super::{units_in, up_to_zero};
    use core::ffi::c_void;
    use std::ptr::null_mut;
    use std::time::Duration;

    /// Text in UTF-16. Windows makes it out of any other kind of text itself.
    const CF_UNICODETEXT: u32 = 13;
    /// The clipboard wants memory that can be moved about.
    const GMEM_MOVEABLE: u32 = 2;
    /// Only one program at a time can have the clipboard open, and none of them for long.
    const TRIES: u32 = 6;
    const PAUSE: Duration = Duration::from_millis(5);

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn SetClipboardData(format: u32, memory: *mut c_void) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalFree(memory: *mut c_void) -> *mut c_void;
        fn GlobalLock(memory: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(memory: *mut c_void) -> i32;
        fn GlobalSize(memory: *mut c_void) -> usize;
    }

    /// The clipboard while it is open. No other program can use it until this is dropped.
    struct Opened;

    impl Opened {
        fn new() -> Option<Self> {
            for n in 0..TRIES {
                if n > 0 {
                    std::thread::sleep(PAUSE);
                }
                // SAFETY: no window has to own it, so there is no pointer to go wrong.
                if unsafe { OpenClipboard(null_mut()) } != 0 {
                    return Some(Self);
                }
            }
            log::warn!("another program is holding on to the clipboard");
            None
        }
    }

    impl Drop for Opened {
        fn drop(&mut self) {
            // SAFETY: there is only an `Opened` if this thread opened it, and it closes it once.
            unsafe { CloseClipboard() };
        }
    }

    pub fn get() -> Option<String> {
        let _open = Opened::new()?;
        // SAFETY: the clipboard is open. What comes back belongs to it and is good until it is closed, which is when
        // `_open` goes, at the end of this function. If there is no text on it that is null.
        let memory = unsafe { GetClipboardData(CF_UNICODETEXT) };
        if memory.is_null() {
            return None;
        }
        // SAFETY: `memory` is a block that belongs to the clipboard, as above.
        let at = unsafe { GlobalLock(memory) };
        if at.is_null() {
            return None;
        }
        // SAFETY: the block is locked, so `at` stays where it is until it is unlocked below. It is as long as Windows says,
        // whatever the program that made it claims, and no more than that is read. Such blocks begin at a multiple
        // of 8, all of their bytes can be read, and any two of them are a number. `up_to_zero` copies what it needs.
        let text = up_to_zero(unsafe { std::slice::from_raw_parts(at as *const u16, units_in(GlobalSize(memory))) });
        // SAFETY: undoes the lock above, and nothing points into the block any more.
        unsafe { GlobalUnlock(memory) };
        Some(text)
    }

    pub fn set(text: &str) -> bool {
        let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
        // SAFETY: takes no pointers. It is null if there is no room.
        let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) };
        if memory.is_null() {
            return false;
        }
        if fill(memory, &units) && hand_over(memory) {
            return true;
        }
        // SAFETY: the clipboard did not take it, so it is still ours, and nobody uses it after this.
        unsafe { GlobalFree(memory) };
        false
    }

    /// Copies text into a block made for it.
    fn fill(memory: *mut c_void, units: &[u16]) -> bool {
        // SAFETY: `memory` is a block that `set` has just been given, and nobody else knows of it.
        let to = unsafe { GlobalLock(memory) };
        if to.is_null() {
            return false;
        }
        // SAFETY: the block is locked and has room for exactly this many units. It is new, so it is no part of `units`.
        // Then the lock is undone.
        unsafe {
            std::ptr::copy_nonoverlapping(units.as_ptr(), to as *mut u16, units.len());
            GlobalUnlock(memory);
        }
        true
    }

    /// Gives a block of text to the clipboard. If that works it is no longer ours to free.
    fn hand_over(memory: *mut c_void) -> bool {
        let Some(_open) = Opened::new() else { return false };
        // SAFETY: the clipboard is open, and `memory` is an unlocked block of the kind it asks for, with text that ends in
        // a zero. On success the block belongs to Windows and is not touched again.
        unsafe { EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, memory).is_null() }
    }
}

#[cfg(not(windows))]
mod system {
    pub fn get() -> Option<String> {
        log::warn!("the clipboard only works on Windows");
        None
    }

    pub fn set(_: &str) -> bool {
        log::warn!("the clipboard only works on Windows");
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing here may touch the real one: somebody may be using it.
    #[test]
    fn a_pretend_clipboard_keeps_what_it_is_given() {
        let mut c = Clipboard::default();
        assert_eq!(c, Clipboard::Pretend(String::new()));
        assert_eq!(c.get(), None, "nothing on it");
        assert!(c.set("a level\nor two"));
        assert_eq!(c.get().as_deref(), Some("a level\nor two"));
        assert!(c.set("é 🦄"));
        assert_eq!(c.get().as_deref(), Some("é 🦄"));
        assert!(c.set(""));
        assert_eq!(c.get(), None);
    }

    #[test]
    fn text_stops_at_the_first_zero_or_at_the_end() {
        let units = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        assert_eq!(up_to_zero(&units("é 🦄\0left over")), "é 🦄");
        assert_eq!(up_to_zero(&units("no end")), "no end");
        assert_eq!(up_to_zero(&[]), "");
        // Half of a pair is no letter.
        assert_eq!(up_to_zero(&[0x61, 0xd83e]), "a\u{fffd}");
    }

    #[test]
    fn no_more_is_read_than_there_is_or_than_is_sensible() {
        assert_eq!([0, 1, 2, 7, 8].map(units_in), [0, 0, 1, 3, 4]);
        assert_eq!(units_in(usize::MAX), MOST / 2);
    }
}
