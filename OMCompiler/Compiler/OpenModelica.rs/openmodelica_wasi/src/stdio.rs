//! C's `stdout`/`stderr` FILEs. omc writes through these rather than Rust's
//! handles, like the C runtime: external C code prints into the same buffers,
//! and an embedder that `freopen`s them (OMEdit) only redirects C's streams.

use libc::FILE;

#[cfg(windows)]
unsafe extern "C" {
    fn __acrt_iob_func(index: u32) -> *mut FILE;
}
#[cfg(windows)]
unsafe fn stream(fd: u32) -> *mut FILE {
    unsafe { __acrt_iob_func(fd) }
}

// C code may assign these, hence `static mut`, read anew on every use.
#[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
unsafe extern "C" {
    static mut __stdoutp: *mut FILE;
    static mut __stderrp: *mut FILE;
}
#[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
unsafe fn stream(fd: u32) -> *mut FILE {
    unsafe { if fd == 1 { __stdoutp } else { __stderrp } }
}

#[cfg(not(any(windows, target_vendor = "apple", target_os = "freebsd")))]
unsafe extern "C" {
    static mut stdout: *mut FILE;
    static mut stderr: *mut FILE;
}
#[cfg(not(any(windows, target_vendor = "apple", target_os = "freebsd")))]
unsafe fn stream(fd: u32) -> *mut FILE {
    unsafe { if fd == 1 { stdout } else { stderr } }
}

/// `fwrite` to C's `stdout` (`fd` 1) or `stderr` (2); false if it fell short.
pub fn write(fd: u32, bytes: &[u8]) -> bool {
    #[cfg(windows)]
    if let Some(console) = console(fd) {
        return write_console(fd, console, bytes);
    }
    bytes.is_empty() || unsafe { libc::fwrite(bytes.as_ptr().cast(), 1, bytes.len(), stream(fd)) } == bytes.len()
}

#[cfg(windows)]
unsafe extern "system" {
    fn GetConsoleMode(handle: *mut std::ffi::c_void, mode: *mut u32) -> i32;
    fn WriteConsoleW(
        handle: *mut std::ffi::c_void,
        buffer: *const u16,
        len: u32,
        written: *mut u32,
        reserved: *const std::ffi::c_void,
    ) -> i32;
}

/// The handle of the console that the stream writes to, if it is a console.
#[cfg(windows)]
fn console(fd: u32) -> Option<std::os::windows::io::RawHandle> {
    let n = unsafe { libc::fileno(stream(fd)) };
    if n < 0 || unsafe { libc::isatty(n) } == 0 {
        return None;
    }
    let mut mode = 0;
    os_handle(fd).filter(|&h| unsafe { GetConsoleMode(h, &mut mode) } != 0)
}

/// A console shows bytes in its own code page, thus write UTF-16.
#[cfg(windows)]
fn write_console(fd: u32, console: std::os::windows::io::RawHandle, bytes: &[u8]) -> bool {
    let text: Vec<u16> = String::from_utf8_lossy(bytes).encode_utf16().collect();
    let mut rest = &text[..];
    unsafe { libc::fflush(stream(fd)) };
    while !rest.is_empty() {
        let mut written = 0;
        let len = rest.len().min(8192) as u32;
        let ok = unsafe { WriteConsoleW(console, rest.as_ptr(), len, &mut written, std::ptr::null()) };
        if ok == 0 || written == 0 {
            return false;
        }
        rest = &rest[written as usize..];
    }
    true
}

/// The OS handle C's `stdout` (`fd` 1) or `stderr` (2) writes to; `None` when
/// the stream has none, as in a GUI application without a console.
#[cfg(windows)]
pub fn os_handle(fd: u32) -> Option<std::os::windows::io::RawHandle> {
    let n = unsafe { libc::fileno(stream(fd)) };
    let h = if n < 0 { -1 } else { unsafe { libc::get_osfhandle(n) } };
    (h != -1 && h != -2).then_some(h as std::os::windows::io::RawHandle)
}

/// `fflush(NULL)`.
pub fn flush() {
    unsafe { libc::fflush(std::ptr::null_mut()) };
}

/// Flush C's `stdout` and `stderr` only.
pub fn flush_std() {
    unsafe {
        libc::fflush(stream(1));
        libc::fflush(stream(2));
    }
}
