use crate::keyboard::{discard_typed, is_keyboard};
use std::io;

#[test]
fn a_pipe_is_no_keyboard() {
    let (reader, _writer) = io::pipe().expect("pipe");
    assert!(!is_keyboard(&reader));
    let _refused = discard_typed(&reader).expect_err("a pipe holds no typed keys");
}

#[cfg(unix)]
#[test]
fn typed_keys_are_dropped_and_later_ones_are_read() {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io::{Read as _, Write as _};
    use std::os::unix::ffi::OsStrExt as _;

    let (terminal, name) = crate::tty::open_pty().expect("pty");
    let mut keys = File::options()
        .read(true)
        .write(true)
        .open(OsStr::from_bytes(name.to_bytes()))
        .expect("terminal");
    assert!(is_keyboard(&keys));
    let mut typing = File::from(terminal);
    let mut echo = [0u8; 7];
    typing.write_all(b"early\n").expect("type");
    typing.read_exact(&mut echo).expect("echo");
    discard_typed(&keys).expect("discard");
    typing.write_all(b"late\n").expect("type");
    let mut read = [0u8; 16];
    let count = keys.read(&mut read).expect("read");
    assert_eq!(&read[..count], b"late\n");
}
