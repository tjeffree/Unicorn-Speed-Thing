//! Files from the web, by way of Windows' own WinHTTP, so that there is no library for it in the game. Only over HTTPS.

/// Waits for a file from a web server and returns all of it, if it is no more than `most` bytes. `heard` is told how many
/// have come so far.
pub fn get(host: &str, path: &str, most: usize, heard: &mut dyn FnMut(usize)) -> Result<Vec<u8>, String> {
    system::get(host, path, most, heard)
}

/// Opens a page in the player's browser. It has to be one that is written down in the game: nothing that came from
/// somewhere else may be opened.
pub fn browse(page: &'static str) {
    // It can take a moment, and nobody has to wait for it.
    let thread = std::thread::Builder::new().name("browse".into());
    if let Err(e) = thread.spawn(move || system::browse(page)) {
        log::warn!("could not open {page}: {e}");
    }
}

#[cfg(windows)]
mod system {
    use core::ffi::c_void;
    use std::ptr::{null, null_mut};

    /// GitHub answers nobody who does not say who they are. It says nothing about the player.
    const WHO: &str = "Unicorn-Speed-Thing";
    /// Whatever proxy Windows is set to use.
    const AUTOMATIC_PROXY: u32 = 4;
    const HTTPS: u16 = 443;
    const SECURE: u32 = 0x0080_0000;
    /// The status, as a number.
    const STATUS: u32 = 19 | 0x2000_0000;
    /// Milliseconds for each step of it, and not for all of it together.
    const PATIENCE: i32 = 15_000;
    const SHOW: i32 = 1;
    const APARTMENT: u32 = 2;

    #[link(name = "winhttp", kind = "raw-dylib")]
    unsafe extern "system" {
        fn WinHttpOpen(who: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> *mut c_void;
        fn WinHttpSetTimeouts(handle: *mut c_void, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
        fn WinHttpConnect(session: *mut c_void, host: *const u16, port: u16, reserved: u32) -> *mut c_void;
        fn WinHttpOpenRequest(connection: *mut c_void, verb: *const u16, path: *const u16, version: *const u16, referrer: *const u16, accept: *const *const u16, flags: u32) -> *mut c_void;
        fn WinHttpSendRequest(request: *mut c_void, headers: *const u16, headers_long: u32, body: *const c_void, body_long: u32, total: u32, context: usize) -> i32;
        fn WinHttpReceiveResponse(request: *mut c_void, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(request: *mut c_void, what: u32, name: *const u16, to: *mut c_void, long: *mut u32, index: *mut u32) -> i32;
        fn WinHttpReadData(request: *mut c_void, to: *mut c_void, room: u32, read: *mut u32) -> i32;
        fn WinHttpCloseHandle(handle: *mut c_void) -> i32;
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(owner: *mut c_void, verb: *const u16, file: *const u16, arguments: *const u16, folder: *const u16, show: i32) -> *mut c_void;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, how: u32) -> i32;
        fn CoUninitialize();
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn wrong(what: &str) -> String {
        format!("{what}: error {}", std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
    }

    /// Something of WinHTTP's that has to be closed.
    struct Handle(*mut c_void);

    impl Handle {
        fn new(h: *mut c_void, what: &str) -> Result<Self, String> {
            if h.is_null() { Err(wrong(what)) } else { Ok(Self(h)) }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: it came from WinHTTP, is not null, and is closed only here.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    pub fn get(host: &str, path: &str, most: usize, heard: &mut dyn FnMut(usize)) -> Result<Vec<u8>, String> {
        let (who, host, verb, path) = (wide(WHO), wide(host), wide("GET"), wide(path));
        // The handles go in the opposite order to the one they are made in, as WinHTTP wants it.
        // SAFETY: in all of these the text ends in a zero and outlives the call, which copies it. Null stands for the usual
        // in every place that has it. Each handle is good, or we would have left, and stays open to the end of this function.
        let session = Handle::new(unsafe { WinHttpOpen(who.as_ptr(), AUTOMATIC_PROXY, null(), null(), 0) }, "no web")?;
        // SAFETY: as above.
        if unsafe { WinHttpSetTimeouts(session.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE) } == 0 {
            return Err(wrong("no patience"));
        }
        // SAFETY: as above.
        let connection = Handle::new(unsafe { WinHttpConnect(session.0, host.as_ptr(), HTTPS, 0) }, "no server")?;
        // SAFETY: as above.
        let request = unsafe { WinHttpOpenRequest(connection.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), SECURE) };
        let request = Handle::new(request, "no request")?;
        // SAFETY: as above, and there are no headers and no body to go with it. It follows where it is sent on to, but never
        // from HTTPS to HTTP, and fails if the certificate is not in order.
        if unsafe { WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 } {
            return Err(wrong("no answer"));
        }
        let (mut status, mut long) = (0u32, size_of::<u32>() as u32);
        // SAFETY: asked for as a number, the status is 4 bytes, and `status` has room for that, as `long` says.
        if unsafe { WinHttpQueryHeaders(request.0, STATUS, null(), (&raw mut status).cast(), &mut long, null_mut()) } == 0 {
            return Err(wrong("no status"));
        }
        if status != 200 {
            return Err(format!("the server says {status}"));
        }
        let mut all = Vec::new();
        let mut part = vec![0u8; 64 << 10];
        loop {
            let mut read = 0u32;
            // SAFETY: `part` has room for as many bytes as it is said to have, and `read` is how many were put there.
            if unsafe { WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut read) } == 0 {
                return Err(wrong("it broke off"));
            }
            if read == 0 {
                return Ok(all);
            }
            all.extend_from_slice(&part[..read as usize]);
            if all.len() > most {
                return Err(format!("it is more than {most} bytes"));
            }
            heard(all.len());
        }
    }

    pub fn browse(page: &str) {
        let (verb, file) = (wide("open"), wide(page));
        // SAFETY: both strings end in a zero and outlive the call, and null stands for the usual. Some browsers are opened
        // through COM, which this thread sets up for itself and puts away again if that worked.
        let opened = unsafe {
            let com = CoInitializeEx(null_mut(), APARTMENT);
            let opened = ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), null(), null(), SHOW);
            if com >= 0 {
                CoUninitialize();
            }
            opened as usize
        };
        // It is a number and not a pointer, and more than 32 if all is well.
        if opened <= 32 {
            log::warn!("could not open {page}: error {opened}");
        }
    }
}

#[cfg(not(windows))]
mod system {
    pub fn get(_: &str, _: &str, _: usize, _: &mut dyn FnMut(usize)) -> Result<Vec<u8>, String> {
        Err("this only works on Windows".into())
    }

    pub fn browse(page: &str) {
        log::warn!("open {page} yourself: this only works on Windows");
    }
}
