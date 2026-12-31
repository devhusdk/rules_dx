use crate::real::RealTool;
use crate::real::explicit_steps::{staged_import_root, staged_path, ty_search_dirs};
use crate::real::tool_env;
use dx_host::Os;
use quality_exec_schema::schema::EXECROOT;
use quality_exec_schema::scratch::Scratch;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub(super) fn plain_tool() -> RealTool {
    RealTool {
        args: Vec::new(),
        binary: PathBuf::from("tool"),
        config_rel: None,
        dialect: None,
        dll_dirs: Vec::new(),
        edition: None,
        extra_env: Vec::new(),
        nested: false,
        path_tools: Vec::new(),
        search_paths: Vec::new(),
        tool_files: Vec::new(),
        upstream_diagnostics: Vec::new(),
    }
}

#[test]
fn staged_paths_join_one_component_at_a_time_as_the_scratch_does() {
    let parent = dx_test_scratch::tempdir("planned_paths");
    let scratch = Scratch::create(parent.path()).expect("scratch");
    let placed = scratch
        .resolve(Path::new("lib/deep/a.ex"))
        .expect("resolve");
    assert_eq!(staged_path(scratch.root(), "lib/deep/a.ex"), placed);
    assert_eq!(
        staged_path(Path::new(""), "lib/deep/a.ex"),
        Path::new("lib").join("deep").join("a.ex"),
    );
}

#[test]
fn latexindent_gets_a_c_locale_and_a_par_directory_only_on_windows() {
    for (os, locale, par) in [
        (Os::Windows, Some("C"), true),
        (Os::Linux, None, false),
        (Os::Macos, None, false),
    ] {
        let mut env: Vec<(OsString, OsString)> = Vec::new();
        let made = tool_env::plan("latexindent", &plain_tool(), None, &mut env, os)
            .expect("tool env plan");
        let found = env
            .iter()
            .find(|pair| pair.0 == "LC_ALL")
            .and_then(|pair| pair.1.to_str());
        assert_eq!(found, locale, "{os:?}");
        assert_eq!(
            made.dirs
                .iter()
                .any(|dir| dir.ends_with("dx-latexindent-par")),
            par,
            "{os:?}"
        );
        assert_eq!(!tool_env::lock("latexindent", os).is_empty(), par, "{os:?}");
    }
}

#[test]
fn ty_search_dirs_order_mixed_separator_resolves_the_same_whatever_the_input_order() {
    let checked = [PathBuf::from("scratch\\app/a.py")];
    let late = PathBuf::from("scratch\\v1/b.py");
    let early = PathBuf::from("scratch\\_virtual_imports/stripped/v1/b.py");
    let other = PathBuf::from("scratch\\_virtual_imports/stripped/c.py");
    let extras = [PathBuf::from(
        "exec\\bazel-out/x64_windows-fastbuild/site-packages",
    )];
    let planned = ty_search_dirs(
        &checked,
        &[late.clone(), early.clone(), other.clone(), early.clone()],
        &extras,
    );
    let parsed = ty_search_dirs(&checked, &[other, late, early], &extras);
    assert_eq!(planned, parsed);
    assert_eq!(
        planned,
        [
            PathBuf::from("scratch\\app"),
            PathBuf::from("scratch\\_virtual_imports/stripped"),
            PathBuf::from("scratch\\_virtual_imports/stripped/v1"),
            PathBuf::from("scratch\\v1"),
            extras[0].clone(),
        ]
    );
}

struct SearchCase<'a> {
    name: &'a str,
    checked: &'a [&'a str],
    resolved: &'a [&'a str],
    roots: &'a [&'a str],
    wanted: &'a [&'a str],
}

#[test]
fn ty_search_dirs_never_hold_a_folder_inside_a_package() {
    let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    for case in [
        SearchCase {
            name: "a package is imported from the folder above it",
            checked: &["s/src/flask/typing.py", "s/src/flask/__init__.py"],
            resolved: &[],
            roots: &[],
            wanted: &["s/src"],
        },
        SearchCase {
            name: "nested packages lift to the outermost",
            checked: &["s/app/a.py"],
            resolved: &["s/lib/pkg/sub/__init__.pyi", "s/lib/pkg/__init__.py"],
            roots: &[],
            wanted: &["s/app", "s/lib"],
        },
        SearchCase {
            name: "a declared import root covers the folders below it",
            checked: &["s/src/flask/typing.py"],
            resolved: &["s/src/flask/json/tag.py"],
            roots: &["s/src"],
            wanted: &["s/src"],
        },
        SearchCase {
            name: "a nested import root stays",
            checked: &["s/src/tools/a.py"],
            resolved: &["s/src/flask/typing.py"],
            roots: &["s/src", "s/src/tools"],
            wanted: &["s/src/tools", "s/src"],
        },
        SearchCase {
            name: "a plain script folder is searched",
            checked: &["s/scripts/a.py"],
            resolved: &[],
            roots: &["s/src"],
            wanted: &["s/scripts", "s/src"],
        },
    ] {
        assert_eq!(
            ty_search_dirs(
                &paths(case.checked),
                &paths(case.resolved),
                &paths(case.roots)
            ),
            paths(case.wanted),
            "{}",
            case.name
        );
    }
}

#[test]
fn staged_import_roots_move_only_main_repository_sources_into_the_scratch() {
    let scratch = Path::new("scratch");
    let inside = |rel: &str| Path::new(EXECROOT).join(rel);
    assert_eq!(
        staged_import_root(scratch, &inside("app/src")),
        staged_path(scratch, "app/src")
    );
    for kept in [
        inside("bazel-out/k8-fastbuild/bin/app"),
        inside("external/pypi+/click"),
    ] {
        assert_eq!(staged_import_root(scratch, &kept), kept);
    }
}
