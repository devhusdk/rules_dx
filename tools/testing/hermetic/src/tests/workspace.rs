use super::{fake_elf, fixture_session, runfiles_manifest};
#[cfg(unix)]
use crate::constants::LEAKS_PACKAGE;
#[cfg(unix)]
use crate::probes::leaks_build_host;
#[cfg(unix)]
use crate::startup::remove_root;
use crate::workspace::{
    accepted_licenses, bazel_real, consumer_build, find_bazelisk, git, materialize, read_head,
    relocatable, without_license_tags,
};
#[cfg(unix)]
use crate::workspace::{copy, executable, write};
#[cfg(unix)]
use dx_adopt::user_patches::MODULES;
use dx_path::host::Os;
#[cfg(unix)]
use std::fs::Permissions;
use std::path::{Path, PathBuf};
use std::{env, fs};

#[cfg(unix)]
#[test]
fn the_consumer_materializes_from_dx_init() {
    let manifest = runfiles_manifest();
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let workspace = dir.path().join(&manifest.workspace_dir);
    let source = dir.path().join("rules dx source");
    materialize(&manifest, &workspace, &source, "cc").unwrap();
    let module = fs::read_to_string(workspace.join("MODULE.bazel")).unwrap();
    assert!(
        module.contains("include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")"),
        "{module}"
    );
    let patches = workspace.join("third_party/rules_dx");
    let include = fs::read_to_string(patches.join("rules_dx.MODULE.bazel")).unwrap();
    for name in ["rules_python", "rules_swift", "llvm", "apple_support"] {
        assert!(
            include.contains(&format!("module_name = \"{name}\"")),
            "{include}"
        );
    }
    let mut checked = 0usize;
    for known in MODULES {
        if !include.contains(&format!("module_name = \"{}\"", known.name)) {
            assert!(known.opt_in, "{} is missing from {include}", known.name);
            continue;
        }
        for patch in known.patches {
            let written = patches.join(format!("{}.{}", known.name, patch.file));
            assert!(written.is_file(), "{written:?}");
            checked += 1;
        }
    }
    assert!(checked > 0, "no source patch was checked: {include}");
    for needle in [
        "module(name = \"hermetic_consumer\")",
        "bazel_dep(name = \"rules_dx\", repo_name = \"my_dx\", version = ",
        "bazel_dep(name = \"googletest\", version = \"1.18.0\")",
        format!("path = \"{}\",", source.display()).as_str(),
    ] {
        assert!(
            module.contains(needle),
            "MODULE.bazel lacks {needle}: {module}"
        );
    }
    assert!(
        !workspace.join(".dx/pins").exists(),
        "dx init writes no version pin"
    );
    assert_eq!(
        fs::read(workspace.join(".bazelversion")).unwrap(),
        fs::read(&manifest.bazelversion).unwrap()
    );
    for entry in &manifest.files {
        let (src, dest) = (&entry.0, &entry.1);
        let original = fs::read(src).unwrap();
        let want_bytes = if dest.ends_with("BUILD.bazel") {
            consumer_build(&String::from_utf8(original).unwrap(), "my_dx").into_bytes()
        } else {
            original
        };
        let got_bytes = fs::read(workspace.join(dest)).unwrap();
        if dest == ".bazelrc" || dest == "BUILD.bazel" {
            let want_text = String::from_utf8(want_bytes).unwrap();
            let got_text = String::from_utf8(got_bytes).unwrap();
            assert!(
                got_text.contains(want_text.trim_end()),
                "{dest} keeps its source: {got_text}"
            );
        } else {
            assert_eq!(got_bytes, want_bytes, "{dest} is derived from its source");
        }
    }
    assert_eq!(
        fs::read_to_string(workspace.join(LEAKS_PACKAGE).join("BUILD.bazel")).unwrap(),
        leaks_build_host(Os::host(), "cc")
    );
}

#[test]
fn materialize_reports_each_missing_input() {
    let real = runfiles_manifest();
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let source = Path::new("/src");
    let blocked = dir.path().join("file");
    fs::write(&blocked, "").unwrap();
    let blocked_err = materialize(&real, &blocked.join("ws"), source, "cc").unwrap_err();
    let mut missing = real.clone();
    missing.dx = dir.path().join("no-dx");
    let missing_err = materialize(&missing, &dir.path().join("a"), source, "cc").unwrap_err();
    let mut failing = real.clone();
    failing.dx = dx_testing::sidecar_tool(&dir.path().join("failing-dx"), "", "", 1);
    let failing_err = materialize(&failing, &dir.path().join("b"), source, "cc").unwrap_err();
    let mut silent = real.clone();
    silent.dx = dx_testing::sidecar_tool(&dir.path().join("silent-dx"), "", "", 0);
    let silent_err = materialize(&silent, &dir.path().join("c"), source, "cc").unwrap_err();
    let mut no_fragment = real;
    no_fragment.module_fragment = Some(dir.path().join("no-fragment"));
    let fragment_err = materialize(&no_fragment, &dir.path().join("d"), source, "cc").unwrap_err();
    let not_found = fs::read(dir.path().join("no-fragment")).unwrap_err();
    let not_a_dir = fs::create_dir_all(blocked.join("ws")).unwrap_err();
    let no_program = dx_testing::run(&missing.dx, &[], &[]).unwrap_err();
    let exit_1 = dx_testing::run(&failing.dx, &[], &[]).unwrap().status;
    assert_eq!(
        [
            blocked_err,
            missing_err,
            failing_err,
            silent_err,
            fragment_err
        ],
        [
            format!(
                "cannot create {}: {not_a_dir}",
                blocked.join("ws").display()
            ),
            format!("cannot run dx init: {no_program}"),
            format!("dx init failed ({exit_1})"),
            format!("dx init wrote no MODULE.bazel: {not_found}"),
            format!(
                "cannot read {}: {not_found}",
                dir.path().join("no-fragment").display()
            ),
        ]
    );
}

#[test]
fn bazel_real_prefers_the_wrapper_line_then_the_first_path_entry() {
    assert_eq!(
        bazel_real("BAZELISK_SKIP_WRAPPER=true\r\nBAZEL_REAL=C:\\q\\bazel.exe\r\n").unwrap(),
        PathBuf::from("C:\\q\\bazel.exe")
    );
    assert_eq!(
        bazel_real("Path=/q/bazelisk/bin;C:\\Windows\r\nBAZELISK_SKIP_WRAPPER=true\r\n").unwrap(),
        Path::new("/q/bazelisk/bin").join(dx_path::host::host_filename("bazel"))
    );
    for printed in [
        "BAZELISK_SKIP_WRAPPER=true\n",
        "BAZEL_REAL=\nPATH=\n",
        "PATH=;C:\\Windows\n",
    ] {
        assert_eq!(
            bazel_real(printed).unwrap_err(),
            "bazelisk --print_env printed neither BAZEL_REAL nor PATH"
        );
    }
}

fn fake_pe(characteristics: u16) -> Vec<u8> {
    let mut head = b"MZ".to_vec();
    head.resize(0x3c, 0);
    head.extend_from_slice(&0x40u32.to_le_bytes());
    head.extend_from_slice(b"PE\0\0");
    head.resize(0x40 + 22, 0);
    head.extend_from_slice(&characteristics.to_le_bytes());
    head
}

#[test]
fn relocatable_rejects_only_a_pe_with_stripped_relocations() {
    assert!(!relocatable(&fake_pe(0x23)));
    assert!(relocatable(&fake_pe(0x22)));
    assert!(relocatable(&fake_elf()));
    assert!(relocatable(b"MZ"));
    assert!(relocatable(&fake_pe(0x23)[..0x40 + 22]));
}

#[test]
fn read_head_reads_at_most_a_page() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let file = dir.path().join("bazel.exe");
    fs::write(&file, vec![0u8; 5000]).unwrap();
    assert_eq!(read_head(&file).unwrap().len(), 4096);
    let missing = dir.path().join("missing.exe");
    assert_eq!(
        read_head(&missing).unwrap_err(),
        format!(
            "cannot read {}: {}",
            missing.display(),
            fs::read(&missing).unwrap_err()
        )
    );
}

#[test]
fn git_reports_clean_dirty_and_failing_trees() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let _unused2 = git(dir.path(), &["init", "-q"]).unwrap();
    assert_eq!(git(dir.path(), &["status", "--porcelain"]).unwrap(), "");
    fs::write(dir.path().join("new"), "").unwrap();
    assert_eq!(
        git(dir.path(), &["status", "--porcelain"]).unwrap(),
        "?? new"
    );
    let err = git(dir.path(), &["rev-parse", "--verify", "HEAD"]).unwrap_err();
    assert_eq!(
        err,
        "git [\"rev-parse\", \"--verify\", \"HEAD\"] failed: fatal: Needed a single revision"
    );
}

#[test]
fn bazelisk_comes_from_the_override_then_path() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(second.join("bazelisk")).unwrap();
    fs::write(
        second.join(dx_path::host::host_filename("bazel")),
        fake_elf(),
    )
    .unwrap();
    let path = env::join_paths([first.as_path(), Path::new(""), second.as_path()])
        .unwrap()
        .into_string()
        .unwrap();
    let chosen = dir.path().join("chosen");
    fs::write(&chosen, fake_elf()).unwrap();
    assert_eq!(
        find_bazelisk(Os::host(), Some(&chosen.to_string_lossy()), &path).unwrap(),
        chosen
    );
    assert_eq!(
        find_bazelisk(Os::host(), Some(""), &path).unwrap(),
        second.join(dx_path::host::host_filename("bazel"))
    );
    let bazelisk = first.join(dx_path::host::host_filename("bazelisk"));
    fs::write(&bazelisk, fake_elf()).unwrap();
    assert_eq!(find_bazelisk(Os::host(), None, &path).unwrap(), bazelisk);
    let err = find_bazelisk(Os::host(), None, "").unwrap_err();
    assert_eq!(
        err,
        "no native bazelisk: set DX_HERMETIC_BAZELISK or put bazelisk on PATH"
    );
}

#[test]
fn bazelisk_adds_the_executable_suffix_only_on_windows() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let chosen = dir.path().join("chosen");
    fs::write(&chosen, fake_elf()).unwrap();
    let exe = dir.path().join("chosen.exe");
    fs::write(&exe, fake_elf()).unwrap();
    let text = chosen.to_string_lossy().into_owned();
    assert_eq!(find_bazelisk(Os::Windows, Some(&text), "").unwrap(), exe);
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(find_bazelisk(os, Some(&text), "").unwrap(), chosen);
    }
}

#[test]
fn bazelisk_refuses_wrapper_scripts() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let wrapper = dir.path().join(dx_path::host::host_filename("bazel"));
    fs::write(&wrapper, "#!/usr/bin/env bash\nexec bazelisk \"$@\"\n").unwrap();
    let err = find_bazelisk(Os::host(), Some(&wrapper.to_string_lossy()), "").unwrap_err();
    assert_eq!(
        err,
        format!(
            "DX_HERMETIC_BAZELISK {} is not a native bazelisk binary; a wrapper script would run outside the isolation",
            wrapper.display()
        )
    );
    let path = dir.path().to_string_lossy().into_owned();
    let _error6 = find_bazelisk(Os::host(), None, &path).expect_err("expected an error");
    let mach_o = dir.path().join("mach-o");
    fs::write(
        &mach_o,
        [
            0xcf, 0xfa, 0xed, 0xfe, 12, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
    )
    .unwrap();
    assert_eq!(
        find_bazelisk(Os::host(), Some(&mach_o.to_string_lossy()), "").unwrap(),
        mach_o
    );
    let missing = dir.path().join("missing");
    let _error7 = find_bazelisk(Os::host(), Some(&missing.to_string_lossy()), "")
        .expect_err("expected an error");
    let real = dir
        .path()
        .join("real")
        .join(dx_path::host::host_filename("bazel"));
    fs::create_dir_all(real.parent().unwrap()).unwrap();
    fs::write(&real, fake_elf()).unwrap();
    let both = env::join_paths([Path::new(&path), real.parent().unwrap()])
        .unwrap()
        .into_string()
        .unwrap();
    assert_eq!(find_bazelisk(Os::host(), None, &both).unwrap(), real);
}

#[cfg(unix)]
#[test]
fn file_helpers_create_parents_and_name_the_failing_path() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let target = dir.path().join("a/b/c.txt");
    write(&target, "hi").unwrap();
    copy(&target, &dir.path().join("d/e.txt")).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("d/e.txt")).unwrap(),
        "hi"
    );
    executable(&target).unwrap();
    assert_eq!(
        target.metadata().unwrap().permissions().mode() & 0o777,
        0o755
    );
    let failures = [
        write(&target.join("x"), "").unwrap_err(),
        write(&dir.path().join("a"), "").unwrap_err(),
        copy(&dir.path().join("none"), &dir.path().join("f")).unwrap_err(),
        copy(&target, &target.join("x")).unwrap_err(),
        write(Path::new("/"), "").unwrap_err(),
        copy(&target, Path::new("/")).unwrap_err(),
        executable(&dir.path().join("none")).unwrap_err(),
    ];
    let not_found = fs::read(dir.path().join("none")).unwrap_err();
    let file_in_the_way = fs::create_dir_all(&target).unwrap_err();
    let is_dir = fs::write(dir.path().join("a"), "").unwrap_err();
    let (none, root) = (dir.path().join("none"), Path::new("/"));
    assert_eq!(
        failures,
        [
            format!("cannot create {}: {file_in_the_way}", target.display()),
            format!("cannot write {}: {is_dir}", dir.path().join("a").display()),
            format!(
                "cannot copy {} to {}: {not_found}",
                none.display(),
                dir.path().join("f").display()
            ),
            format!("cannot create {}: {file_in_the_way}", target.display()),
            format!("cannot write /: {}", fs::write(root, "").unwrap_err()),
            format!(
                "cannot copy {} to /: {}",
                target.display(),
                fs::copy(&target, root).unwrap_err()
            ),
            format!("cannot mark {} executable: {not_found}", none.display()),
        ]
    );
}

#[cfg(unix)]
#[test]
fn remove_root_clears_read_only_trees_without_following_links() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep"), "").unwrap();
    fs::set_permissions(&outside, Permissions::from_mode(0o500)).unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(root.join("ro/inner")).unwrap();
    fs::write(root.join("ro/inner/file"), "").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("ro/link")).unwrap();
    for path in [root.join("ro/inner"), root.join("ro")] {
        fs::set_permissions(&path, Permissions::from_mode(0o500)).unwrap();
    }
    assert!(remove_root(&root));
    assert!(!root.exists());
    assert_eq!(
        outside.metadata().unwrap().permissions().mode() & 0o777,
        0o500
    );
    assert!(remove_root(&dir.path().join("never made")));
    fs::set_permissions(&outside, Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn consumer_build_keeps_targets_and_drops_repository_only_statements() {
    let original = "load(\"@rules_dx//cc:defs.bzl\", \"cc_test\")\nload(\"//core/quality:fixtures.bzl\", \"real_source_target\")\n\npackage(default_visibility = [\"//:__subpackages__\"])\n\nexports_files(\n    [\"a.cc\"],\n    visibility = [\"//x:__pkg__\"],\n)\n\ncc_test(\n    name = \"t\",\n    srcs = [\"a.cc\"],\n    visibility = [\"//:__subpackages__\"],\n)\n\nreal_source_target(\n    name = \"corpus_starlark\",\n    starlark_srcs = [\"BUILD.bazel\"],\n)\n";
    assert_eq!(
        consumer_build(original, "my_dx"),
        "load(\"@my_dx//cc:defs.bzl\", \"cc_test\")\n\ncc_test(\n    name = \"t\",\n    srcs = [\"a.cc\"],\n)\n"
    );
}

#[test]
fn consumer_build_keeps_a_public_default_visibility() {
    let original = "_PUBLIC = [\"//visibility:public\"]\n\npackage(default_visibility = _PUBLIC)\n";
    assert_eq!(consumer_build(original, "my_dx"), original);
}

#[test]
fn accepted_licenses_reads_the_fragment_tags() {
    let fragment = "dx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\ndx_licenses.accept(ids = [\"a\", \"b-c\"])\n";
    assert_eq!(accepted_licenses(fragment), ["a", "b-c"]);
    assert_eq!(
        accepted_licenses("msvc = use_extension(\"x\", \"msvc\")\n"),
        Vec::<String>::new()
    );
}

#[test]
fn without_license_tags_drops_the_license_declarations() {
    let fragment = "dx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\ndx_licenses.accept(ids = [\"a\"])\nnpm = 1\n";
    assert_eq!(without_license_tags(fragment), "npm = 1\n");
}

#[test]
fn bazel_bin_links_an_exe_on_windows_and_writes_a_script_elsewhere() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-bazel-bin-");
    let mut session = fixture_session();
    session.root = dir.path().to_path_buf();
    session.bazel = dir.path().join("real-bazel");
    fs::write(&session.bazel, "bazel").unwrap();
    let output_root = dir.path().join("out");
    let windows_bin = session.bazel_bin(Os::Windows, &output_root).unwrap();
    assert_eq!(
        fs::read_to_string(windows_bin.join("bazel.exe")).unwrap(),
        "bazel"
    );
    assert!(!windows_bin.join("bazel").exists());
    for os in [Os::Linux, Os::Macos] {
        let bin = session.bazel_bin(os, &output_root).unwrap();
        let script = fs::read_to_string(bin.join("bazel")).unwrap();
        assert_eq!(
            script,
            format!(
                "#!/bin/sh\nexec '{}' '--nosystem_rc' '--output_user_root={}' \"$@\"\n",
                session.bazel.display(),
                output_root.display()
            ),
            "{os:?}"
        );
    }
}
