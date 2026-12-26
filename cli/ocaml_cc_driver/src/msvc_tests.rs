use crate::msvc::*;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

fn words(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

#[test]
fn names_the_msvc_programs_by_file_stem() {
    for (argv0, tool) in [
        ("ml64", Some(Tool::Assembler)),
        ("sys_cc/ml64.exe", Some(Tool::Assembler)),
        ("cl.exe", Some(Tool::Compiler)),
        ("link", Some(Tool::Linker)),
        ("lld-link.exe", None),
        ("dx", None),
    ] {
        assert_eq!(tool_of(OsStr::new(argv0)), tool, "{argv0}");
    }
}

#[test]
fn a_missing_assembler_names_the_license() {
    assert!(
        Tool::Assembler
            .missing()
            .contains("visual-studio-build-tools")
    );
    assert_eq!(Tool::Linker.missing(), "DX_OCAML_MSVC_LINK is not set");
}

#[test]
fn links_reproducibly_against_the_dll_runtime() {
    let args = link_args(words(&["/nologo", "a.obj"]));
    assert_eq!(args.get(..2), Some(words(&["/nologo", "a.obj"]).as_slice()));
    assert!(args.contains(&OsString::from("/Brepro")));
    assert!(args.contains(&OsString::from("/NODEFAULTLIB:libcmt.lib")));
}

#[test]
fn archives_get_no_link_flags() {
    for mode in ["-lib", "/lib"] {
        let args = words(&[mode, "/nologo", "/out:a.lib"]);
        assert_eq!(link_args(args.clone()), args);
    }
}

#[test]
fn assembles_a_copy_whose_name_follows_the_object() {
    for [quiet, compile, object] in [
        ["-nologo", "-c", "-Foout/a.obj"],
        ["/nologo", "/c", "/Foout/a.obj"],
    ] {
        let planned = assembly(words(&[quiet, object, compile, "C:\\t\\x1.asm"])).unwrap();
        assert_eq!(planned.copy, PathBuf::from("out/a.dx.asm"));
        assert_eq!(planned.object, PathBuf::from("out/a.obj"));
        assert_eq!(planned.source, PathBuf::from("C:\\t\\x1.asm"));
        assert_eq!(
            planned.args,
            words(&[quiet, object, compile, "out/a.dx.asm"])
        );
    }
    assert!(assembly(words(&["a.asm"])).unwrap_err().contains("-Fo"));
}

#[test]
fn assembles_with_the_command_line_of_dune() {
    let object = "/Foblake3_sse41_x86-64_windows_msvc.obj";
    let source = "blake3_sse41_x86-64_windows_msvc.asm";
    let planned = assembly(words(&["/nologo", "/quiet", object, "/c", source])).unwrap();
    let copy = "blake3_sse41_x86-64_windows_msvc.dx.asm";
    assert_eq!(
        planned.object,
        PathBuf::from("blake3_sse41_x86-64_windows_msvc.obj")
    );
    assert_eq!(planned.source, PathBuf::from(source));
    assert_eq!(planned.copy, PathBuf::from(copy));
    assert_eq!(
        planned.args,
        words(&["/nologo", "/quiet", object, "/c", copy])
    );
}

#[test]
fn clears_only_the_timestamp_of_an_object() {
    assert_eq!(
        without_timestamp(vec![1, 2, 3, 4, 5, 6, 7, 8, 9]).unwrap(),
        [1, 2, 3, 4, 0, 0, 0, 0, 9]
    );
    let _error = without_timestamp(vec![1; 7]).expect_err("expected an error");
}

#[test]
fn drops_the_section_that_holds_the_path_of_an_object() {
    assert_eq!(
        object_edit(Path::new("out/a.obj")),
        words(&["--remove-section=.debug$S", "out/a.obj"])
    );
}

#[test]
fn the_search_path_is_absolute_and_uses_backslashes() {
    assert_eq!(
        search_path(Path::new("/root"), &[Path::new("a/b"), Path::new("c")]),
        "\\root\\a\\b;\\root\\c"
    );
}

#[test]
fn a_missing_program_names_its_variable() {
    assert!(
        run(Tool::Linker, Vec::new())
            .unwrap_err()
            .contains("DX_OCAML_MSVC_LINK")
    );
}
