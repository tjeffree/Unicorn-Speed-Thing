//! The real clipboard code, on a clipboard of its own. Each window station in Windows has one, and this process moves to
//! a new station first, so whatever the user has copied is never seen or touched. It has to be a file by itself, for the
//! whole process moves.
#![cfg(windows)]

use std::ffi::c_void;
use unicorn::engine::clipboard::Clipboard;

type Handle = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowStationW(name: *const u16, flags: u32, access: u32, security: *const c_void) -> Handle;
    fn SetProcessWindowStation(station: Handle) -> i32;
    fn GetProcessWindowStation() -> Handle;
    fn GetUserObjectInformationW(object: Handle, what: i32, to: *mut u16, bytes: u32, needed: *mut u32) -> i32;
}

const NAME: i32 = 2;

const ALL_ACCESS: u32 = 0x37F;

/// Whether this process is now anywhere but where the user is, which is the station called WinSta0.
fn move_away() -> bool {
    let mut name = [0u16; 128];
    // SAFETY: the station's name and what is about it may be null, and the name that is asked for has room for the bytes it
    // is said to have.
    let known = unsafe {
        let new = CreateWindowStationW(std::ptr::null(), 0, ALL_ACCESS, std::ptr::null());
        !new.is_null()
            && SetProcessWindowStation(new) != 0
            && GetUserObjectInformationW(GetProcessWindowStation(), NAME, name.as_mut_ptr(), 256, std::ptr::null_mut()) != 0
    };
    let name = String::from_utf16_lossy(&name);
    known && !name.trim_end_matches('\0').eq_ignore_ascii_case("WinSta0")
}

#[test]
fn what_is_copied_can_be_pasted() {
    if !move_away() {
        // Better not tested than tried on somebody's own clipboard.
        println!("there is no station to be had here, so nothing was tried");
        return;
    }
    // There may be something on it from the last time, for Windows keeps the station.
    let mut c = Clipboard::System;
    let long = "UST".to_string() + &"aB3".repeat(60_000);
    for text in ["UST0123abcXYZ", "Žluťoučký kůň 馬 🦄\r\nsecond line", &long] {
        assert!(c.set(text), "it could not be copied");
        assert_eq!(c.get().as_deref(), Some(text));
    }
    println!("copied and pasted on a clipboard of its own");
}
