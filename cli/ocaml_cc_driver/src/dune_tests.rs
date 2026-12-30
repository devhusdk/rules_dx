use crate::dune::*;
use alloc::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn parses_a_build_request() {
    let request = parse(&args(&[
        "build",
        "--workspace",
        "w",
        "--dune",
        "d",
        "--target",
        "a/b.exe",
        "--output",
        "o",
        "--jobs",
        "4",
        "--ocaml-bin",
        "bin",
    ]))
    .unwrap();
    assert_eq!(request.jobs, "4");
    assert_eq!(request.ocaml_bin, "bin");
    assert_eq!(
        request.step,
        Step::Build {
            dune: "d".into(),
            output: "o".into(),
            target: "a/b.exe".into(),
            workspace: "w".into()
        }
    );
}

#[test]
fn parses_library_archives_and_stubs() {
    let request = parse(&args(&[
        "library",
        "--workspace",
        "w",
        "--dune",
        "d",
        "--package",
        "p",
        "--stubs",
        "sub/libq_stubs.a=out/sub/libq_stubs.a",
        "--tree",
        "t",
        "--archive",
        "p.cmxa=out/p.cmxa",
        "--archive",
        "p.a=out/p.a",
        "--jobs",
        "2",
        "--ocaml-bin",
        "bin",
    ]))
    .unwrap();
    match request.step {
        Step::Library {
            stubs, archives, ..
        } => {
            assert_eq!(
                stubs,
                vec![(
                    "sub/libq_stubs.a".to_owned(),
                    "out/sub/libq_stubs.a".to_owned()
                )]
            );
            assert_eq!(
                archives,
                vec![
                    ("p.cmxa".to_owned(), "out/p.cmxa".to_owned()),
                    ("p.a".to_owned(), "out/p.a".to_owned())
                ]
            );
        }
        other @ (Step::Bootstrap { .. } | Step::Build { .. }) => panic!("{other:?}"),
    }
}

#[test]
fn stubs_next_to_a_linked_library_must_be_listed() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    let lib = scratch.path();
    dx_test_scratch::write_file(lib, "unix/libp_unix_stubs.a", "");
    let pair = |name: &str| (name.to_owned(), format!("out/{name}"));
    let archives = [pair("p.cmxa"), pair("unix/p_unix.cmxa")];
    assert_eq!(
        unlisted_stubs(lib, &archives, &[]).as_deref(),
        Some("unix/libp_unix_stubs.a")
    );
    assert_eq!(
        unlisted_stubs(lib, &archives, &[pair("unix/libp_unix_stubs.a")]),
        None
    );
}

#[test]
fn programs_of_the_deps_come_first_on_the_path() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    let base = scratch.path();
    dx_test_scratch::write_file(base, "one/cppo/_bin/cppo", "");
    dx_test_scratch::write_file(base, "two/greet/META", "");
    let join = |dirs: &[&str]| {
        std::env::join_paths(dirs.iter().map(|dir| base.join(dir)))
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    let mut env = BTreeMap::from([
        ("OCAMLPATH".to_owned(), join(&["one", "two"])),
        ("PATH".to_owned(), join(&["cc"])),
    ]);
    add_package_tools(&mut env).unwrap();
    let first = std::env::split_paths(&env["PATH"]).next().unwrap();
    assert_eq!(first, base.join("one").join("cppo").join("_bin"));
    assert!(env["PATH"].ends_with(&join(&["cc"])));
}

#[test]
fn rejects_bad_requests() {
    let _error1 = parse(&[]).expect_err("expected an error");
    assert!(
        parse(&args(&["nope"]))
            .unwrap_err()
            .contains("unknown mode")
    );
    assert!(
        parse(&args(&["bootstrap", "--source", "s"]))
            .unwrap_err()
            .contains("--output")
    );
    assert!(
        parse(&args(&["bootstrap", "x"]))
            .unwrap_err()
            .contains("unexpected")
    );
}

#[test]
fn drops_only_vendored_dirs_lines() {
    assert_eq!(without_vendored_dirs("(lang dune)\n"), None);
    assert_eq!(
        without_vendored_dirs("(a)\n(vendored_dirs x)\n (vendored_dirs y)\n(b)\n").as_deref(),
        Some("(a)\n (vendored_dirs y)\n(b)\n")
    );
}

#[test]
fn a_copy_of_read_only_files_is_writable() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    let base = scratch.path();
    dx_test_scratch::write_file(base, "src/d/f", "x");
    let source = base.join("src/d/f");
    let mut permissions = fs::metadata(&source).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&source, permissions).unwrap();
    copy_tree(&base.join("src"), &base.join("dst")).unwrap();
    dx_tool_sys::fs::make_writable(&source);
    let copied = fs::metadata(base.join("dst/d/f")).unwrap().permissions();
    assert!(!copied.readonly());
    assert_eq!(dx_test_scratch::read_file(base, "dst/d/f"), "x");
}

#[test]
fn inherited_sdkroot_keeps_its_expanded_root() {
    let vars = [(
        "SDKROOT".to_owned(),
        "$ROOT/external/macos_sdk/sysroot".to_owned(),
    )];
    let env = expand_root(vars.into_iter(), Path::new("/exec"));
    assert_eq!(
        env.get("SDKROOT").map(String::as_str),
        Some("/exec/external/macos_sdk/sysroot")
    );
}

#[test]
fn link_args_carry_no_rpath() {
    let lib = Path::new("/abs/lib");
    for static_dir in [None, Some(Path::new("/scratch/static"))] {
        let args = mkexe_command("cc -o", lib, static_dir);
        assert!(!args.contains("rpath"), "{args}");
    }
}

#[test]
fn prefix_map_encodes_separators() {
    assert_eq!(
        path_prefix_map(&[
            ("/dx/scratch".to_owned(), "/c=d".into()),
            ("/dx/root".to_owned(), "/a:b".into()),
        ]),
        "/dx/scratch=/c%+d:/dx/root=/a%.b"
    );
}

#[test]
fn the_msvc_env_prefers_static_zstd_and_maps_paths_of_c_code() {
    let mut env = BTreeMap::from(
        [
            ("DX_OCAML_MSVC_CL", "clang-cl"),
            ("LIB", "sdk"),
            ("PATH", "C:\\r/a;C:\\r/b"),
            ("TMP", "old"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned())),
    );
    msvc_env(
        &mut env,
        &[("/dx/root".to_owned(), "C:\\r".into())],
        Path::new("scratch"),
        "cmd.exe",
        Path::new("static"),
    );
    let expected = [
        ("COMSPEC", "cmd.exe"),
        (
            "DX_OCAML_MSVC_CL",
            "clang-cl /clang:-ffile-prefix-map=C:\\r=/dx/root",
        ),
        ("LIB", "static;sdk"),
        ("PATH", "C:\\r\\a;C:\\r\\b"),
        ("TEMP", "scratch"),
        ("TMP", "scratch"),
    ];
    assert!(
        env.iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .eq(expected),
        "{env:?}"
    );
}

#[cfg(unix)]
#[test]
fn the_resolved_compiler_tree_maps_to_its_path_below_the_root() {
    let base = dx_test_scratch::tempdir("dx_dune_test-");
    let base = fs::canonicalize(base.path()).unwrap();
    let real = base.join("output_base/external/ocaml");
    let root = base.join("execroot");
    dx_test_scratch::write_file(&real, "bin/ocamlopt.opt", "");
    fs::create_dir_all(root.join("external/ocaml/bin")).unwrap();
    std::os::unix::fs::symlink(
        real.join("bin/ocamlopt.opt"),
        root.join("external/ocaml/bin/ocamlopt.opt"),
    )
    .unwrap();
    let prefixes = path_prefixes(
        &root,
        Path::new("/scratch"),
        Path::new("external/ocaml/bin"),
    )
    .unwrap();
    assert_eq!(
        c_prefix_flags("-ffile-prefix-map", &prefixes),
        format!(
            " -ffile-prefix-map={}=/dx/root -ffile-prefix-map=/scratch=/dx/scratch -ffile-prefix-map={}=/dx/root/external/ocaml -ffile-prefix-map={}=/dx/root/external/ocaml",
            root.display(),
            root.join("external/ocaml").display(),
            real.display()
        )
    );
}

#[cfg(unix)]
#[test]
fn every_configuration_of_the_c_command_maps_to_one_output_directory() {
    let root = Path::new("/execroot");
    let command = "/execroot/bazel-out/k8-ST-1/bin/llvm/clang -resource-dir /execroot/bazel-out/k8-ST-1/bin/include --sysroot=/execroot/bazel-out/k8-exec/bin/sysroot -I/execroot/external/zlib";
    assert_eq!(
        c_prefix_flags("-ffile-prefix-map", &output_prefixes(root, command)),
        " -ffile-prefix-map=/execroot/bazel-out/k8-ST-1/bin=/dx/root/bazel-out/bin -ffile-prefix-map=/execroot/bazel-out/k8-exec/bin=/dx/root/bazel-out/bin"
    );
}

#[cfg(unix)]
#[test]
fn a_scratch_below_a_linked_temp_directory_has_its_resolved_path() {
    let base = dx_test_scratch::tempdir("dx_dune_test-");
    let real = fs::canonicalize(base.path()).unwrap().join("real");
    let alias = base.path().join("alias");
    fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, &alias).unwrap();
    let scratch = scratch_in(&alias).unwrap();
    let path = scratch.path().to_owned();
    assert_eq!(path.parent(), Some(real.as_path()));
    assert!(path.is_dir());
    drop(scratch);
    assert!(!path.exists());
}

#[test]
fn a_dune_workspace_file_of_the_tree_is_never_replaced() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    let own = scratch.path().join("dune-workspace");
    fs::write(&own, "(lang dune 3.0)\n").unwrap();
    let _error = fix_library_default(scratch.path()).expect_err("expected an error");
    assert_eq!(fs::read_to_string(&own).unwrap(), "(lang dune 3.0)\n");
}

#[test]
fn a_vendored_package_loses_vendored_dirs_and_the_workspaces_own_package_keeps_it() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    let text = "(vendored_dirs vendor)\n";
    let after_build = |state: &str| {
        let error = build_without_dune(scratch.path());
        assert!(error.contains("no-such-dune"), "{state}: {error}");
        fs::read_to_string(scratch.path().join("dune")).unwrap()
    };
    dx_test_scratch::write_file(scratch.path(), "dune", text);
    assert_eq!(after_build("own"), text);
    dx_test_scratch::write_file(scratch.path(), "p/dune-project", "(lang dune 3.0)\n");
    assert_eq!(after_build("vendored"), "");
}

#[test]
fn packages_that_are_part_of_ocaml_are_found_after_those_of_the_deps() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    let dir = scratch.path().join("standard");
    let mut env = BTreeMap::from([("OCAMLPATH".to_owned(), "deps".to_owned())]);
    add_standard_packages(&mut env, &dir).unwrap();
    let dirs: Vec<_> = std::env::split_paths(&env["OCAMLPATH"]).collect();
    assert_eq!(dirs, [Path::new("deps"), dir.as_path()]);
    assert!(dir.join("bytes/META").is_file());
    let mut alone = BTreeMap::new();
    add_standard_packages(&mut alone, &dir).unwrap();
    assert_eq!(alone["OCAMLPATH"], dir.to_string_lossy());
}

#[test]
fn the_shell_is_found_as_bash_and_sh() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    dx_test_scratch::write_file(scratch.path(), "pinned", "shell");
    let dir = scratch.path().join("shell");
    let mut env = BTreeMap::from([("PATH".to_owned(), "tools".to_owned())]);
    add_shell(&mut env, &dir, &scratch.path().join("pinned")).unwrap();
    let dirs: Vec<_> = std::env::split_paths(&env["PATH"]).collect();
    assert_eq!(dirs, [Path::new("tools"), dir.as_path()]);
    for name in ["bash", "sh"] {
        assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), "shell");
    }
}

fn build_without_dune(dir: &Path) -> String {
    build_library(dir, dir, &BTreeMap::new(), "1", "no-such-dune", "p")
        .expect_err("there is no dune to run")
}

#[test]
fn dune_runs_whatever_the_package_has_under_the_name_dune() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    let dune = scratch.path().join("dune");
    let runs_dune = |state: &str| {
        let error = build_without_dune(scratch.path());
        assert!(error.contains("no-such-dune"), "{state}: {error}");
    };
    runs_dune("absent");
    fs::create_dir_all(&dune).unwrap();
    runs_dune("folder");
    fs::remove_dir(&dune).unwrap();
    dx_test_scratch::write_file(scratch.path(), "p/dune-project", "(lang dune 3.0)\n");
    fs::write(&dune, b"; caf\xe9\n(vendored_dirs vendor)\n").unwrap();
    runs_dune("latin1");
    assert!(
        !fs::read_to_string(&dune).unwrap().contains("vendored_dirs"),
        "a Latin-1 file still loses its vendored_dirs"
    );
}

#[cfg(unix)]
#[test]
fn a_dune_file_it_cannot_read_stops_the_build_and_names_the_package() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    dx_test_scratch::write_file(scratch.path(), "p/dune-project", "(lang dune 3.0)\n");
    std::os::unix::fs::symlink("dune", scratch.path().join("dune")).unwrap();
    let error = build_without_dune(scratch.path());
    assert!(
        error.starts_with("ocaml_dune_library p: cannot read the package's dune file: "),
        "{error}"
    );
}

#[test]
fn every_listed_file_dune_did_not_build_is_named_unless_it_is_optional() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    let root = scratch.path();
    dx_test_scratch::write_file(root, "install/lib/p/p.cmxa", "built");
    let pair = |name: &str| (name.to_owned(), format!("out/{name}"));
    let archives = [pair("p.cmxa"), pair("p.a"), pair("q.cmxa")];
    let stubs = [pair("libtypo_stubs.a")];
    let install = |optional: &[String]| {
        install_library(
            root,
            &root.join("install"),
            &Installed {
                archives: &archives,
                optional,
                package: "p",
                shared: &[],
                stubs: &stubs,
                tree: "tree",
            },
            &|_, _| Ok(()),
        )
    };
    assert_eq!(
        install(&[]).unwrap_err(),
        "ocaml_dune_library p: dune built no q.cmxa, libtypo_stubs.a; correct the names in libraries and stubs, or list what dune may skip in optional_libraries"
    );
    install(&["q.cmxa".to_owned(), "libtypo_stubs.a".to_owned()]).unwrap();
}

#[test]
fn typed_trees_are_found_at_every_depth() {
    let scratch = dx_test_scratch::tempdir("dx_dune_test-");
    let base = scratch.path();
    for name in ["a.cmt", "a.ml", "a.cmx", "sub/b.cmti", "sub/b.cmi"] {
        dx_test_scratch::write_file(base, name, "");
    }
    assert_eq!(
        typed_trees(base).expect("trees"),
        [base.join("a.cmt"), base.join("sub/b.cmti")]
    );
}
