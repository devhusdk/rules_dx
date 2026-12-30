use crate::launch::{
    Item, Plan, arguments, child_env, command, descriptor_candidates, descriptor_keys,
    descriptor_path, exec_path_copy, invoked_path, multicall, parse, plan, run, run_with,
    shell_path,
};
use core::slice;
use dx_path_resolve::Resolver;
use dx_testing::CommandExt as _;
use std::env::{current_dir, join_paths, split_paths};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

fn stub_program(dir: &Path, mode: &str) -> String {
    dx_testing::stub_tool(dir, mode)
        .file_name()
        .expect("stub file name")
        .to_string_lossy()
        .into_owned()
}

fn launcher(app: &Path) -> Command {
    dx_testing::copy_executable(&dx_testing::env_file("DX_EXEC_LAUNCHER"), app);
    Command::new(app)
}

const GOOD: &str = "program=_main/bin/php\narg=-n\narg=-d\narg=memory_limit=64M\npath=_main/x.phar\nprefixed=auto_prepend_file=\t_main/t.php/vendor/autoload.php\nenv_flag=--log-junit\tXML_OUTPUT_FILE\n";

const VERBS: &str =
    "program=x\nverb=update\nverb=fix\narg=-c\ndefault_arg=-mode\ndefault_arg=diff\n";

#[test]
fn parses_a_good_descriptor() {
    let parsed = parse(GOOD).unwrap();
    assert_eq!(parsed.program, "_main/bin/php");
    assert_eq!(parsed.items.len(), 6);
    assert_eq!(
        parsed.items[4],
        Item::Prefixed(
            "auto_prepend_file=".to_owned(),
            "_main/t.php/vendor/autoload.php".to_owned()
        )
    );
    assert_eq!(
        parsed.items[5],
        Item::EnvFlag("--log-junit".to_owned(), "XML_OUTPUT_FILE".to_owned())
    );
}

#[test]
fn rejects_bad_descriptors() {
    let cases = [
        "version=1\nprogram=x\n",
        "",
        "program=x\nprogram=y\n",
        "program=\n",
        "program=x\nbogus=1\n",
        "program=x\npath=\n",
        "program=x\nprefixed=a b\n",
        "program=x\nprefixed=a\t\n",
        "program=x\nprefixed=a\tb\tc\n",
        "program=x\ncwd=a\n",
        "program=x\ncwd=a\t\n",
        "program=x\nenv_flag=\tVAR\n",
        "program=x\nenv_flag=--f\n",
        "program=x\nunset=\n",
        "program=x\nunset=A=B\n",
        "program=x\nenv=A\n",
        "program=x\nenv=\tv\n",
        "program=x\nenv=A=B\tv\n",
        "program=x\nenv_dir=A\n",
        "program=x\nenv_shell_dir=A\n",
        "program=x\nenv_dir=\tk\n",
        "program=x\nenv_default=A\n",
        "program=x\nenv_save=A\n",
        "program=x\nenv_prepend=A\tlib\n",
        "program=x\nenv_prepend=\tlib\tk\n",
        "program=x\nenv_prepend=A\t\tk\n",
        "program=x\nenv_default=A=B\tv\n",
        "fail=\n",
        "fail=a\nfail=b\n",
        "program=x\nfail=a\n",
        "fail=a\narg=b\n",
        "program=x\nverb=\n",
        "program=x\nverb=a\tb\n",
        "program=x\ndefault_arg=-v\n",
        "fail=a\nverb=v\n",
        "script=\n",
        "script=a\nscript=b\n",
        "fail=a\nscript=b\n",
        "program=x\npath_dir=\n",
        "program=x\npath_dir=a\npath_dir=b\n",
        "path_dir=a\n",
    ];
    for case in cases {
        assert!(parse(case).is_err(), "accepted {case:?}");
    }
}

#[test]
fn keeps_literal_arguments_with_spaces_and_equals() {
    let parsed = parse("program=x\narg=-d a=b c='d'\n").unwrap();
    assert_eq!(parsed.items, [Item::Arg("-d a=b c='d'".to_owned())]);
}

#[test]
fn names_the_descriptor_beside_the_executable() {
    assert_eq!(
        descriptor_path(Path::new("out/app.exe")),
        PathBuf::from("out/app.launch")
    );
    assert_eq!(
        descriptor_path(Path::new("out/app.test.exe")),
        PathBuf::from("out/app.test.launch")
    );
    assert_eq!(
        descriptor_path(Path::new("out/app.run")),
        PathBuf::from("out/app.run.launch")
    );
    assert_eq!(
        descriptor_candidates(Path::new("out/app.run.EXE")),
        [
            PathBuf::from("out/app.run.launch"),
            PathBuf::from("out/app.run_upstream.launch")
        ]
    );
}

#[test]
fn falls_back_to_the_upstream_descriptor() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_upstream_");
    let dir = scratch.path().to_path_buf();
    fs::write(dir.join("app_upstream.launch"), "").unwrap();
    assert_eq!(
        descriptor_path(&dir.join("app.exe")),
        dir.join("app_upstream.launch")
    );
    fs::write(dir.join("app.launch"), "").unwrap();
    assert_eq!(
        descriptor_path(&dir.join("app.exe")),
        dir.join("app.launch")
    );
    assert_eq!(
        descriptor_path(&dir.join("other.exe")),
        dir.join("other.launch")
    );
}

#[test]
fn finds_the_exe_runfiles_for_an_extensionless_argv0() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_extensionless_");
    let dir = scratch.path().to_path_buf();
    let tree = dir.join("app.exe.runfiles");
    fs::create_dir_all(tree.join("_main")).unwrap();
    fs::write(dir.join("app.launch"), "").unwrap();
    assert_eq!(descriptor_path(&dir.join("app")), dir.join("app.launch"));
    let resolver = Resolver::for_executable(&dir.join("app")).unwrap();
    assert_eq!(resolver.env(), ("RUNFILES_DIR", tree.as_path()));
}

#[test]
fn names_the_runfiles_keys_of_the_descriptor() {
    assert_eq!(
        descriptor_keys(Path::new("bazel-out/k8-fastbuild-exec/bin/pkg/tools/app")),
        [
            "_main/pkg/tools/app.launch",
            "_main/pkg/tools/app_upstream.launch"
        ]
    );
    assert_eq!(
        descriptor_keys(Path::new(
            "/root/bazel-out/cfg/bin/external/repo+/pkg/app.exe"
        )),
        ["repo+/pkg/app.launch", "repo+/pkg/app_upstream.launch"]
    );
    assert_eq!(
        descriptor_keys(Path::new("bazel-out/cfg/bin/pkg/app.run")),
        [
            "_main/pkg/app.run.launch",
            "_main/pkg/app.run_upstream.launch"
        ]
    );
    assert_eq!(
        descriptor_keys(Path::new("bazel-out/cfg/bin/pkg/app.run.EXE")),
        [
            "_main/pkg/app.run.launch",
            "_main/pkg/app.run_upstream.launch"
        ]
    );
    assert_eq!(
        descriptor_keys(Path::new("out/pkg/app")),
        Vec::<String>::new()
    );
    assert_eq!(
        descriptor_keys(Path::new("bazel-out/cfg/bin")),
        Vec::<String>::new()
    );
}

#[test]
fn runs_from_the_descriptor_in_the_runfiles() {
    for (name, descriptor) in [
        ("app", "app.launch"),
        ("app.run", "app.run.launch"),
        ("wrapped", "wrapped_upstream.launch"),
    ] {
        let scratch =
            dx_test_scratch::scratch(&format!("exec_launcher_runfiles_descriptor_{name}_"))
                .unwrap();
        let dir = scratch.path().join("bazel-out/cfg/bin/pkg");
        let main = dir.join(format!("{name}.runfiles/_main"));
        fs::create_dir_all(main.join("pkg")).unwrap();
        let prog = stub_program(&main, "argc");
        fs::write(
            main.join("pkg").join(descriptor),
            format!("program=_main/{prog}\narg=one\n"),
        )
        .unwrap();
        let app = dir.join(dx_path::host::host_filename(name));
        let status = launcher(&app).arg("two").run_status().unwrap();
        assert_eq!(status.code(), Some(6i32), "{name}");
    }
}

fn expected_args(root: &Path, with_junit: bool) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-n".into(), "-d".into(), "memory_limit=64M".into()];
    args.push(root.join("x.phar").into_os_string());
    let mut prefixed = OsString::from("auto_prepend_file=");
    prefixed.push(root.join("t.php/vendor/autoload.php"));
    args.push(prefixed);
    if with_junit {
        args.push("--log-junit".into());
        args.push("/out/junit.xml".into());
    }
    args
}

fn slashed(args: &[OsString]) -> Vec<String> {
    args.iter()
        .map(|arg| dx_path::posix(Path::new(arg)))
        .collect()
}

#[test]
fn plans_from_a_runfiles_tree() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_tree_");
    let dir = scratch.path().to_path_buf();
    let tree = dir.join("app.runfiles");
    let main = tree.join("_main");
    fs::create_dir_all(main.join("bin")).unwrap();
    fs::create_dir_all(main.join("t.php/vendor")).unwrap();
    fs::write(main.join("bin/php"), "").unwrap();
    fs::write(main.join("x.phar"), "").unwrap();
    fs::write(main.join("t.php/vendor/autoload.php"), "").unwrap();
    let resolver = Resolver::for_executable(&dir.join("app.exe")).unwrap();
    assert_eq!(resolver.env(), ("RUNFILES_DIR", tree.as_path()));
    let descriptor = parse(GOOD).unwrap();

    let none = plan(&resolver, &descriptor, &|_| None).unwrap();
    assert_eq!(none.program, main.join("bin/php"));
    assert_eq!(slashed(&none.args), slashed(&expected_args(&main, false)));

    let empty = plan(&resolver, &descriptor, &|_| Some(OsString::new())).unwrap();
    assert_eq!(slashed(&empty.args), slashed(&expected_args(&main, false)));

    let junit = plan(&resolver, &descriptor, &|name| {
        (name == "XML_OUTPUT_FILE").then(|| OsString::from("/out/junit.xml"))
    })
    .unwrap();
    assert_eq!(slashed(&junit.args), slashed(&expected_args(&main, true)));
}

#[test]
fn a_cwd_item_puts_the_working_directory_between_its_literals() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_cwd_");
    let main = scratch.path().join("app.runfiles/_main");
    fs::create_dir_all(&main).unwrap();
    fs::write(main.join("prog"), "").unwrap();
    let resolver = Resolver::for_executable(&scratch.path().join("app.exe")).unwrap();
    let descriptor = parse("program=_main/prog\ncwd=-map=\t=.\n").unwrap();
    assert_eq!(
        descriptor.items,
        [Item::Cwd("-map=".to_owned(), "=.".to_owned())]
    );
    let mut want = OsString::from("-map=");
    want.push(current_dir().unwrap());
    want.push("=.");
    assert_eq!(
        plan(&resolver, &descriptor, &|_| None).unwrap().args,
        [want]
    );
}

#[test]
fn plans_from_a_manifest_with_a_tree_artifact() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_manifest_");
    let dir = scratch.path().to_path_buf();
    let store = dir.join("store");
    fs::create_dir_all(store.join("t.php/vendor")).unwrap();
    fs::write(store.join("php"), "").unwrap();
    fs::write(store.join("x.phar"), "").unwrap();
    fs::write(store.join("t.php/vendor/autoload.php"), "").unwrap();
    fs::write(
        dir.join("app.exe.runfiles_manifest"),
        format!(
            "_main/bin/php {}\n_main/x.phar {}\n_main/t.php {}\n",
            store.join("php").display(),
            store.join("x.phar").display(),
            store.join("t.php").display()
        ),
    )
    .unwrap();
    let resolver = Resolver::for_executable(&dir.join("app.exe")).unwrap();
    assert_eq!(
        resolver.env(),
        (
            "RUNFILES_MANIFEST_FILE",
            dir.join("app.exe.runfiles_manifest").as_path()
        )
    );
    let planned = plan(&resolver, &parse(GOOD).unwrap(), &|_| None).unwrap();
    assert_eq!(planned.program, store.join("php"));
    assert_eq!(
        slashed(&planned.args),
        slashed(&expected_args(&store, false))
    );
}

#[test]
fn names_a_missing_runfile() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_missing_");
    let dir = scratch.path().to_path_buf();
    let tree = dir.join("app.runfiles");
    fs::create_dir_all(tree.join("_main")).unwrap();
    let resolver = Resolver::for_executable(&dir.join("app.exe")).unwrap();
    let error = plan(&resolver, &parse(GOOD).unwrap(), &|_| None).unwrap_err();
    assert!(error.to_string().contains("_main/bin/php"), "{error}");
}

#[test]
fn runs_the_program_and_passes_the_exit_code() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_run_");
    let dir = scratch.path().to_path_buf();
    let main = dir.join("app.runfiles/_main");
    fs::create_dir_all(&main).unwrap();
    let prog = stub_program(&main, "argc");
    fs::write(
        dir.join("app.launch"),
        format!("program=_main/{prog}\narg=one\n"),
    )
    .unwrap();
    let status = launcher(&dir.join("app.exe"))
        .arg("two")
        .run_status()
        .unwrap();
    assert_eq!(status.code(), Some(6i32));
}

#[cfg(unix)]
#[test]
fn the_signal_that_ends_the_program_reaches_the_caller() {
    use std::os::unix::process::ExitStatusExt as _;
    let scratch = dx_test_scratch::tempdir("exec_launcher_signal_");
    let dir = scratch.path();
    let main = dir.join("app.runfiles/_main");
    fs::create_dir_all(&main).unwrap();
    dx_testing::copy_executable(&dx_testing::process_probe(), &main.join("probe"));
    fs::write(
        dir.join("app.launch"),
        "program=_main/probe\narg=--raise-signal=15\n",
    )
    .unwrap();
    let status = launcher(&dir.join("app")).run_status().unwrap();
    assert_eq!(status.signal(), Some(15i32), "{status}");
}

#[test]
fn names_a_program_that_cannot_start() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_not_a_program_");
    let dir = scratch.path();
    let main = dir.join("app.runfiles/_main");
    fs::create_dir_all(&main).unwrap();
    fs::write(main.join("prog.exe"), "").unwrap();
    fs::write(dir.join("app.launch"), "program=_main/prog.exe\n").unwrap();
    let out = launcher(&dir.join("app.exe")).run_output().unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(1i32), "{stderr}");
    assert!(stderr.starts_with("exec_launcher: cannot run "), "{stderr}");
    assert!(stderr.contains("prog.exe: "), "{stderr}");
}

#[test]
fn parses_unset_lines_apart_from_items() {
    let parsed = parse("program=x\nunset=QT_PLUGIN_PATH\n").unwrap();
    assert_eq!(parsed.unset, ["QT_PLUGIN_PATH"]);
    assert_eq!(parsed.items, Vec::<Item>::new());
}

#[test]
fn command_removes_unset_names_and_sets_runfiles() {
    let plan = Plan {
        args: Vec::new(),
        program: PathBuf::from("prog"),
    };
    let unset = ["QT_PLUGIN_PATH".to_owned()];
    let built = command(&plan, &unset, &[], ("RUNFILES_DIR", Path::new("/r")), &[]);
    assert!(
        built
            .get_envs()
            .any(|pair| pair == (OsStr::new("QT_PLUGIN_PATH"), None::<&OsStr>))
    );
    assert!(
        built
            .get_envs()
            .any(|pair| pair == (OsStr::new("RUNFILES_DIR"), Some(OsStr::new("/r"))))
    );
}

#[test]
fn command_drops_the_other_runfiles_variables() {
    let plan = Plan {
        args: Vec::new(),
        program: PathBuf::from("prog"),
    };
    let removed = |built: &Command, name: &str| {
        built
            .get_envs()
            .any(|pair| pair == (OsStr::new(name), None::<&OsStr>))
    };
    let tree = command(&plan, &[], &[], ("RUNFILES_DIR", Path::new("/r")), &[]);
    assert!(removed(&tree, "RUNFILES_MANIFEST_FILE"));
    assert!(removed(&tree, "RUNFILES_MANIFEST_ONLY"));
    assert!(!removed(&tree, "RUNFILES_DIR"));
    let manifest = command(
        &plan,
        &[],
        &[],
        ("RUNFILES_MANIFEST_FILE", Path::new("/m")),
        &[],
    );
    assert!(removed(&manifest, "RUNFILES_DIR"));
    assert!(!removed(&manifest, "RUNFILES_MANIFEST_FILE"));
}

#[test]
fn run_scrubs_unset_variables() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_unset_");
    let dir = scratch.path().to_path_buf();
    let main = dir.join("app.runfiles/_main");
    fs::create_dir_all(&main).unwrap();
    let prog = stub_program(&main, "env-set");
    fs::write(
        dir.join("app.launch"),
        format!(
            "program=_main/{prog}\narg=EXEC_LAUNCHER_UNSET_PROBE\nunset=EXEC_LAUNCHER_UNSET_PROBE\n"
        ),
    )
    .unwrap();
    let status = launcher(&dir.join("app.exe"))
        .env("EXEC_LAUNCHER_UNSET_PROBE", "1")
        .run_status()
        .unwrap();
    assert_eq!(status.code(), Some(0i32));
}

#[test]
fn parses_env_lines_apart_from_items() {
    let parsed = parse("program=x\nenv=MIX_HOME\tC:/a b\n").unwrap();
    assert_eq!(parsed.env, [("MIX_HOME".to_owned(), "C:/a b".to_owned())]);
    assert_eq!(parsed.items, Vec::<Item>::new());
}

#[test]
fn command_sets_descriptor_env() {
    let plan = Plan {
        args: Vec::new(),
        program: PathBuf::from("prog"),
    };
    let env = [("MIX_HOME".to_owned(), OsString::from("/h"))];
    let built = command(&plan, &[], &env, ("RUNFILES_DIR", Path::new("/r")), &[]);
    assert!(
        built
            .get_envs()
            .any(|pair| pair == (OsStr::new("MIX_HOME"), Some(OsStr::new("/h"))))
    );
}

#[test]
fn command_forwards_non_utf8_arguments() {
    let plan = Plan {
        args: Vec::new(),
        program: PathBuf::from("prog"),
    };
    let raw = dx_test_scratch::non_utf8_name("f", "o");
    let built = command(
        &plan,
        &[],
        &[],
        ("RUNFILES_DIR", Path::new("/r")),
        slice::from_ref(&raw),
    );
    assert_eq!(built.get_args().collect::<Vec<_>>(), [raw.as_os_str()]);
}

#[test]
fn parses_env_dir_and_env_default_lines() {
    let parsed =
        parse("program=x\nenv_dir=ERL_ROOTDIR\t_main/otp/bin/erl\nenv_default=HOME\t/tmp\n")
            .unwrap();
    assert_eq!(
        parsed.env_dir,
        [("ERL_ROOTDIR".to_owned(), "_main/otp/bin/erl".to_owned())]
    );
    assert_eq!(parsed.env_default, [("HOME".to_owned(), "/tmp".to_owned())]);
    assert_eq!(parsed.items, Vec::<Item>::new());
}

#[test]
fn env_default_applies_only_when_unset_or_empty() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_env_default_");
    let tree = scratch.path().to_path_buf();
    let resolver = Resolver::for_tree(&tree).unwrap();
    let descriptor = parse("program=x\nenv_default=HOME\t/fallback\n").unwrap();
    let unset = child_env(&resolver, &descriptor, &|_| None).unwrap();
    assert_eq!(unset, [("HOME".to_owned(), OsString::from("/fallback"))]);
    let empty = child_env(&resolver, &descriptor, &|_| Some(OsString::new())).unwrap();
    assert_eq!(empty, unset);
    let set = child_env(&resolver, &descriptor, &|_| Some(OsString::from("/h"))).unwrap();
    assert_eq!(set, Vec::<(String, OsString)>::new());
}

#[test]
fn env_dir_is_the_directory_of_the_runfiles_file() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_env_dir_");
    let tree = scratch.path().to_path_buf();
    fs::create_dir_all(tree.join("_main/otp/bin")).unwrap();
    fs::write(tree.join("_main/otp/bin/erl"), "").unwrap();
    let resolver = Resolver::for_tree(&tree).unwrap();
    let descriptor = parse("program=x\nenv_dir=ERL_ROOTDIR\t_main/otp/bin/erl\n").unwrap();
    let out = child_env(&resolver, &descriptor, &|_| None).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].0, "ERL_ROOTDIR");
    assert!(Path::new(&out[0].1).is_absolute());
    assert!(Path::new(&out[0].1).ends_with("_main/otp/bin"));
}

#[test]
fn env_shell_dir_survives_a_colon_separated_list() {
    for (path, expected) in [
        ("D:/bz/a b", "/proc/cygdrive/d/bz/a b"),
        ("/home/a", "/home/a"),
        ("/home/ab:/c", "/home/ab:/c"),
    ] {
        assert_eq!(shell_path(path), expected);
    }
    let scratch = dx_test_scratch::tempdir("exec_launcher_env_shell_dir_");
    let tree = scratch.path().to_path_buf();
    fs::create_dir_all(tree.join("_main/libraries/one")).unwrap();
    let resolver = Resolver::for_tree(&tree).unwrap();
    let descriptor = parse("program=x\nenv_shell_dir=LIBRARIES\t_main/libraries/one\n").unwrap();
    let out = child_env(&resolver, &descriptor, &|_| None).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].0, "LIBRARIES");
    let value = out[0].1.to_str().unwrap();
    assert!(
        value.starts_with('/') && value.ends_with("/_main/libraries") && !value.contains(':'),
        "{value}"
    );
}

#[test]
fn real_program_resolves_directory_links() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_real_program_");
    let tree = scratch.path().to_path_buf();
    fs::create_dir_all(tree.join("_main/real")).unwrap();
    fs::write(tree.join("_main/real/tool"), "").unwrap();
    dx_os_sys_core::fs::link_dir(&tree.join("_main/real"), &tree.join("_main/linked")).unwrap();
    let resolver = Resolver::for_tree(&tree).unwrap();
    let plain = parse("program=_main/linked/tool\n").unwrap();
    assert!(!plain.real_program);
    let real = parse("real_program=_main/linked/tool\n").unwrap();
    assert!(real.real_program);
    let planned = plan(&resolver, &real, &|_| None).unwrap();
    assert!(planned.program.ends_with("_main/real/tool"));
    assert_eq!(
        parse("program=a\nreal_program=b\n").unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[cfg(unix)]
#[test]
fn real_program_resolves_file_links() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_real_program_file_");
    let tree = scratch.path().to_path_buf();
    fs::create_dir_all(tree.join("_main/real")).unwrap();
    fs::write(tree.join("_main/real/tool"), "").unwrap();
    std::os::unix::fs::symlink(tree.join("_main/real/tool"), tree.join("_main/tool")).unwrap();
    let resolver = Resolver::for_tree(&tree).unwrap();
    let real = parse("real_program=_main/tool\n").unwrap();
    let planned = plan(&resolver, &real, &|_| None).unwrap();
    assert!(planned.program.ends_with("_main/real/tool"));
}

#[test]
fn finds_the_exec_path_copy_of_a_runfile() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_exec_path_");
    let root = scratch.path().to_path_buf();
    let tree = root.join("bazel-out/cfg/bin/pkg/app.exe.runfiles");
    fs::create_dir_all(&tree).unwrap();
    fs::create_dir_all(root.join("external/repo+/bin")).unwrap();
    fs::write(root.join("external/repo+/bin/tool.exe"), "").unwrap();
    fs::create_dir_all(root.join("pkg")).unwrap();
    fs::write(root.join("pkg/tool"), "").unwrap();
    let found = |source: &Path, key: &str| {
        exec_path_copy(source, key).map(|path| path.strip_prefix(&root).unwrap().to_path_buf())
    };
    assert_eq!(
        found(&tree, "repo+/bin/tool.exe"),
        Some(Path::new("external/repo+/bin/tool.exe").to_path_buf())
    );
    assert_eq!(
        found(&tree.join("MANIFEST"), "_main/pkg/tool"),
        Some(Path::new("pkg/tool").to_path_buf())
    );
    assert_eq!(found(&tree, "repo+/bin/missing.exe"), None);
    assert_eq!(found(&tree, "repo+"), None);
    assert_eq!(
        exec_path_copy(&root.join("out/app.runfiles"), "repo+/bin/tool.exe"),
        None
    );
}

#[test]
fn real_program_prefers_the_exec_path_copy_to_the_runfiles_copy() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_real_exec_path_");
    let root = scratch.path().to_path_buf();
    let tree = root.join("bazel-out/cfg/bin/pkg/app.exe.runfiles");
    fs::create_dir_all(tree.join("repo+/bin")).unwrap();
    fs::write(tree.join("repo+/bin/tool.exe"), "").unwrap();
    let resolver = Resolver::for_tree(&tree).unwrap();
    let real = parse("real_program=repo+/bin/tool.exe\n").unwrap();
    let unstaged = plan(&resolver, &real, &|_| None).unwrap();
    assert_eq!(
        unstaged.program,
        dx_path::without_verbatim(&tree.join("repo+/bin/tool.exe").canonicalize().unwrap())
    );
    fs::create_dir_all(root.join("external/repo+/bin")).unwrap();
    fs::write(root.join("external/repo+/bin/tool.exe"), "").unwrap();
    let staged = plan(&resolver, &real, &|_| None).unwrap();
    assert_eq!(
        staged.program,
        dx_path::without_verbatim(
            &root
                .join("external/repo+/bin/tool.exe")
                .canonicalize()
                .unwrap()
        )
    );
}

#[test]
fn a_fail_descriptor_prints_its_message_and_exits_2_without_runfiles() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_fail_");
    let dir = scratch.path().to_path_buf();
    fs::write(dir.join("stub.launch"), "fail=tool is unavailable here\n").unwrap();
    assert_eq!(
        parse("fail=tool is unavailable here\n")
            .unwrap()
            .fail
            .as_deref(),
        Some("tool is unavailable here")
    );
    assert_eq!(run(&dir.join("stub"), &[]).unwrap(), 2i32);
    assert_eq!(
        run(&dir.join("stub.exe"), &["--version".into()]).unwrap(),
        2i32
    );
}

#[test]
fn a_copy_without_a_descriptor_or_runfiles_names_the_missing_runfiles() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_bare_");
    let dir = scratch.path().to_path_buf();
    for name in ["qmllint", "qmllint.exe"] {
        let error = run_with(&dir.join(name), &[], || {
            Err(io::Error::from(io::ErrorKind::NotFound))
        })
        .unwrap_err()
        .to_string();
        assert!(error.starts_with("no runfiles beside "), "{error}");
    }
}

fn os(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

#[test]
fn parses_verbs_and_default_args_apart_from_items() {
    let parsed = parse(VERBS).unwrap();
    assert_eq!(parsed.verbs, ["update", "fix"]);
    assert_eq!(parsed.default_args, ["-mode", "diff"]);
    assert_eq!(parsed.items, [Item::Arg("-c".to_owned())]);
}

#[test]
fn arguments_without_verbs_put_the_user_last() {
    let parsed = parse("program=x\narg=-c\n").unwrap();
    assert_eq!(
        arguments(&parsed, os(&["-c"]), &os(&["fix", "a"])),
        os(&["-c", "fix", "a"])
    );
}

#[test]
fn arguments_put_a_named_verb_first_and_drop_the_defaults() {
    let parsed = parse(VERBS).unwrap();
    assert_eq!(
        arguments(&parsed, os(&["-c"]), &os(&["fix", "-mode", "fix"])),
        os(&["fix", "-c", "-mode", "fix"])
    );
}

#[test]
fn arguments_default_the_verb_and_keep_the_defaults() {
    let parsed = parse(VERBS).unwrap();
    assert_eq!(
        arguments(&parsed, os(&["-c"]), &os(&["pkg"])),
        os(&["update", "-c", "-mode", "diff", "pkg"])
    );
    assert_eq!(
        arguments(&parsed, os(&["-c"]), &[]),
        os(&["update", "-c", "-mode", "diff"])
    );
}

#[test]
fn run_places_the_named_verb_before_the_listed_arguments() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_verb_");
    let dir = scratch.path().to_path_buf();
    let main = dir.join("app.runfiles/_main");
    fs::create_dir_all(&main).unwrap();
    let prog = stub_program(&main, "verb-order");
    fs::write(
        dir.join("app.launch"),
        format!("program=_main/{prog}\nverb=update\nverb=fix\narg=-c\ndefault_arg=-d\n"),
    )
    .unwrap();
    let status = launcher(&dir.join("app.exe"))
        .args(["fix", "x"])
        .run_status()
        .unwrap();
    assert_eq!(status.code(), Some(7i32));
}

fn script_tree(name: &str, first_line: &str) -> (dx_test_scratch::TempDir, PathBuf, Resolver) {
    let scratch = dx_test_scratch::tempdir(&format!("exec_launcher_script_{name}_"));
    let main = scratch.path().join("_main");
    fs::create_dir_all(main.join("usr/bin")).unwrap();
    fs::write(main.join("usr/bin/bash.exe"), "").unwrap();
    fs::write(main.join("a.sh"), format!("{first_line}exit 1\n")).unwrap();
    let resolver = Resolver::for_tree(scratch.path()).unwrap();
    (scratch, main, resolver)
}

#[test]
fn a_script_runs_by_its_first_line_or_by_the_given_shell_with_its_options() {
    let given = "program=_main/usr/bin/bash.exe\nscript=_main/a.sh\narg=x\n";
    let cases: [(&str, &str, &[&str], &[&str]); 7] = [
        ("#!/bin/bash\n", "/bin/bash", &[], &[]),
        ("#! /bin/sh -e\r\n", "/bin/sh", &["-e"], &["-e"]),
        (
            "#!/bin/bash -e -u\n",
            "/bin/bash",
            &["-e", "-u"],
            &["-e", "-u"],
        ),
        ("#!/usr/bin/env bash\n", "/usr/bin/env", &["bash"], &[]),
        (
            "#!/usr/bin/env -S bash -eu\n",
            "/usr/bin/env",
            &["-S", "bash", "-eu"],
            &["-eu"],
        ),
        (
            "#!/usr/bin/env -Sbash -eu\n",
            "/usr/bin/env",
            &["-Sbash", "-eu"],
            &["-eu"],
        ),
        (
            "#!/usr/bin/env -S LC_ALL=C sh\n",
            "/usr/bin/env",
            &["-S", "LC_ALL=C", "sh"],
            &[],
        ),
    ];
    for (first_line, program, before, options) in cases {
        let (_scratch, main, resolver) = script_tree("plan", first_line);
        let script = dx_path::posix(&main.join("a.sh"));
        let expected = |words: &[&str]| {
            let mut args: Vec<String> = words.iter().map(|&word| word.to_owned()).collect();
            args.extend([script.clone(), "x".to_owned()]);
            args
        };
        let own = plan(
            &resolver,
            &parse("script=_main/a.sh\narg=x\n").unwrap(),
            &|_| None,
        )
        .unwrap();
        assert_eq!(own.program, Path::new(program), "{first_line}");
        assert_eq!(slashed(&own.args), expected(before), "{first_line}");
        let pinned = plan(&resolver, &parse(given).unwrap(), &|_| None).unwrap();
        assert_eq!(
            pinned.program,
            main.join("usr/bin/bash.exe"),
            "{first_line}"
        );
        assert_eq!(
            pinned.args,
            expected(options)
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>(),
            "{first_line}"
        );
    }
}

#[test]
fn a_script_whose_first_line_names_no_shell_is_refused() {
    for first_line in [
        "",
        "#!\n",
        "# bash\n",
        "#!/usr/bin/env python3\n",
        "#!/bin/zsh\n",
        "#!/usr/bin/fish\n",
    ] {
        let (_scratch, _main, resolver) = script_tree("refused", first_line);
        for text in [
            "script=_main/a.sh\n",
            "program=_main/usr/bin/bash.exe\nscript=_main/a.sh\n",
        ] {
            let error = plan(&resolver, &parse(text).unwrap(), &|_| None).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("a.sh: the first line must name bash or sh"),
                "{first_line:?}: {error}"
            );
        }
    }
}

#[test]
fn path_dir_puts_the_directory_of_a_runfile_first_on_the_path() {
    let (_scratch, main, resolver) = script_tree("path", "#!/bin/sh\n");
    let descriptor = parse("script=_main/a.sh\npath_dir=_main/usr/bin/bash.exe\n").unwrap();
    let inherited = [PathBuf::from("first"), PathBuf::from("second")];
    let joined = join_paths(&inherited).unwrap();
    let dirs = |path: Option<OsString>| {
        let out = child_env(&resolver, &descriptor, &|_| path.clone()).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, "PATH");
        split_paths(&out[0].1).collect::<Vec<_>>()
    };
    assert_eq!(dirs(None), [main.join("usr/bin")]);
    assert_eq!(dirs(Some(OsString::new())), [main.join("usr/bin")]);
    assert_eq!(
        dirs(Some(joined)),
        [
            main.join("usr/bin"),
            inherited[0].clone(),
            inherited[1].clone()
        ]
    );
}

const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;

#[test]
fn a_test_gets_its_scripts_as_files_and_keeps_every_other_link() {
    use crate::own_tree::{enter, symlink};

    let scratch = dx_test_scratch::tempdir("exec_launcher_own_tree_");
    let dir = |name: &str| {
        let path = scratch.path().join(name);
        fs::create_dir_all(&path).unwrap();
        path
    };
    let checkout = dir("checkout");
    let tree = dir("x.runfiles");
    let tmp = dir("tmp");
    let mut links = true;
    for (repo, name) in [
        ("_main", "test"),
        ("_main", "sourced.sh"),
        ("_main", "data.txt"),
        ("other+", "program"),
    ] {
        fs::write(checkout.join(name), name).unwrap();
        let runfile = dir(&format!("x.runfiles/{repo}")).join(name);
        if let Err(error) = symlink(&checkout.join(name), &runfile) {
            assert_eq!(error.raw_os_error(), Some(ERROR_PRIVILEGE_NOT_HELD));
            links = false;
            let _bytes = fs::copy(checkout.join(name), &runfile).unwrap();
        }
    }
    let resolver = Resolver::for_tree(&tree).unwrap();
    let copies = ["_main/test".to_owned()];
    let variables = |extra: &'static str, test_tree: &Path| {
        let test_dir = test_tree.as_os_str().to_owned();
        let tmp_dir = tmp.clone().into_os_string();
        move |name: &str| match name {
            "TEST_SRCDIR" => Some(test_dir.clone()),
            "TEST_TMPDIR" => Some(tmp_dir.clone()),
            other => (other == extra).then(|| OsString::from("set")),
        }
    };
    let run =
        |extra, test_tree: &Path| enter(&resolver, &copies, &variables(extra, test_tree)).unwrap();
    assert!(run("BUILD_WORKSPACE_DIRECTORY", &tree).is_none());
    assert!(run("", &checkout).is_none());
    if !links {
        assert!(
            run("", &tree).is_none(),
            "a tree of copies is used as it is"
        );
        return;
    }

    let first = run("", &tree).unwrap();
    let real = |key: &str| first.resolver.lookup(key).unwrap().canonicalize().unwrap();
    let own = first.resolver.source().canonicalize().unwrap();
    assert_eq!(real("_main/test"), own.join("_main/test"));
    assert_eq!(real("_main/sourced.sh"), own.join("_main/sourced.sh"));
    let kept = checkout.canonicalize().unwrap();
    assert_eq!(real("_main/data.txt"), kept.join("data.txt"));
    assert_eq!(real("other+/program"), kept.join("program"));

    let second = run("", &tree).unwrap();
    assert_ne!(first.resolver.source(), second.resolver.source());

    let inside = first.resolver.source().to_path_buf();
    let nested = enter(&first.resolver, &copies, &variables("", &inside)).unwrap();
    assert!(
        nested.is_none(),
        "a tree with its own scripts is not copied again"
    );
}

#[test]
fn multicall_runs_the_program_under_the_name_of_the_executable() {
    let exe = Path::new("bazel-out/fast/bin/ocaml/sys_cc/cl.exe");
    let command = multicall(
        exe,
        &["../../../../../bazel-out/opt/bin/tools/dx.exe".to_owned()],
        &[OsString::from("-c")],
    );
    assert_eq!(
        dx_path::posix(Path::new(command.get_program())),
        "bazel-out/opt/bin/tools/dx.exe"
    );
    let args: Vec<&OsStr> = command.get_args().collect();
    assert_eq!(
        args,
        [OsStr::new("--argv0"), exe.as_os_str(), OsStr::new("-c")]
    );
}

#[test]
fn a_bare_argv0_from_a_path_search_means_the_file_that_runs() {
    fn found() -> io::Result<PathBuf> {
        Ok(PathBuf::from("/tools/cl.exe"))
    }
    assert_eq!(
        invoked_path(Path::new("cl"), found).unwrap(),
        Path::new("/tools/cl.exe")
    );
    assert_eq!(
        invoked_path(Path::new("x/cl"), found).unwrap(),
        Path::new("x/cl")
    );
}

#[test]
fn multicall_runs_the_first_candidate_that_exists() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_candidates_");
    let tools = scratch.path().join("tools");
    fs::create_dir_all(&tools).unwrap();
    let program = tools.join("dx.exe");
    fs::write(&program, "").unwrap();
    let exe = scratch.path().join("drivers").join("cl.exe");
    let candidates =
        |names: &[&str]| -> Vec<String> { names.iter().map(|name| (*name).to_owned()).collect() };
    let chosen =
        |names: &[&str]| PathBuf::from(multicall(&exe, &candidates(names), &[]).get_program());
    assert_eq!(chosen(&["../absent/dx.exe", "../tools/dx.exe"]), program);
    assert_eq!(
        chosen(&["../absent/dx.exe", "../gone/dx.exe"]),
        scratch.path().join("absent").join("dx.exe")
    );
}

#[test]
fn a_multicall_descriptor_needs_no_runfiles() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_multicall_");
    let tools = scratch.path().join("tools");
    let drivers = scratch.path().join("drivers");
    fs::create_dir_all(&tools).unwrap();
    fs::create_dir_all(&drivers).unwrap();
    let program = stub_program(&tools, "argc");
    fs::write(
        drivers.join("cl.launch"),
        format!("multicall=../tools/{program}\n"),
    )
    .unwrap();
    let status = launcher(&drivers.join("cl.exe"))
        .arg("one")
        .run_output()
        .unwrap();
    assert_eq!(status.status.code(), Some(7i32), "{status:?}");
}

#[test]
fn env_prepend_adds_an_existing_directory_and_env_save_keeps_the_old_value() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_env_prepend_");
    let root = scratch.path();
    fs::create_dir_all(root.join("_main/otp/closure/lib")).unwrap();
    fs::write(root.join("_main/otp/VERSION"), "1\n").unwrap();
    let resolver = Resolver::for_tree(root).unwrap();
    let descriptor = parse(
        "program=x\nenv_save=SAVED\tLIBS\nenv_prepend=LIBS\tclosure/lib\t_main/otp/VERSION\nenv_prepend=NONE\tabsent\t_main/otp/VERSION\n",
    )
    .unwrap();

    let inherited = |name: &str| (name == "LIBS").then(|| OsString::from("/old"));
    let env = child_env(&resolver, &descriptor, &inherited).unwrap();

    let paths = env
        .iter()
        .map(|(name, value)| (name.as_str(), split_paths(value).collect()))
        .collect::<Vec<(_, Vec<_>)>>();
    assert_eq!(
        paths,
        [
            ("SAVED", vec![PathBuf::from("/old")]),
            (
                "LIBS",
                vec![root.join("_main/otp/closure/lib"), PathBuf::from("/old")]
            ),
        ]
    );
}

#[test]
fn env_path_lines_resolve_and_join_in_order() {
    let scratch = dx_test_scratch::tempdir("exec_launcher_env_path_");
    let tree = scratch.path().to_path_buf();
    fs::create_dir_all(tree.join("a")).unwrap();
    fs::create_dir_all(tree.join("b")).unwrap();
    let resolver = Resolver::for_tree(&tree).unwrap();
    let descriptor = parse("program=x\nenv_path=LIB\tb\nenv_path=LIB\ta\n").unwrap();
    let env = child_env(&resolver, &descriptor, &|_| None).unwrap();
    let joined = join_paths([tree.join("b"), tree.join("a")]).unwrap();
    assert_eq!(env, [("LIB".to_owned(), joined)]);
    let keyless = "program=x\nenv_path=LIB\n";
    assert!(parse(keyless).is_err(), "accepted {keyless:?}");
}
