use super::*;

fn found(stderr: &str) -> Option<(String, Option<usize>)> {
    first_error(stderr, Path::new("/w")).map(|place| (place.file().to_owned(), place.line()))
}

#[test]
fn the_first_error_with_a_place_is_the_one_to_open() {
    for (stderr, file, line) in [
        (
            "Loading: 0 packages\nERROR: /w/app/BUILD.bazel:3:12: syntax error near ')'\nERROR: /w/b/BUILD:9:1: x\n",
            "app/BUILD.bazel",
            3,
        ),
        (
            "ERROR: Skipping '//app': error loading package 'app'\nERROR: /w/MODULE.bazel:7:1: bad\n",
            "MODULE.bazel",
            7,
        ),
        (
            "\r\u{1b}[1A\u{1b}[K\u{1b}[31m\u{1b}[1mERROR: \u{1b}[0m/w/BUILD:4:2: name 'x' is not defined\n",
            "BUILD",
            4,
        ),
        ("cut\u{1b}[\nERROR: /w/BUILD:8:1: bad\n", "BUILD", 8),
        (
            "ERROR: Traceback (most recent call last):\n\tFile \"/w/app/BUILD\", line 5, column 6, in <toplevel>\n\t\tmacro()\n\tFile \"/w/defs.bzl\", line 2, column 9, in macro\n\t\tfail(\"no\")\nError in fail: no\n",
            "app/BUILD",
            5,
        ),
        (
            "ERROR: /cache/external/dep/BUILD:2:1: no such target '//x:y'\n",
            "/cache/external/dep/BUILD",
            2,
        ),
        (
            "ERROR: C:/w/app/BUILD:6:1: syntax error\n",
            "C:/w/app/BUILD",
            6,
        ),
    ] {
        assert_eq!(
            found(stderr),
            Some((file.to_owned(), Some(line))),
            "{stderr}"
        );
    }
}

#[test]
fn output_that_names_no_broken_line_has_no_place() {
    for stderr in [
        "",
        "ERROR: no such package 'app'\n",
        "WARNING: /w/BUILD:3:1: deprecated\n",
        "ERROR: /w/BUILD:3: no column\n",
        "ERROR: Traceback (most recent call last):\nError: lost\n",
        "ERROR: /w/BUILD:3:11: Compiling a.cc failed: (Exit 1)\nERROR: /w/b/BUILD:1:1: later\n",
    ] {
        assert_eq!(found(stderr), None, "{stderr}");
    }
}

#[test]
fn a_file_is_relative_to_the_workspace_bazel_prints_it_in() {
    let scratch = dx_test_scratch::tempdir("dx-bazel-place-");
    let real = without_verbatim(&scratch.path().canonicalize().expect("real path"));
    let printed = real.join("app").join("BUILD.bazel");
    let stderr = format!("ERROR: {}:2:1: syntax error\n", printed.display());
    assert_eq!(
        first_error(&stderr, scratch.path()),
        Some(Location::new("app/BUILD.bazel").with_line(Some(2)))
    );
}
