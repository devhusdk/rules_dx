use super::*;
#[cfg(unix)]
use core::time::Duration;
#[cfg(unix)]
use rustix::io;
#[cfg(unix)]
use rustix::io::FdFlags;
#[cfg(unix)]
use std::fs::File;
#[cfg(unix)]
use std::io::ErrorKind;

#[cfg(unix)]
#[test]
fn an_errno_guard_restores_errno() {
    errno::set(9);
    {
        let _guard = errno::Guard::save();
        errno::set(4);
        assert_eq!(errno::get(), 4i32);
    }
    assert_eq!(errno::get(), 9i32);
}

#[cfg(unix)]
#[test]
fn a_nonblocking_pipe_carries_bytes_and_never_blocks() {
    use std::io::{ErrorKind, Read as _, Write as _};
    let (read_end, write_end) = fd::pipe_nonblocking().expect("pipe");
    let (mut reader, mut writer) = (File::from(read_end), File::from(write_end));
    let mut byte = [0u8; 1];
    assert_eq!(
        reader.read(&mut byte).expect_err("empty").kind(),
        ErrorKind::WouldBlock
    );
    assert!(!fd::wait_readable(&reader, Duration::ZERO).expect("poll"));
    writer.write_all(&[7]).expect("write");
    assert!(fd::wait_readable(&reader, Duration::from_secs(1)).expect("poll"));
    assert_eq!(reader.read(&mut byte).expect("read"), 1);
    assert_eq!(byte, [7]);
}

#[cfg(unix)]
#[test]
fn a_poll_timeout_past_a_timespec_is_refused() {
    let (read, _write) = fd::pipe_nonblocking().expect("pipe");
    let error = fd::wait_readable(&read, Duration::MAX).expect_err("too long");
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert!(error.to_string().contains("timespec"), "{error}");
}

#[cfg(unix)]
#[test]
fn set_inheritable_clears_close_on_exec() {
    let (read, _write) = fd::pipe_nonblocking().expect("pipe");
    fd::set_inheritable(&read).expect("fcntl");
    assert!(
        !io::fcntl_getfd(&read)
            .expect("fcntl")
            .contains(FdFlags::CLOEXEC)
    );
}

#[cfg(unix)]
#[test]
fn a_file_is_not_a_terminal() {
    let file = File::open("/dev/null").expect("open");
    drop(tty::columns(&file).expect_err("not a terminal"));
    drop(tty::foreground_group(&file).expect_err("not a terminal"));
}

#[test]
fn an_unknown_sysctl_is_no_flag() {
    assert!(!host::sysctl_flag(c"dx.no_such_name"));
}

#[test]
fn only_macos_names_its_cpu() {
    let brand = host::cpu_brand();
    assert_eq!(
        brand.is_some_and(|name| !name.is_empty()),
        cfg!(target_os = "macos")
    );
}

#[cfg(target_arch = "aarch64")]
#[test]
fn only_an_arm64_mac_sets_the_arm64_flag() {
    assert_eq!(
        host::sysctl_flag(c"hw.optional.arm64"),
        cfg!(target_os = "macos")
    );
}
