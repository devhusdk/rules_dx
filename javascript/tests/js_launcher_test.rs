#[cfg(unix)]
mod probe {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::staged;
    use dx_testing::write_at;

    const SCRIPT: &str = r#"#!/bin/sh
out="${PROBE_OUT:?}"
for a in "$@"; do printf 'A %s\n' "$a" >>"$out"; done
printf 'C %s\n' "$(pwd)" >>"$out"
for v in JS_BINARY__EXECROOT JS_BINARY__RUNFILES JS_BINARY__NODE_BINARY JS_BINARY__NODE_PATCHES JS_BINARY__NODE_WRAPPER JS_BINARY__FS_PATCH_ROOTS JS_BINARY__PATCH_NODE_FS NODE_DISABLE_COMPILE_CACHE; do
    eval "val=\${$v-}"
    printf 'E %s=%s\n' "$v" "$val" >>"$out"
done
printf 'P %s\n' "$PATH" >>"$out"
exit "${PROBE_EXIT:-0}"
"#;

    struct Run {
        argv: Vec<String>,
        cwd: String,
        env: Vec<(String, String)>,
        path: String,
        status: i32,
    }

    fn declared(key: &str) -> PathBuf {
        dx_testing::env_rlocation(key)
    }

    fn run_launcher(
        dir: &Path,
        name: &str,
        entry_key: &str,
        args: &[&str],
        extra_env: &[(&str, &str)],
        cwd: Option<&Path>,
    ) -> (Run, PathBuf, PathBuf) {
        let fix = staged(dir, name, entry_key);
        dx_testing::executable_script(&fix.node, SCRIPT);
        let launcher = declared("DX_JS_LAUNCHER");
        link(&launcher, &fix.exe);
        let out = dir.join(format!("{name}.out"));
        drop(fs::remove_file(&out));
        let mut command = Command::new(&fix.exe);
        let _configured = command
            .args(args)
            .env("PROBE_OUT", &out)
            .env_remove("RUNFILES_DIR");
        for &(key, value) in extra_env {
            let _env = command.env(key, value);
        }
        if let Some(working) = cwd {
            let _dir = command.current_dir(working);
        }
        let status = command.run_status().expect("run the launcher");
        let text = fs::read_to_string(&out).expect("probe output");
        (parse(&text, status.code().unwrap_or(-1)), fix.entry, out)
    }

    fn link(target: &Path, name: &Path) {
        let absolute = target.canonicalize().expect("launcher source resolves");
        drop(fs::remove_file(name));
        std::os::unix::fs::symlink(absolute, name).expect("stage launcher");
    }

    fn parse(text: &str, status: i32) -> Run {
        let mut argv = Vec::new();
        let mut cwd = String::new();
        let mut env = Vec::new();
        let mut path = String::new();
        for line in text.lines() {
            if let Some(arg) = line.strip_prefix("A ") {
                argv.push(arg.to_owned());
            } else if let Some(dir) = line.strip_prefix("C ") {
                dir.clone_into(&mut cwd);
            } else if let Some(pair) = line.strip_prefix("E ") {
                let (key, value) = pair.split_once('=').expect("env pair");
                env.push((key.to_owned(), value.to_owned()));
            } else if let Some(value) = line.strip_prefix("P ") {
                value.clone_into(&mut path);
            }
        }
        Run {
            argv,
            cwd,
            env,
            path,
            status,
        }
    }

    fn env_of(run: &Run, name: &str) -> String {
        run.env
            .iter()
            .find(|&(key, _)| key == name)
            .unwrap_or_else(|| panic!("{name} reached the runtime"))
            .1
            .clone()
    }

    #[test]
    fn a_launcher_runs_the_planned_argv_with_the_planned_environment() {
        let scratch = dx_test_scratch::tempdir("e2e");
        let dir = scratch.path();
        let sub = dir.join("work");
        fs::create_dir_all(&sub).expect("work");
        let (run, entry, _) = run_launcher(
            dir,
            "tool",
            "_main/pkg/bin/tool.mjs",
            &["--node_options=--stack-trace-limit=10", "--fix", "a.js"],
            &[],
            Some(&sub),
        );
        let node = dir.join("node/node");
        let patches = dir.join("patches/bootstrap.cjs");
        let wrapper = dir.join("wrap/node");
        assert_eq!(
            run.argv,
            vec![
                "--require".to_owned(),
                patches.display().to_string(),
                "--preserve-symlinks-main".to_owned(),
                "--stack-trace-limit=10".to_owned(),
                "--".to_owned(),
                entry.display().to_string(),
                "--fix".to_owned(),
                "a.js".to_owned(),
            ]
        );
        assert_eq!(run.status, 0i32);
        assert_eq!(run.cwd, sub.display().to_string());
        assert_eq!(env_of(&run, "JS_BINARY__EXECROOT"), run.cwd);
        assert_eq!(
            env_of(&run, "JS_BINARY__NODE_BINARY"),
            node.display().to_string()
        );
        assert_eq!(
            env_of(&run, "JS_BINARY__NODE_PATCHES"),
            patches.display().to_string()
        );
        assert_eq!(
            env_of(&run, "JS_BINARY__NODE_WRAPPER"),
            wrapper.display().to_string()
        );
        assert_eq!(env_of(&run, "JS_BINARY__PATCH_NODE_FS"), "0");
        assert_eq!(env_of(&run, "NODE_DISABLE_COMPILE_CACHE"), "1");
        assert!(
            run.path
                .starts_with(&format!("{}:", dir.join("wrap").display())),
            "PATH starts with the wrapper dir: {}",
            run.path
        );
    }

    #[test]
    fn a_launcher_keeps_ambient_values_over_its_defaults() {
        let scratch = dx_test_scratch::tempdir("ambient");
        let dir = scratch.path();
        let (run, _, _) = run_launcher(
            dir,
            "tool",
            "_main/pkg/bin/tool.mjs",
            &[],
            &[("NODE_DISABLE_COMPILE_CACHE", "off")],
            None,
        );
        assert_eq!(run.status, 0i32);
        assert_eq!(env_of(&run, "NODE_DISABLE_COMPILE_CACHE"), "off");
    }

    #[test]
    fn a_launcher_says_what_stopped_it() {
        let scratch = dx_test_scratch::tempdir("stopped");
        let launcher = declared("DX_JS_LAUNCHER");
        let undescribed = scratch.path().join("alone.exe");
        link(&launcher, &undescribed);
        let unsplittable = scratch.path().join("a:b");
        let fix = staged(&unsplittable, "tool", "_main/pkg/bin/tool.mjs");
        link(&launcher, &fix.exe);
        let removed = "mkdir gone && cd gone && rmdir ../gone && exec \"$0\"";
        for (script, exe, says) in [
            ("exec \"$0\"", &undescribed, "alone.launcher.txt"),
            ("exec \"$0\"", &fix.exe, "separator"),
            (removed, &undescribed, "cannot read the working directory"),
        ] {
            let output = Command::new("/bin/sh")
                .args(["-c", script])
                .arg(exe)
                .current_dir(scratch.path())
                .env_remove("RUNFILES_DIR")
                .run_output()
                .expect("run the launcher");
            dx_testing::assert_exit_code(&output, 1);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.starts_with("js_launcher: "), "{stderr}");
            assert!(stderr.contains(says), "{stderr}");
        }
    }

    fn tree_link(target: &Path, name: &Path) {
        fs::create_dir_all(name.parent().expect("parent")).expect("link parent");
        std::os::unix::fs::symlink(target, name).expect("stage link");
    }

    #[test]
    fn a_package_linked_out_of_the_runfiles_tree_imports_its_store_siblings() {
        let scratch = dx_test_scratch::tempdir("store");
        let dir = scratch.path();
        let store = dir.join("store/a@1/node_modules");
        let _a_pkg = write_at(
            &store,
            "a/package.json",
            r#"{"name":"a","type":"module","exports":"./index.mjs"}"#,
        );
        let _a = write_at(
            &store,
            "a/index.mjs",
            "import b from \"b\";\nexport default `a+${b}`;\n",
        );
        let _b_pkg = write_at(
            &store,
            "b/package.json",
            r#"{"name":"b","type":"module","exports":"./index.mjs"}"#,
        );
        let _b = write_at(&store, "b/index.mjs", "export default \"b\";\n");
        let tree = dir.join("tool.exe.runfiles/_main");
        let _entry = write_at(
            &tree,
            "pkg/tool.mjs",
            "import a from \"a\";\nprocess.stdout.write(`${a}\\n`);\n",
        );
        tree_link(&store.join("a"), &tree.join("pkg/node_modules/a"));
        let node = declared("DX_JS_NODE")
            .canonicalize()
            .expect("node resolves");
        let bootstrap = declared("DX_JS_BOOTSTRAP")
            .canonicalize()
            .expect("bootstrap resolves");
        tree_link(&node, &tree.join("node/node"));
        tree_link(&node, &tree.join("wrap/node"));
        tree_link(&bootstrap, &tree.join("patches/bootstrap.cjs"));
        let _descriptor = write_at(
            dir,
            "tool.launcher.txt",
            "entry=_main/pkg/tool.mjs\nnode=_main/node/node\nrequire=_main/patches/bootstrap.cjs\nwrapper=_main/wrap/node\nnode_option=--preserve-symlinks-main\n",
        );
        let exe = dir.join("tool.exe");
        link(&declared("DX_JS_LAUNCHER"), &exe);
        let output = Command::new(&exe)
            .current_dir(dir)
            .env_remove("RUNFILES_DIR")
            .env_remove("RUNFILES_MANIFEST_FILE")
            .env_remove("JS_BINARY__PATCH_NODE_FS")
            .env_remove("JS_BINARY__FS_PATCH_ROOTS")
            .run_output()
            .expect("run the launcher");
        assert_eq!(
            (
                output.status.code(),
                String::from_utf8_lossy(&output.stdout).into_owned(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            ),
            (Some(0i32), "a+b\n".to_owned(), String::new()),
        );
    }

    #[test]
    fn a_launcher_passes_the_runtime_exit_code_through() {
        let scratch = dx_test_scratch::tempdir("exit");
        let dir = scratch.path();
        let (run, _, _) = run_launcher(
            dir,
            "tool",
            "_main/pkg/bin/tool.mjs",
            &[],
            &[("PROBE_EXIT", "3")],
            None,
        );
        assert_eq!(run.status, 3i32);
    }

    #[test]
    fn a_launcher_ignores_the_inherited_manifest() {
        let scratch = dx_test_scratch::tempdir("inherited");
        let dir = scratch.path();
        let parent = dir.join("parent");
        fs::create_dir_all(&parent).expect("parent");
        let parent_entry = write_at(&parent, "pkg/bin/parent.mjs", "parent\n");
        let parent_manifest = write_at(
            &parent,
            "parent.runfiles_manifest",
            format!("_main/pkg/bin/tool.mjs {}\n", parent_entry.display()),
        );
        let (run, entry, _) = run_launcher(
            dir,
            "tool",
            "_main/pkg/bin/tool.mjs",
            &[],
            &[(
                "RUNFILES_MANIFEST_FILE",
                parent_manifest.to_str().expect("manifest path"),
            )],
            None,
        );
        assert_eq!(run.status, 0i32);
        assert!(
            run.argv.contains(&entry.display().to_string()),
            "the child entry wins over the inherited manifest: {:?}",
            run.argv
        );
        assert!(
            !run.argv.contains(&parent_entry.display().to_string()),
            "the parent entry never runs: {:?}",
            run.argv
        );
    }
}

use std::path::{Path, PathBuf};

use core::fmt::Write as _;
use dx_js_launcher::{descriptor, descriptor_path, plan, plan_in};
use dx_testing::write_at;
use std::fs;

struct Fixture {
    entry: PathBuf,
    exe: PathBuf,
    node: PathBuf,
    patches: PathBuf,
    wrapper: PathBuf,
}

fn manifest_line(key: &str, target: &Path) -> String {
    if key.contains(' ') {
        let escaped = target
            .to_string_lossy()
            .replace('\\', "\\b")
            .replace('\n', "\\n");
        format!(" {} {escaped}\n", key.replace(' ', "\\s"))
    } else {
        format!("{} {}\n", key, target.display())
    }
}

fn staged(dir: &Path, name: &str, entry_key: &str) -> Fixture {
    let relative = entry_key.strip_prefix("_main/").unwrap_or(entry_key);
    let exe = write_at(dir, &format!("{name}.exe"), "launcher\n");
    let entry = write_at(dir, relative, "export default 1;\n");
    let node = write_at(dir, "node/node", "runtime\n");
    let patches = write_at(dir, "patches/bootstrap.cjs", "patches\n");
    let wrapper = write_at(dir, "wrap/node", "wrapper\n");
    let _written = write_at(
        dir,
        &format!("{name}.launcher.txt"),
        format!(
            "entry={entry_key}\nnode=_main/node/node\nrequire=_main/patches/bootstrap.cjs\nwrapper=_main/wrap/node\nnode_option=--preserve-symlinks-main\n"
        ),
    );
    let manifest = format!(
        "{}{}{}{}",
        manifest_line(entry_key, &entry),
        manifest_line("_main/node/node", &node),
        manifest_line("_main/patches/bootstrap.cjs", &patches),
        manifest_line("_main/wrap/node", &wrapper),
    );
    let _written2 = write_at(dir, &format!("{name}.exe.runfiles_manifest"), &manifest);
    Fixture {
        entry,
        exe,
        node,
        patches,
        wrapper,
    }
}

#[test]
fn a_descriptor_is_named_after_the_launcher() {
    assert_eq!(
        descriptor_path(Path::new("C:/out/bin/eslint.exe")),
        PathBuf::from("C:/out/bin/eslint.launcher.txt")
    );
    assert_eq!(
        descriptor_path(Path::new("/out/bin/prettier")),
        PathBuf::from("/out/bin/prettier.launcher.txt")
    );
    assert_eq!(
        descriptor_path(Path::new("/out/bin/my.tool.exe")),
        PathBuf::from("/out/bin/my.tool.launcher.txt")
    );
}

#[test]
fn a_descriptor_names_every_launch_input() {
    let scratch = dx_test_scratch::tempdir("descriptor");
    let dir = scratch.path();
    let path = write_at(
        dir,
        "tool.launcher.txt",
        "entry=_main/a/entry.mjs\nnode=_main/a/node\nrequire=_main/a/patches\nwrapper=_main/a/wrap\nnode_option=--preserve-symlinks-main\n",
    );
    let parsed = descriptor(&path).expect("descriptor");
    assert_eq!(parsed.entry, "_main/a/entry.mjs");
    assert_eq!(parsed.node, "_main/a/node");
    assert_eq!(parsed.require, "_main/a/patches");
    assert_eq!(parsed.wrapper, "_main/a/wrap");
    assert_eq!(parsed.node_options, ["--preserve-symlinks-main"]);
}

#[test]
fn a_descriptor_skips_lines_it_does_not_know() {
    let scratch = dx_test_scratch::tempdir("unknown");
    let path = write_at(
        scratch.path(),
        "tool.launcher.txt",
        "a note\nentry=\nentry=_main/e\nnode=_main/n\nrequire=_main/r\nwrapper=_main/w\nnode_option=\nlater=1\n",
    );
    let parsed = descriptor(&path).expect("descriptor");
    assert_eq!(parsed.entry, "_main/e");
    assert_eq!(parsed.node_options, Vec::<String>::new());
}

#[test]
fn an_incomplete_descriptor_names_the_missing_key() {
    let scratch = dx_test_scratch::tempdir("incomplete");
    let dir = scratch.path();
    for missing in ["entry", "node", "require", "wrapper"] {
        let mut body = String::new();
        for key in ["entry", "node", "require", "wrapper"] {
            if key != missing {
                writeln!(body, "{key}=_main/a/{key}").expect("write");
            }
        }
        let path = write_at(dir, "tool.launcher.txt", &body);
        let error = descriptor(&path).expect_err("no key");
        let message = error.to_string();
        assert!(
            message.contains(&dir.join("tool.launcher.txt").display().to_string()),
            "file missing from: {message}"
        );
        assert!(message.contains(missing), "key missing from: {message}");
    }
}

#[test]
fn a_repeated_single_key_fails() {
    let scratch = dx_test_scratch::tempdir("repeated");
    let dir = scratch.path();
    let path = write_at(
        dir,
        "tool.launcher.txt",
        "entry=_main/a\nentry=_main/b\nnode=_main/n\nrequire=_main/r\nwrapper=_main/w\n",
    );
    let error = descriptor(&path).expect_err("two entries");
    assert!(
        error.to_string().contains("two entry lines"),
        "error: {error}"
    );
}

#[test]
fn a_launcher_runs_node_flags_before_the_entry_and_script_args_after() {
    let scratch = dx_test_scratch::tempdir("flags");
    let dir = scratch.path();
    let fix = staged(dir, "tool", "_main/pkg/bin/tool.mjs");
    let args = [
        "--node_options=--max-old-space-size=4096".to_owned(),
        "--fix".to_owned(),
        "a.js".to_owned(),
    ];
    let planned = plan_in(&fix.exe, &args, dir).expect("plan");
    assert_eq!(planned.program, fix.node);
    assert!(
        planned
            .node_args
            .contains(&"--max-old-space-size=4096".to_owned()),
        "node flags: {:?}",
        planned.node_args
    );
    assert!(
        planned
            .node_args
            .contains(&fix.patches.display().to_string()),
        "patches preload: {:?}",
        planned.node_args
    );
    assert_eq!(planned.entry, fix.entry);
    assert_eq!(planned.args, vec!["--fix".to_owned(), "a.js".to_owned()]);
    let command: Vec<String> = planned
        .argv()
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let at = |needle: &str| {
        command
            .iter()
            .position(|arg| arg == needle)
            .unwrap_or_else(|| panic!("{needle} missing from {command:?}"))
    };
    let separator = at("--");
    assert_eq!(command[0], fix.node.display().to_string());
    assert!(at("--max-old-space-size=4096") < separator, "{command:?}");
    assert_eq!(command[separator + 1], fix.entry.display().to_string());
    assert_eq!(command[separator + 2..], ["--fix", "a.js"], "{command:?}");
}

#[test]
fn a_launcher_reads_its_own_descriptor_and_not_another_tools() {
    let scratch = dx_test_scratch::tempdir("own-descriptor");
    let dir = scratch.path();
    let first = staged(dir, "tool", "_main/pkg/bin/tool.mjs");
    let other = staged(dir, "other", "_main/pkg/bin/other.mjs");
    assert_ne!(first.exe, other.exe);
    assert_eq!(
        plan_in(&first.exe, &[], dir).expect("plan").entry,
        first.entry
    );
    assert_eq!(
        plan_in(&other.exe, &[], dir).expect("plan").entry,
        other.entry
    );
}

#[test]
fn a_tool_whose_package_path_has_spaces_runs() {
    let scratch = dx_test_scratch::tempdir("spaced");
    let dir = scratch.path();
    let fix = staged(dir, "tool", "_main/pkg with space/bin/tool.mjs");
    let planned = plan_in(&fix.exe, &[], dir).expect("plan");
    assert_eq!(planned.entry, dir.join("pkg with space/bin/tool.mjs"));
    assert_eq!(
        planned.argv().len(),
        1 + planned.node_args.len() + 1 + 1,
        "one argv entry per input"
    );
}

#[test]
fn a_launcher_sets_the_execution_environment() {
    let scratch = dx_test_scratch::tempdir("env");
    let dir = scratch.path();
    let fix = staged(dir, "tool", "_main/pkg/bin/tool.mjs");
    let planned = plan_in(&fix.exe, &[], dir).expect("plan");
    let set = |name: &str| {
        planned
            .env_set
            .iter()
            .find(|&(key, _)| key == name)
            .unwrap_or_else(|| panic!("{name} is set"))
            .1
            .clone()
    };
    assert_eq!(set("JS_BINARY__NODE_BINARY"), lossy(&fix.node));
    assert_eq!(set("JS_BINARY__NODE_PATCHES"), lossy(&fix.patches));
    assert_eq!(set("JS_BINARY__NODE_WRAPPER"), lossy(&fix.wrapper));
    assert_eq!(set("JS_BINARY__EXECROOT"), lossy(dir));
    assert_eq!(set("JS_BINARY__PATCH_NODE_FS"), "0");
    assert_eq!(planned.path_prefix, dir.join("wrap"));
    let defaults: Vec<(&str, &str)> = planned
        .env_default
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    assert_eq!(defaults, vec![("NODE_DISABLE_COMPILE_CACHE", "1")]);
}

#[test]
fn a_key_below_a_mapped_directory_resolves() {
    let scratch = dx_test_scratch::tempdir("mapped-dir");
    let dir = scratch.path();
    let fix = staged(dir, "tool", "_main/pkg/bin/tool.mjs");
    let _written = write_at(
        dir,
        "tool.exe.runfiles_manifest",
        format!(
            "{}{}{}_main/pkg {}\n",
            manifest_line("_main/node/node", &fix.node),
            manifest_line("_main/patches/bootstrap.cjs", &fix.patches),
            manifest_line("_main/wrap/node", &fix.wrapper),
            dir.join("pkg").display(),
        ),
    );
    let planned = plan_in(&fix.exe, &[], dir).expect("plan");
    assert_eq!(planned.entry, fix.entry);
}

#[test]
fn a_dotted_key_below_a_mapped_directory_resolves() {
    let scratch = dx_test_scratch::tempdir("mapped-dotted");
    let dir = scratch.path();
    let fix = staged(dir, "tool", "_main/pkg/bin/tool.mjs");
    let _written = write_at(
        dir,
        "tool.launcher.txt",
        "entry=_main/pkg/./bin/tool.mjs\nnode=_main/node/node\nrequire=_main/patches/bootstrap.cjs\nwrapper=_main/wrap/node\n",
    );
    let _written2 = write_at(
        dir,
        "tool.exe.runfiles_manifest",
        format!(
            "{}{}{}_main/pkg {}\n",
            manifest_line("_main/node/node", &fix.node),
            manifest_line("_main/patches/bootstrap.cjs", &fix.patches),
            manifest_line("_main/wrap/node", &fix.wrapper),
            dir.join("pkg").display(),
        ),
    );
    let planned = plan_in(&fix.exe, &[], dir).expect("plan");
    assert_eq!(
        planned.entry,
        dir.join("pkg/./bin/tool.mjs"),
        "the mapped directory joins the dotted remainder"
    );
    assert!(planned.entry.is_file());
}

#[test]
fn a_missing_file_below_a_mapped_directory_says_so() {
    let scratch = dx_test_scratch::tempdir("mapped-absent");
    let dir = scratch.path();
    let fix = staged(dir, "tool", "_main/pkg/bin/tool.mjs");
    let _written = write_at(
        dir,
        "tool.launcher.txt",
        "entry=_main/pkg/bin/absent.mjs\nnode=_main/node/node\nrequire=_main/patches/bootstrap.cjs\nwrapper=_main/wrap/node\n",
    );
    let _written2 = write_at(
        dir,
        "tool.exe.runfiles_manifest",
        format!(
            "{}{}{}_main/pkg {}\n",
            manifest_line("_main/node/node", &fix.node),
            manifest_line("_main/patches/bootstrap.cjs", &fix.patches),
            manifest_line("_main/wrap/node", &fix.wrapper),
            dir.join("pkg").display(),
        ),
    );
    let error = plan(&fix.exe, &[]).expect_err("no such file");
    let message = error.to_string();
    assert!(
        message.contains("_main/pkg/bin/absent.mjs"),
        "key missing from: {message}"
    );
    assert!(
        message.contains("tool.exe.runfiles_manifest"),
        "file missing from: {message}"
    );
}

#[test]
fn a_launcher_without_a_descriptor_names_the_file_it_read() {
    let scratch = dx_test_scratch::tempdir("no-descriptor");
    let dir = scratch.path();
    let exe = write_at(dir, "tool.exe", "launcher\n");
    let error = plan(&exe, &[]).expect_err("no descriptor");
    assert!(
        error
            .to_string()
            .contains(&dir.join("tool.launcher.txt").display().to_string()),
        "error: {error}"
    );
}

#[test]
fn a_key_the_manifest_does_not_name_says_so() {
    let scratch = dx_test_scratch::tempdir("absent-key");
    let dir = scratch.path();
    let exe = write_at(dir, "tool.exe", "launcher\n");
    let _written = write_at(
        dir,
        "tool.launcher.txt",
        "entry=_main/pkg/bin/absent.mjs\nnode=_main/node/node\nrequire=_main/patches/bootstrap.cjs\nwrapper=_main/wrap/node\n",
    );
    let _written2 = write_at(dir, "tool.exe.runfiles_manifest", "_main/node/node /n\n");
    let error = plan(&exe, &[]).expect_err("no such key");
    let message = error.to_string();
    assert!(
        message.contains("_main/pkg/bin/absent.mjs"),
        "key missing from: {message}"
    );
    assert!(
        message.contains("tool.exe.runfiles_manifest"),
        "file missing from: {message}"
    );
}

#[test]
fn a_launcher_without_its_own_runfiles_says_so() {
    let scratch = dx_test_scratch::tempdir("no-runfiles");
    let dir = scratch.path();
    let exe = write_at(dir, "tool.exe", "launcher\n");
    let _written = write_at(
        dir,
        "tool.launcher.txt",
        "entry=_main/pkg/bin/tool.mjs\nnode=_main/node/node\nrequire=_main/patches/bootstrap.cjs\nwrapper=_main/wrap/node\n",
    );
    let error = plan(&exe, &[]).expect_err("no runfiles");
    let message = error.to_string();
    assert!(
        message.contains(&dir.join("tool.exe").display().to_string()),
        "error: {message}"
    );
    assert!(
        message.contains(&dir.join("tool.exe.runfiles_manifest").display().to_string()),
        "error: {message}"
    );
}

#[test]
fn a_launcher_resolves_a_runfiles_tree_beside_the_binary() {
    let scratch = dx_test_scratch::tempdir("tree");
    let dir = scratch.path();
    let fix = staged(dir, "tool", "_main/pkg/bin/tool.mjs");
    fs::remove_file(dir.join("tool.exe.runfiles_manifest")).expect("drop manifest");
    for (key, file) in [
        ("_main/pkg/bin/tool.mjs", &fix.entry),
        ("_main/node/node", &fix.node),
        ("_main/patches/bootstrap.cjs", &fix.patches),
        ("_main/wrap/node", &fix.wrapper),
    ] {
        let target = dir.join("tool.exe.runfiles").join(key);
        fs::create_dir_all(target.parent().expect("parent")).expect("parent");
        let _bytes = fs::copy(file, &target).expect("stage tree");
    }
    let planned = plan_in(&fix.exe, &[], dir).expect("plan");
    assert_eq!(
        planned.entry,
        dir.join("tool.exe.runfiles/_main/pkg/bin/tool.mjs")
    );
}

fn lossy(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
