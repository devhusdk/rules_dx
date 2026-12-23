use crate::compile::*;
use std::ffi::{OsStr, OsString};
use std::path::Path;

#[test]
fn names_the_compile_launcher_by_file_stem() {
    assert!(is_compile(OsStr::new("x/sys_cc/dx-ocaml-compile")));
    assert!(is_compile(OsStr::new("dx-ocaml-compile.exe")));
    assert!(!is_compile(OsStr::new("conda-ocaml-cc")));
}

#[test]
fn finds_the_c_tools_next_to_the_launcher() {
    assert_eq!(
        drivers_dir(OsStr::new("bazel-out/cfg/bin/x/sys_cc/dx-ocaml-compile")),
        Path::new("bazel-out/cfg/bin/x/sys_cc")
    );
}

#[test]
fn takes_the_leading_env_arguments() {
    let args = ["--env=CC=bin/clang -x a=b", "-c", "--env=X=y"].map(OsString::from);
    let (vars, rest) = split_env(args.to_vec());
    assert_eq!(vars, [("CC".to_owned(), "bin/clang -x a=b".to_owned())]);
    assert_eq!(rest, ["-c", "--env=X=y"]);
}

#[test]
fn maps_the_working_directory_to_a_fixed_root() {
    assert_eq!(
        prefix_map(None, Path::new("/s/linux-sandbox/7/execroot/_main")),
        "/dx/root=/s/linux-sandbox/7/execroot/_main"
    );
}

#[test]
fn escapes_separators_in_the_working_directory() {
    assert_eq!(
        prefix_map(None, Path::new("/a:b=c%d")),
        "/dx/root=/a%.b%+c%#d"
    );
}

#[test]
fn keeps_an_existing_map_and_adds_the_root_last() {
    assert_eq!(
        prefix_map(Some("/x=/y".to_owned()), Path::new("/w")),
        "/x=/y:/dx/root=/w"
    );
    assert_eq!(
        prefix_map(Some(String::new()), Path::new("/w")),
        "/dx/root=/w"
    );
}

#[test]
fn fails_without_the_real_compiler() {
    assert!(
        run(OsStr::new("sys_cc/dx-ocaml-compile"), Vec::new())
            .unwrap_err()
            .contains("DX_OCAML_COMPILER is not set")
    );
}
