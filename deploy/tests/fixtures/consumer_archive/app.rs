//! Consumer app calling a native greeting library.

#![expect(
    unsafe_code,
    reason = "the fixture exists to call across the C FFI boundary"
)]

extern crate alloc;

use alloc::ffi::CString;
use core::ffi::{CStr, c_char, c_void};
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::{env, fs, process};

unsafe extern "C" {
    fn consumer_greet_create(name: *const c_char) -> *mut c_void;
    fn consumer_greet_message(state: *const c_void) -> *const c_char;
    fn consumer_greet_destroy(state: *mut c_void);
}

fn banner_path() -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(|error| format!("cannot locate exe: {error}"))?;
    exe.parent()
        .map(|dir| dir.join("resources").join("banner.txt"))
        .ok_or_else(|| "exe has no parent directory".to_owned())
}

fn run() -> i32 {
    let banner = match banner_path() {
        Ok(path) => path,
        Err(error) => {
            writeln!(io::stderr(), "consumer_app: {error}").unwrap_or_default();
            return 1;
        }
    };
    let text = match fs::read_to_string(&banner) {
        Ok(text) => text,
        Err(error) => {
            writeln!(
                io::stderr(),
                "consumer_app: cannot read {}: {error}",
                banner.display()
            )
            .unwrap_or_default();
            return 1;
        }
    };
    let name = match CString::new("consumer") {
        Ok(name) => name,
        Err(error) => {
            writeln!(io::stderr(), "consumer_app: cannot encode name: {error}").unwrap_or_default();
            return 1;
        }
    };
    // SAFETY: name is a valid NUL-terminated C string that outlives the call.
    let state = unsafe { consumer_greet_create(name.as_ptr()) };
    if state.is_null() {
        writeln!(io::stderr(), "consumer_app: native create failed").unwrap_or_default();
        return 1;
    }
    // SAFETY: state is the non-null handle from create.
    let raw_message = unsafe { consumer_greet_message(state) };
    // SAFETY: message is the valid NUL-terminated C string the library returns for state.
    let message = unsafe { CStr::from_ptr(raw_message) }
        .to_string_lossy()
        .into_owned();
    // SAFETY: state came from create and is destroyed once, after the last use.
    unsafe {
        consumer_greet_destroy(state);
    }
    for line in text.lines() {
        writeln!(io::stdout(), "consumer_app resource: {line}").unwrap_or_default();
    }
    writeln!(io::stdout(), "consumer_app native: {message}").unwrap_or_default();
    0
}

fn main() {
    process::exit(run());
}
