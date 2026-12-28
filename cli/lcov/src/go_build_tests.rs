use super::built_elsewhere;

const CELLS: [&str; 4] = [
    "linux_x86_64",
    "linux_arm64",
    "macos_arm64",
    "windows_x86_64",
];

fn building_cells(path: &str, source: &str) -> Vec<&'static str> {
    CELLS
        .into_iter()
        .filter(|cell| !built_elsewhere(cell, path, source))
        .collect()
}

#[test]
fn a_build_line_limits_the_cells() {
    let [linux, linux_arm, macos, windows] = CELLS;
    for (expression, expected) in [
        ("js", vec![]),
        ("!js", CELLS.to_vec()),
        ("linux", vec![linux, linux_arm]),
        ("darwin", vec![macos]),
        ("unix", vec![linux, linux_arm, macos]),
        ("!unix", vec![windows]),
        ("amd64", vec![linux, windows]),
        ("linux && arm64", vec![linux_arm]),
        ("linux&&arm64||windows", vec![linux_arm, windows]),
        ("linux && (arm64 || windows)", vec![linux_arm]),
        ("!(linux || darwin)", vec![windows]),
        ("custom", CELLS.to_vec()),
        ("!custom", CELLS.to_vec()),
        ("custom && windows", vec![windows]),
        ("custom || windows", CELLS.to_vec()),
        ("go1.21 && linux", vec![linux, linux_arm]),
        ("js js", CELLS.to_vec()),
        ("(js", CELLS.to_vec()),
    ] {
        assert_eq!(
            building_cells("a.go", &format!("//go:build {expression}\n\npackage a\n")),
            expected,
            "{expression}"
        );
    }
}

#[test]
fn only_a_build_line_above_the_package_counts() {
    for (source, builds) in [
        (
            "// Copyright\n\n/* A\n */\n\n//go:build js\n\npackage a\n",
            false,
        ),
        ("//go:build js\r\n\r\npackage a\r\n", false),
        ("/*\n//go:build js\n*/\npackage a\n", true),
        ("package a\n\n//go:build js\n", true),
        ("// go:build js\npackage a\n", true),
        ("//go:buildjs\npackage a\n", true),
        ("/* open", true),
        ("", true),
    ] {
        assert_eq!(
            !built_elsewhere("linux_x86_64", "a.go", source),
            builds,
            "{source}"
        );
    }
}

#[test]
fn a_file_name_ending_limits_the_cells() {
    let [linux, linux_arm, macos, windows] = CELLS;
    for (path, expected) in [
        ("a/b_windows.go", vec![windows]),
        ("a/b_darwin_arm64.go", vec![macos]),
        ("a/b_linux_amd64.go", vec![linux]),
        ("a/b_arm64.go", vec![linux_arm, macos]),
        ("a/b_windows_test.go", vec![windows]),
        ("a/b_js_wasm.go", vec![]),
        ("a/b_windows.pb.go", vec![windows]),
        ("a/b_windows_c.go", CELLS.to_vec()),
        ("a/b_unix.go", CELLS.to_vec()),
        ("a/windows.go", CELLS.to_vec()),
        ("a_windows/b.go", CELLS.to_vec()),
    ] {
        assert_eq!(building_cells(path, "package a\n"), expected, "{path}");
    }
}

#[test]
fn an_unknown_cell_builds_every_file() {
    assert!(!built_elsewhere(
        "unknown",
        "a_windows.go",
        "//go:build js\n\npackage a\n"
    ));
}
