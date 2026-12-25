use dx_testing::{Run, assert_success, env_rlocation, path_text, run_command, write_at};
use std::path::Path;
use std::process::Command;
use std::{env, fs};

fn add_entries(dir: &Path, prefix: &str, manifest: &mut String) {
    for entry in fs::read_dir(dir).expect("runfiles directory") {
        let path = entry.expect("runfile").path();
        let name = path_text(Path::new(path.file_name().expect("name")));
        let key = format!("{prefix}{name}");
        let package = key.contains("/node_modules/") && path.join("package.json").is_file();
        if path.is_dir() && !path.is_symlink() && !package {
            add_entries(&path, &format!("{key}/"), manifest);
            continue;
        }
        let target = path_text(&fs::read_link(&path).unwrap_or(path)).replace('\\', "/");
        let line = if key.contains(' ') {
            format!(" {} {target}\n", key.replace(' ', "\\s"))
        } else {
            format!("{key} {target}\n")
        };
        manifest.push_str(&line);
    }
}

fn from_a_manifest(program: &str, args: &[&str], runfiles_dir: bool, envs: &[(&str, &str)]) -> Run {
    let mut entries = String::new();
    let tree = env::var("TEST_SRCDIR").expect("TEST_SRCDIR");
    add_entries(Path::new(&tree), "", &mut entries);
    let scratch = dx_test_scratch::tempdir("js-manifest-");
    let manifest = write_at(scratch.path(), "tool.runfiles_manifest", entries);
    if runfiles_dir {
        fs::create_dir_all(scratch.path().join("tool.runfiles")).expect("empty runfiles directory");
    }
    let run = run_command(
        Command::new(env_rlocation(program))
            .args(args)
            .env_remove("RUNFILES_DIR")
            .env_remove("TEST_SRCDIR")
            .env("RUNFILES_MANIFEST_FILE", manifest)
            .envs(envs.iter().copied()),
    )
    .expect("launcher starts");
    scratch.close().expect("cleanup");
    run
}

fn run_without_a_tree(program: &str, args: &[&str]) -> Run {
    from_a_manifest(program, args, true, &[])
}

fn output_without_a_tree(program: &str, args: &[&str]) -> String {
    let run = run_without_a_tree(program, args);
    assert_success(&run);
    run.stdout
}

#[test]
fn a_program_in_a_package_directory_runs_from_the_manifest() {
    let version = output_without_a_tree("DX_JS_PACKAGE_PROGRAM", &["--version"]);
    assert!(version.starts_with("Version "), "{version}");
}

#[test]
fn an_escaped_manifest_key_names_the_entry_point() {
    assert_eq!(
        output_without_a_tree("DX_JS_SPACED_PROGRAM", &["args", "one two"]),
        "one two\n"
    );
}

#[test]
fn every_argument_reaches_the_program_unchanged() {
    let many: Vec<String> = (0..200).map(|index| format!("file{index}.js")).collect();
    let cases = [
        many.iter().map(String::as_str).collect(),
        vec![
            "say \"hi\"",
            "it's",
            "",
            "C:\\dir with space\\",
            "a\\\"b",
            "%PATH%",
            "^&|",
        ],
    ];
    for args in cases {
        let mut command = vec!["args"];
        command.extend(&args);
        assert_eq!(
            output_without_a_tree("DX_JS_SPACED_PROGRAM", &command),
            format!("{}\n", args.join("\n"))
        );
    }
}

#[test]
fn the_exit_status_of_the_program_is_the_status_of_the_launcher() {
    let killed = if cfg!(unix) { None } else { Some(1) };
    for (args, code) in [(["exit", "3"], Some(3)), (["kill", ""], killed)] {
        let run = run_without_a_tree("DX_JS_SPACED_PROGRAM", &args);
        assert_eq!(run.status.code(), code, "{args:?}: {}", run.combined());
    }
}

#[test]
fn a_program_that_another_program_starts_runs_from_the_inherited_manifest() {
    let nested = env_rlocation("DX_JS_SPACED_PROGRAM");
    assert_eq!(
        output_without_a_tree(
            "DX_JS_SPACED_PROGRAM",
            &["run", &path_text(&nested), "args", "one", "two"]
        ),
        "one\ntwo\n"
    );
}

fn from_the_enclosing_tree(program: &str, envs: &[(&str, &str)]) -> Run {
    let tree = env::var("TEST_SRCDIR").expect("TEST_SRCDIR");
    let program = env::var(program).expect("program");
    let data = env::var("DX_JS_SPACED_DATA").expect("DX_JS_SPACED_DATA");
    run_command(
        Command::new(Path::new(&tree).join(program))
            .args(["read", &data])
            .env_remove("RUNFILES_DIR")
            .env_remove("RUNFILES_MANIFEST_FILE")
            .env_remove("RUNFILES_MANIFEST_ONLY")
            .env_remove("TEST_SRCDIR")
            .envs(envs.iter().copied()),
    )
    .expect("launcher starts")
}

fn assert_uses_the_enclosing_tree(program: &str) {
    let tree = env::var("TEST_SRCDIR").expect("TEST_SRCDIR");
    let run = from_the_enclosing_tree(program, &[]);
    assert_success(&run);
    let (root, text) = run.stdout.split_once('\n').expect("root line");
    assert_eq!(root.replace('\\', "/"), tree.replace('\\', "/"));
    let expected = fs::read_to_string(env_rlocation("DX_JS_SPACED_DATA")).expect("data file");
    assert_eq!(text, expected);
}

#[test]
fn a_data_dependency_without_a_runfiles_environment_uses_the_tree_it_is_in() {
    assert_uses_the_enclosing_tree("DX_JS_SOURCE_PROGRAM");
}

#[test]
fn a_directory_that_is_only_named_like_a_runfiles_tree_is_passed_over() {
    assert_uses_the_enclosing_tree("DX_JS_SOURCE_NESTED_PROGRAM");
}

#[test]
fn an_unusable_runfiles_environment_is_an_error_that_names_the_value() {
    let scratch = dx_test_scratch::tempdir("js-unusable-");
    let missing = path_text(&scratch.path().join("missing"));
    for name in ["RUNFILES_DIR", "RUNFILES_MANIFEST_FILE"] {
        let run = from_the_enclosing_tree("DX_JS_SOURCE_PROGRAM", &[(name, &missing)]);
        assert!(!run.status.success(), "{name}: {}", run.combined());
        let named = format!("{name}={missing}");
        assert!(
            run.combined().contains(&named),
            "{named}: {}",
            run.combined()
        );
    }
    scratch.close().expect("cleanup");
}

#[test]
fn a_program_that_the_inherited_manifest_does_not_list_fails_and_names_the_missing_file() {
    let scratch = dx_test_scratch::tempdir("js-foreign-");
    let foreign = write_at(
        scratch.path(),
        "parent.runfiles_manifest",
        "_main/other /other\n",
    );
    let run = run_command(
        Command::new(env_rlocation("DX_JS_SPACED_PROGRAM"))
            .args(["args", "one"])
            .env_remove("RUNFILES_DIR")
            .env("RUNFILES_MANIFEST_FILE", foreign),
    )
    .expect("launcher starts");
    scratch.close().expect("cleanup");
    assert!(!run.status.success(), "{}", run.combined());
    assert!(run.combined().contains("node"), "{}", run.combined());
}

#[test]
fn a_program_without_a_runfiles_directory_reads_its_data_from_a_complete_tree() {
    let data = env::var("DX_JS_SPACED_DATA").expect("DX_JS_SPACED_DATA");
    let expected = fs::read_to_string(env_rlocation("DX_JS_SPACED_DATA")).expect("data file");
    let read = |envs: &[(&str, &str)]| {
        let run = from_a_manifest("DX_JS_SPACED_PROGRAM", &["read", &data], false, envs);
        assert_success(&run);
        let (root, text) = run.stdout.split_once('\n').expect("root line");
        assert_eq!(text, expected);
        root.to_owned()
    };
    let test_tree = env::var("TEST_SRCDIR").expect("TEST_SRCDIR");
    assert_eq!(
        read(&[("TEST_SRCDIR", &test_tree)]),
        test_tree.replace('\\', "/")
    );

    let scratch = dx_test_scratch::tempdir("js-tree-");
    let temporary = path_text(scratch.path());
    let envs = [("TEST_TMPDIR", temporary.as_str())];
    let built = read(&envs);
    assert_eq!(read(&envs), built);
    fs::remove_dir_all(&built).expect("tree");
    fs::create_dir_all(&built).expect("emptied tree");
    assert!(Path::new(&read(&envs)).is_dir());
    scratch.close().expect("cleanup");
}

#[test]
fn a_tree_that_another_launch_completes_first_is_used_and_kept() {
    let data = env::var("DX_JS_SPACED_DATA").expect("DX_JS_SPACED_DATA");
    let program = path_text(&env_rlocation("DX_JS_SPACED_PROGRAM"));
    let rival = serde_json::to_string(&[program.as_str(), "read", &data]).expect("rival");
    let hook = path_text(&env_rlocation("DX_JS_LATE_RIVAL")).replace('\\', "/");
    let options = format!("--require \"{hook}\"");
    for incomplete in [false, true] {
        let scratch = dx_test_scratch::tempdir("js-rival-");
        let temporary = path_text(scratch.path());
        let read = |envs: &[(&str, &str)]| {
            let envs = [&[("TEST_TMPDIR", temporary.as_str())], envs].concat();
            let run = from_a_manifest("DX_JS_SPACED_PROGRAM", &["read", &data], false, &envs);
            assert_success(&run);
            run.stdout.lines().next().expect("root line").to_owned()
        };
        if incomplete {
            let tree = read(&[]);
            fs::remove_dir_all(&tree).expect("tree");
            fs::create_dir_all(Path::new(&tree).join("left")).expect("incomplete tree");
        }
        let used = read(&[("NODE_OPTIONS", &options), ("DX_JS_RIVAL", &rival)]);
        assert!(
            Path::new(&used).join("rival").is_file(),
            "incomplete tree: {incomplete}: {used}"
        );
        scratch.close().expect("cleanup");
    }
}
