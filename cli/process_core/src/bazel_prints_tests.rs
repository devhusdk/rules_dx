use super::*;
use std::borrow::Cow;
use std::sync::{Arc, Mutex, PoisonError};

const DROPPED_TAG: &str = "/o/external/rules_dx+/core/root_only.bzl:23:14: WARNING: dx_licenses: module 'dep' sets dx_licenses.accept(...), which is ignored because only the root module's accept tags count; move the tag to the root MODULE.bazel to apply it";

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Sink {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(PoisonError::into_inner)).into_owned()
    }
}

impl Write for Sink {
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }
}

fn argv(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn stderr() -> String {
    [
        "Starting local Bazel server and connecting to it...\n",
        "DEBUG: /o/external/rules_dx+/core/wrapper.bzl:37:14: go_*: upstream //a:b omits optional provider(s) GoArchive (forwarded 0 of 1)\n",
        &format!("\u{1b}[35mDEBUG: \u{1b}[0m{DROPPED_TAG}\n"),
        "WARNING: Build option --compilation_mode has changed, discarding analysis cache.\n",
        "DEBUG: C:/o/external/dep+/x.bzl:1:1: trace\r\n",
        "Target //a:b up-to-date:\n",
        "  bazel-bin/a/b",
    ]
    .concat()
}

#[test]
fn quieted_commands_turn_prints_back_on_before_the_app_args() {
    let cases: [(&str, Vec<String>, Option<Vec<String>>); 3] = [
        (
            "quieted",
            argv(&[
                "bazel",
                "run",
                "--noshow_progress",
                QUIET_EVENT_FILTERS,
                "//a",
                "--",
                QUIET_EVENT_FILTERS,
            ]),
            Some(argv(&[
                "bazel",
                "run",
                "--noshow_progress",
                "--ui_event_filters=-info",
                "//a",
                "--",
                QUIET_EVENT_FILTERS,
            ])),
        ),
        (
            "the user's own filters",
            argv(&["bazel", "build", "--ui_event_filters=-debug", "//a"]),
            None,
        ),
        (
            "app args only",
            argv(&["bazel", "run", "//a", "--", QUIET_EVENT_FILTERS]),
            None,
        ),
    ];
    for (name, given, expected) in cases {
        assert_eq!(show_prints(&given), expected, "{name}");
    }
}

#[test]
fn a_quieted_stderr_drops_prints_without_a_warning_across_any_write_split() {
    let text = stderr();
    let filtered = [
        "Starting local Bazel server and connecting to it...\n",
        &format!("\u{1b}[35mDEBUG: \u{1b}[0m{DROPPED_TAG}\n"),
        "WARNING: Build option --compilation_mode has changed, discarding analysis cache.\n",
        "Target //a:b up-to-date:\n",
        "  bazel-bin/a/b",
    ]
    .concat();
    let cases = [
        (argv(&["bazel", "build", QUIET_EVENT_FILTERS]), filtered),
        (argv(&["bazel", "build"]), text.clone()),
    ];
    for (given, expected) in cases {
        for size in [1usize, 7, text.len()] {
            let sink = Sink::default();
            let (_, mut filter) = print_filtered(given.clone(), Box::new(sink.clone()));
            for chunk in text.as_bytes().chunks(size) {
                filter.write_all(chunk).expect("write");
            }
            assert!(
                expected.starts_with(&sink.text()),
                "{given:?} {size} before flush"
            );
            filter.flush().expect("flush");
            assert_eq!(sink.text(), expected, "{given:?} {size}");
        }
    }
}

#[test]
fn captured_stderr_yields_only_print_warnings_without_escapes() {
    assert_eq!(
        print_warnings(stderr().as_bytes()),
        [format!("DEBUG: {DROPPED_TAG}")]
    );
    assert!(print_warnings(b"WARNING: plain\nDEBUG: /o/x.bzl:1:1: trace\n").is_empty());
}

#[test]
fn lines_without_escapes_are_borrowed_not_copied() {
    let plain = "DEBUG: /o/x.bzl:1:1: trace\n";
    assert!(matches!(without_escapes(plain), Cow::Borrowed(line) if line == plain));
    assert!(matches!(
        without_escapes("\u{1b}[35mDEBUG: \u{1b}[0mtrace\n"),
        Cow::Owned(line) if line == "DEBUG: trace\n"
    ));
}

fn multi_line_stderr() -> String {
    [
        "DEBUG: /o/x.bzl:1:1: first\n",
        "second of the same print\n",
        "\n",
        "DEBUG: Repository dep instantiated at:\n",
        "  /w/MODULE.bazel:3:1: in <toplevel>\n",
        "Repository rule http_archive defined at:\n",
        "  /o/http.bzl:1:1: in <toplevel>\n",
        "WARNING: plain\n",
        "\u{1b}[35mDEBUG: \u{1b}[0m/o/y.bzl:2:2: WARNING: dx_y: first\r\n",
        "  second\r\n",
        "DEBUG: /o/z.bzl:3:3: trace\n",
        "  more trace\n",
        "[3 / 9] Compiling a.c\n",
        "DEBUG: /o/z.bzl:4:4: trace\n",
        "Target //a:b up-to-date:\n",
        "  bazel-bin/a/b",
    ]
    .concat()
}

#[test]
fn a_quieted_stderr_drops_every_line_of_a_multi_line_print() {
    let text = multi_line_stderr();
    let expected = [
        "WARNING: plain\n",
        "\u{1b}[35mDEBUG: \u{1b}[0m/o/y.bzl:2:2: WARNING: dx_y: first\r\n",
        "  second\r\n",
        "[3 / 9] Compiling a.c\n",
        "Target //a:b up-to-date:\n",
        "  bazel-bin/a/b",
    ]
    .concat();
    for size in [1usize, 5, text.len()] {
        let sink = Sink::default();
        let (_, mut filter) = print_filtered(
            argv(&["bazel", "build", QUIET_EVENT_FILTERS]),
            Box::new(sink.clone()),
        );
        for chunk in text.as_bytes().chunks(size) {
            filter.write_all(chunk).expect("write");
        }
        filter.flush().expect("flush");
        assert_eq!(sink.text(), expected, "{size}");
    }
}

#[test]
fn captured_stderr_yields_every_line_of_a_multi_line_print_warning() {
    assert_eq!(
        print_warnings(multi_line_stderr().as_bytes()),
        ["DEBUG: /o/y.bzl:2:2: WARNING: dx_y: first", "  second"]
    );
}

#[test]
fn a_quieted_stderr_keeps_client_lines_after_a_print() {
    let client_lines = [
        "Server terminated abruptly (error code: 14, error message: 'Socket closed', log file: '/o/server/jvm.out')\n",
        "Killed non-responsive server process (pid=4242)\n",
        "Another command (pid=4242) is running. Waiting for it to complete on the server (server_pid=4241)...\n",
        "Another command holds the client lock: \n",
        "Extracting Bazel installation...\n",
    ];
    for line in client_lines {
        let sink = Sink::default();
        let (_, mut filter) = print_filtered(
            argv(&["bazel", "build", QUIET_EVENT_FILTERS]),
            Box::new(sink.clone()),
        );
        filter
            .write_all(format!("DEBUG: /o/x.bzl:1:1: trace\n\n{line}").as_bytes())
            .expect("write");
        filter.flush().expect("flush");
        assert_eq!(sink.text(), line);
    }
}
