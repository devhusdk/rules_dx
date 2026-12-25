use super::*;
use std::borrow::Cow;
use std::sync::{Arc, Mutex, PoisonError};

const PRINTED_WARNING: &str = "/o/external/dep+/defs.bzl:23:14: WARNING: old_rule is deprecated";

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
        "DEBUG: /o/external/dep+/defs.bzl:37:14: trace of //a:b\n",
        &format!("\u{1b}[35mDEBUG: \u{1b}[0m{PRINTED_WARNING}\n"),
        "WARNING: Build option --compilation_mode has changed, discarding analysis cache.\n",
        "DEBUG: C:/o/external/dep+/x.bzl:1:1: trace\r\n",
        "Target //a:b up-to-date:\n",
        "  bazel-bin/a/b",
    ]
    .concat()
}

fn quieted(text: &str, size: usize) -> String {
    let sink = Sink::default();
    let (_, mut filter) = print_filtered(
        argv(&["bazel", "build", QUIET_EVENT_FILTERS]),
        Box::new(sink.clone()),
    );
    for chunk in text.as_bytes().chunks(size) {
        filter.write_all(chunk).expect("write");
    }
    filter.flush().expect("flush");
    sink.text()
}

#[test]
fn bazel_hides_info_except_for_run_and_dx_hides_events_unless_the_user_chose_a_filter() {
    let cases = [
        (
            argv(&[
                "bazel",
                "--batch",
                "mod",
                "deps",
                "--config=x",
                QUIET_EVENT_FILTERS,
            ]),
            argv(&["bazel", "--batch", "mod", "deps", "--config=x", INFO_FILTER]),
            "",
        ),
        (
            argv(&[
                "bazel",
                "run",
                "--noshow_progress",
                QUIET_EVENT_FILTERS,
                "//a",
                "--",
                QUIET_EVENT_FILTERS,
            ]),
            argv(&[
                "bazel",
                "run",
                "--noshow_progress",
                "//a",
                "--",
                QUIET_EVENT_FILTERS,
            ]),
            "",
        ),
        (
            argv(&[
                "bazel",
                "build",
                QUIET_EVENT_FILTERS,
                "--ui_event_filters=+info",
                "//a",
            ]),
            argv(&["bazel", "build", "--ui_event_filters=+info", "//a"]),
            "INFO: Analyzed 1 target\n",
        ),
        (
            argv(&["bazel", "build", "--ui_event_filters=-debug", "//a"]),
            argv(&["bazel", "build", "--ui_event_filters=-debug", "//a"]),
            "INFO: Analyzed 1 target\n",
        ),
        (
            argv(&["bazel", "run", "//a", "--", QUIET_EVENT_FILTERS]),
            argv(&["bazel", "run", "//a", "--", QUIET_EVENT_FILTERS]),
            "INFO: Analyzed 1 target\n",
        ),
    ];
    for (given, launched, shown) in cases {
        let sink = Sink::default();
        let (passed, mut filter) = print_filtered(given.clone(), Box::new(sink.clone()));
        filter
            .write_all(b"INFO: Analyzed 1 target\n")
            .expect("write");
        assert_eq!(passed, launched, "{given:?}");
        assert_eq!(sink.text(), shown, "{given:?}");
    }
    assert_eq!(
        unfiltered(argv(&["bazel", "build", QUIET_EVENT_FILTERS, "//a"])),
        argv(&["bazel", "build", "//a"])
    );
}

#[test]
fn a_quieted_stderr_shows_what_actions_wrote_and_drops_other_info_events() {
    let text = [
        "INFO: Reading rc options for 'build' from /w/.bazelrc:\n",
        "  'build' options: --jobs=4\n",
        "INFO: Analyzed 2 targets (1 packages loaded).\n",
        "[1 / 1,204] Compiling a.c\n",
        "\u{1b}[32mINFO: \u{1b}[0mFrom Compiling a.c:\n",
        "a.c:1:2: warning: unused variable 'x'\n",
        "INFO: the tool's own note\n",
        "DEBUG: the tool's own trace\n",
        "[2/3] a tool's own step\n",
        "  last tool line\n",
        "DEBUG: /o/x.bzl:1:1: trace\n",
        "INFO: From Compiling b.c:\n",
        "stderr (/o/_tmp/actions/stderr-2) 1048577 exceeds maximum size of --experimental_ui_max_stdouterr_bytes=1048576 bytes; skipping\n",
        "[1,203 / 1,204] Compiling c.c\n",
        "INFO: quiet again\n",
        "ERROR: /w/BUILD.bazel:1:1: Compiling c.c failed: (Exit 1): cc failed\n",
        "c.c:1:1: error: expected ';'\n",
        "INFO: the tool's own note\n",
        "Target //a:c failed to build\n",
        "Use --verbose_failures to see the command lines of failed build steps.\n",
        "INFO: Elapsed time: 1.0s\n",
        "INFO: 3 processes: 3 linux-sandbox.\n",
        "ERROR: Build did NOT complete successfully\n",
    ]
    .concat();
    let expected = [
        "[1 / 1,204] Compiling a.c\n",
        "\u{1b}[32mINFO: \u{1b}[0mFrom Compiling a.c:\n",
        "a.c:1:2: warning: unused variable 'x'\n",
        "INFO: the tool's own note\n",
        "DEBUG: the tool's own trace\n",
        "[2/3] a tool's own step\n",
        "  last tool line\n",
        "INFO: From Compiling b.c:\n",
        "stderr (/o/_tmp/actions/stderr-2) 1048577 exceeds maximum size of --experimental_ui_max_stdouterr_bytes=1048576 bytes; skipping\n",
        "[1,203 / 1,204] Compiling c.c\n",
        "ERROR: /w/BUILD.bazel:1:1: Compiling c.c failed: (Exit 1): cc failed\n",
        "c.c:1:1: error: expected ';'\n",
        "INFO: the tool's own note\n",
        "Target //a:c failed to build\n",
        "Use --verbose_failures to see the command lines of failed build steps.\n",
        "ERROR: Build did NOT complete successfully\n",
    ]
    .concat();
    for size in [1usize, 7, text.len()] {
        assert_eq!(quieted(&text, size), expected, "{size}");
    }
}

#[test]
fn a_quieted_bazel_run_shows_everything_its_program_writes() {
    let program = [
        "starting\n",
        "INFO: From the program\n",
        "INFO: ready\n",
        "DEBUG: /o/x.bzl:1:1: trace\n",
        "  done\n",
    ]
    .concat();
    for before in ["", "INFO: From Compiling a.c:\na.c:1:1: warning: unused\n"] {
        let text = format!(
            "INFO: Analyzed 1 target\n{before}INFO: Running command line: bazel-bin/a/a\n{program}"
        );
        assert_eq!(quieted(&text, text.len()), format!("{before}{program}"));
    }
}

#[test]
fn a_quieted_stderr_keeps_test_results_after_an_info_event() {
    let results = "\n//a:b    PASSED in 0.1s\n  /o/testlogs/a/b/test.log\n\nExecuted 1 out of 1 test: 1 test passes.\n";
    assert_eq!(
        quieted(
            &format!("INFO: Build completed successfully, 2 total actions\n{results}"),
            9
        ),
        results
    );
}

#[test]
fn a_quieted_stderr_drops_prints_without_a_warning_across_any_write_split() {
    let text = stderr();
    let filtered = [
        "Starting local Bazel server and connecting to it...\n",
        &format!("\u{1b}[35mDEBUG: \u{1b}[0m{PRINTED_WARNING}\n"),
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
        [format!("DEBUG: {PRINTED_WARNING}")]
    );
    assert_eq!(
        print_warnings(b"WARNING: plain\nDEBUG: /o/x.bzl:1:1: trace\n"),
        Vec::<String>::new()
    );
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
        assert_eq!(quieted(&text, size), expected, "{size}");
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
        let text = format!("DEBUG: /o/x.bzl:1:1: trace\n\n{line}");
        assert_eq!(quieted(&text, text.len()), line);
    }
}
