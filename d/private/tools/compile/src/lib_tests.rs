use crate::{Library, compile, copy_by_module, separable_library, with_original_locations};
use std::fs;

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(ToString::to_string).collect()
}

const LIBRARY: [&str; 7] = [
    "-g",
    "a/util.d",
    "-I=x.d",
    "b/util.d",
    "b/api.di",
    "-lib",
    "-of=out/lib.a",
];

#[test]
fn a_library_for_linux_is_split_into_its_modules() {
    let library = |flags: &[&str]| {
        Some(Library {
            archive: String::from("out/lib.a"),
            flags: strings(flags),
            sources: strings(&["a/util.d", "b/util.d", "b/api.di"]),
        })
    };
    assert_eq!(
        separable_library(&strings(&LIBRARY), "linux"),
        library(&["-g", "-I=x.d"])
    );
    let cross = [&["-mtriple=aarch64-linux-gnu"], LIBRARY.as_slice()].concat();
    assert_eq!(
        separable_library(&strings(&cross), "macos"),
        library(&["-mtriple=aarch64-linux-gnu", "-g", "-I=x.d"])
    );
}

#[test]
fn other_commands_stay_one_process() {
    for (host, args) in [
        ("macos", LIBRARY.to_vec()),
        ("linux", [&["-cov"], LIBRARY.as_slice()].concat()),
        ("linux", [&["--cov=80"], LIBRARY.as_slice()].concat()),
        ("linux", [&["-i"], LIBRARY.as_slice()].concat()),
        ("linux", [&["-i=b"], LIBRARY.as_slice()].concat()),
        ("linux", vec!["a.d", "b.d", "-c", "-of=ab.o"]),
        ("linux", vec!["a.d", "-lib", "-of=a.a"]),
        ("linux", vec!["a.d", "b.d", "-lib"]),
    ] {
        assert_eq!(separable_library(&strings(&args), host), None, "{args:?}");
    }
}

#[test]
fn a_copy_reports_the_lines_of_its_source() {
    for (text, copy) in [
        ("module b;\n", "#line 1 \"a.d\"\nmodule b;\n"),
        ("\u{feff}module b;", "#line 1 \"a.d\"\nmodule b;"),
        (
            "#!/usr/bin/env rdmd\nmodule b;",
            "#line 1 \"a.d\"\n///usr/bin/env rdmd\nmodule b;",
        ),
    ] {
        assert_eq!(with_original_locations("a.d", text), copy);
    }
}

#[test]
fn two_files_of_one_module_are_refused() {
    let scratch = dx_test_scratch::tempdir("d-compile-");
    let file = |name: &str, text: &str| {
        let path = scratch.path().join(name);
        fs::write(&path, text).expect("write a source");
        path.to_string_lossy().into_owned()
    };
    let sources = [file("a.d", "module m;"), file("b.d", "module m;")];
    assert_eq!(
        copy_by_module(&sources, &scratch.path().join("imports")),
        Err(format!(
            "{} and {} are the same module",
            sources[0], sources[1]
        ))
    );
}

#[test]
fn the_compiler_is_required() {
    assert_eq!(
        compile(&strings(&["-lib"])),
        Err(String::from("-lib is not --compiler=<ldmd2>"))
    );
    assert_eq!(compile(&[]), Err(String::from("no --compiler=<ldmd2>")));
}
