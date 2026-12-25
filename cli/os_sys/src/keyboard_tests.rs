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

#[cfg(unix)]
#[test]
fn a_raw_terminal_hands_over_one_key_and_is_restored() {
    use crate::fd::{pipe_nonblocking, wait_either, write_byte};
    use crate::keyboard::Raw;
    use rustix::termios::{LocalModes, Termios};
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io::{Read as _, Write as _};
    use std::os::fd::AsFd as _;
    use std::os::unix::ffi::OsStrExt as _;

    let (terminal, name) = crate::tty::open_pty().expect("pty");
    let keys = File::options()
        .read(true)
        .write(true)
        .open(OsStr::from_bytes(name.to_bytes()))
        .expect("terminal");
    let modes = || rustix::termios::tcgetattr(&keys).expect("modes");
    let before = modes();
    let (wake, waker) = pipe_nonblocking().expect("pipe");
    {
        let _raw = Raw::new(keys.as_fd()).expect("raw");
        assert_eq!(modes().output_modes, before.output_modes);
        File::from(terminal.try_clone().expect("clone"))
            .write_all(b"k")
            .expect("type");
        wait_either(&keys, &wake).expect("a key ends the wait");
        let mut key = [0u8; 4];
        assert_eq!((&keys).read(&mut key).expect("read"), 1);
        assert_eq!(key[0], b'k');
        write_byte(&waker).expect("wake");
        wait_either(&keys, &wake).expect("the other descriptor ends the wait");
    }
    let after = modes();
    let set_by_programs = |state: &Termios| state.local_modes.difference(LocalModes::PENDIN);
    assert_eq!(set_by_programs(&after), set_by_programs(&before));
    assert_eq!(after.input_modes, before.input_modes);
    assert_eq!(after.output_modes, before.output_modes);
    assert_eq!(after.control_modes, before.control_modes);
    assert_eq!(
        format!("{:?}", after.special_codes),
        format!("{:?}", before.special_codes)
    );
}
