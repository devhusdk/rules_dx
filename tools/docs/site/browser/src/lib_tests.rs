use core::fmt::Write as _;
use core::time::Duration;
use std::fs;
use std::io::ErrorKind;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

use super::{
    ACTIVE_PORT_FILE, Browser, BrowserError, Frame, Launch, active_port, firefox_executable,
    log_tail, missing_libraries, wait_for_control,
};

fn running_child() -> Child {
    let (stdin_reader, args): (&str, &[&str]) = if cfg!(windows) {
        ("findstr", &["x"])
    } else {
        ("cat", &[])
    };
    Command::new(stdin_reader)
        .args(args)
        .stdin(Stdio::piped())
        .spawn()
        .expect("a running child")
}

fn fake_firefox(dir: &Path, stderr: &[&str], code: u8) -> PathBuf {
    let lines = stderr.iter().fold(String::new(), |mut text, line| {
        writeln!(text, "{line}").unwrap_or_default();
        text
    });
    dx_testing::sidecar_tool(dir, "", &lines, i32::from(code))
}

fn named_libraries(report: &str) -> Vec<&str> {
    report
        .lines()
        .filter_map(|line| line.strip_prefix("browser: missing shared library "))
        .filter_map(|rest| rest.split_once(' ').map(|(name, _)| name))
        .collect()
}

#[test]
fn a_frame_reports_completion_once_the_declared_length_arrives() {
    let mut frame = Frame::default();
    assert_eq!(frame.push(b'2').expect("the length digit"), None);
    assert_eq!(frame.push(b':').expect("a colon"), None);
    assert_eq!(frame.push(b'h').expect("the first body byte"), None);
    assert_eq!(
        frame.push(b'i').expect("the last body byte"),
        Some("hi".to_owned())
    );
}

#[test]
fn a_frame_reports_an_empty_body_and_resets_for_the_next_one() {
    let mut frame = Frame::default();
    assert_eq!(frame.push(b'0').expect("a zero length digit"), None);
    assert_eq!(frame.push(b':').expect("a colon"), Some(String::new()));
    assert_eq!(frame.push(b'3').expect("the next length digit"), None);
    assert_eq!(frame.push(b':').expect("the next colon"), None);
    for byte in "ab".bytes() {
        assert_eq!(frame.push(byte).expect("a body byte"), None);
    }
    assert_eq!(
        frame.push(b'c').expect("the last body byte"),
        Some("abc".to_owned())
    );
}

#[test]
fn a_frame_counts_body_bytes_so_multibyte_text_finishes_at_its_declared_length() {
    let mut frame = Frame::default();
    assert_eq!(frame.push(b'5').expect("the length digit"), None);
    assert_eq!(frame.push(b':').expect("a colon"), None);
    let mut last = None;
    for byte in "h\u{2192}i".bytes() {
        last = frame.push(byte).expect("a body byte");
    }
    assert_eq!(last, Some("h\u{2192}i".to_owned()));
    assert_eq!(frame.push(b'2').expect("the next length digit"), None);
    assert_eq!(frame.push(b':').expect("the next colon"), None);
    assert_eq!(frame.push(b'o').expect("a body byte"), None);
    assert_eq!(
        frame.push(b'k').expect("the last body byte"),
        Some("ok".to_owned())
    );
}

#[test]
fn a_frame_refuses_a_length_that_is_not_a_number() {
    let mut frame = Frame::default();
    let error = frame.push(b'x').expect_err("a non-digit length");
    assert!(
        matches!(error, BrowserError::FrameByte { byte: b'x' }),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "browser: frame length holds the byte 'x'"
    );
}

#[test]
fn the_active_port_is_read_from_the_profile() {
    let scratch_tmp = dx_test_scratch::tempdir("browser-active-port");
    let home = scratch_tmp.path();
    let missing = active_port(home).expect_err("no file yet");
    assert_eq!(missing.kind(), ErrorKind::NotFound);
    fs::write(home.join(ACTIVE_PORT_FILE), "not a port").expect("a port file");
    let garbled = active_port(home).expect_err("a garbled file");
    assert_eq!(garbled.kind(), ErrorKind::InvalidData);
    fs::write(home.join(ACTIVE_PORT_FILE), "40123\n").expect("a port file");
    assert_eq!(active_port(home).expect("a port"), 40123);
}

#[test]
fn a_browser_connects_to_the_port_its_profile_names() {
    let scratch_tmp = dx_test_scratch::tempdir("browser-connects");
    let home = scratch_tmp.path();
    let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let port = listener.local_addr().expect("an address").port();
    fs::write(home.join(ACTIVE_PORT_FILE), port.to_string()).expect("a port file");
    let mut child = running_child();
    let result = wait_for_control(
        &mut child,
        home,
        &home.join("browser.log"),
        Instant::now() + dx_test_wait::time_left(),
    );
    drop(child.kill());
    drop(child.wait());
    let Ok((_stream, connected)) = result else {
        panic!("the browser must connect to the port its profile names");
    };
    assert_eq!(connected, port);
}

#[test]
fn the_acquired_firefox_layout_names_the_browser_binary() {
    let scratch = dx_test_scratch::tempdir("dx-browser-tests");
    let root = scratch.path().to_path_buf();
    assert_eq!(firefox_executable(&root), "");
    let browser = root.join("extracted/firefox/firefox");
    fs::create_dir_all(browser.parent().expect("a parent")).expect("a tree");
    fs::write(&browser, b"binary").expect("a browser file");
    assert_eq!(firefox_executable(&root), browser.to_string_lossy());
}

#[test]
fn a_missing_browser_tree_is_reported_as_empty() {
    let root = PathBuf::from("/nonexistent-dx-firefox-tree");
    assert_eq!(firefox_executable(&root), "");
}

#[test]
fn a_browser_that_exits_at_launch_fails_with_its_log() {
    let scratch_tmp = dx_test_scratch::tempdir("browser-exits");
    let scratch = scratch_tmp.path().to_path_buf();
    let firefox = fake_firefox(
        &scratch,
        &["libfake.so.2: cannot open shared object file"],
        1,
    );
    let profile = scratch.join("profile");
    let Err(error) = Browser::start(&firefox, &profile, dx_test_wait::time_left()) else {
        panic!("a browser that exits must not start");
    };
    let message = error.to_string();
    assert!(message.contains("exited"), "{message}");
    let BrowserError::Exited { report, .. } = error else {
        panic!("a browser that exits fails as exited: {message}");
    };
    assert_eq!(named_libraries(&report), ["libfake.so.2"], "{report}");
    assert_eq!(
        report.lines().last(),
        Some("libfake.so.2: cannot open shared object file"),
        "the report ends with the browser log: {report}"
    );
    assert!(profile.join("attempt-0").is_dir());
    assert!(!profile.join("attempt-1").exists(), "{message}");
}

#[test]
fn a_browser_missing_system_libraries_names_each_one_once() {
    let scratch_tmp = dx_test_scratch::tempdir("browser-libraries");
    let scratch = scratch_tmp.path().to_path_buf();
    let firefox = fake_firefox(
        &scratch,
        &[
            "firefox: error while loading shared libraries: libasound.so.2: cannot open shared object file: No such file or directory",
            "libgtk-3.so.0: cannot open shared object file: No such file or directory",
            "libasound.so.2: cannot open shared object file: No such file or directory",
        ],
        127,
    );
    let profile = scratch.join("profile");
    let Err(error) = Browser::start(&firefox, &profile, dx_test_wait::time_left()) else {
        panic!("a browser that exits must not start");
    };
    let BrowserError::Exited { report, .. } = error else {
        panic!("a browser that exits fails as exited: {error}");
    };
    assert_eq!(
        named_libraries(&report),
        ["libasound.so.2", "libgtk-3.so.0"],
        "{report}"
    );
}

#[test]
fn a_log_without_a_loader_error_names_no_library() {
    let scratch_tmp = dx_test_scratch::tempdir("browser-no-loader");
    let log = scratch_tmp.path().join("browser.log");
    fs::write(&log, "Segmentation fault\nexit\n").expect("a browser log");
    assert_eq!(missing_libraries(&log), "");
}

#[test]
fn a_log_that_is_not_utf8_still_names_the_library_and_shows_its_tail() {
    let scratch_tmp = dx_test_scratch::tempdir("browser-latin1");
    let log = scratch_tmp.path().join("browser.log");
    fs::write(
        &log,
        b"caf\xe9\nlibfake.so.2: cannot open shared object file\n",
    )
    .expect("a browser log");
    assert_eq!(named_libraries(&missing_libraries(&log)), ["libfake.so.2"]);
    assert_eq!(
        log_tail(&log),
        "caf\u{fffd}\nlibfake.so.2: cannot open shared object file"
    );
}

#[test]
fn a_log_it_cannot_read_is_named_in_the_tail() {
    let scratch_tmp = dx_test_scratch::tempdir("browser-no-log");
    let log = scratch_tmp.path().join("browser.log");
    assert_eq!(missing_libraries(&log), "");
    let tail = log_tail(&log);
    assert!(tail.contains(&log.display().to_string()), "{tail}");
}

#[test]
fn a_browser_that_never_opens_its_port_reports_the_timeout() {
    let scratch_tmp = dx_test_scratch::tempdir("browser-silent");
    let scratch = scratch_tmp.path().to_path_buf();
    let log = scratch.join("browser.log");
    fs::write(&log, "still starting\n").expect("a browser log");
    let mut child = running_child();
    let result = wait_for_control(
        &mut child,
        &scratch,
        &log,
        Instant::now() + Duration::from_secs(1),
    );
    drop(child.kill());
    drop(child.wait());
    let Err(Launch::Retry(error)) = result else {
        panic!("a silent browser must time out as retryable");
    };
    assert!(
        matches!(error, BrowserError::NoControlPort { .. }),
        "{error:?}"
    );
    let message = error.to_string();
    assert!(message.contains("opened no control port"), "{message}");
    assert!(message.contains("still starting"), "{message}");
}
