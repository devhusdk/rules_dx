use crate::compile::*;
use std::ffi::OsStr;
use std::path::Path;

#[test]
fn names_the_compile_launcher_by_file_stem() {
    assert!(is_compile(OsStr::new("x/sys_cc/dx-ocaml-compile")));
    assert!(is_compile(OsStr::new("dx-ocaml-compile.exe")));
    assert!(!is_compile(OsStr::new("conda-ocaml-cc")));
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
        run(Vec::new())
            .unwrap_err()
            .contains("DX_OCAML_COMPILER is not set")
    );
}
