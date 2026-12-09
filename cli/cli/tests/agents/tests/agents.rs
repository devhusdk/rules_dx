#![cfg(unix)]

#[cfg(test)]
mod tests {
    use dx_testing::env_file;
    use dx_testing::serde_json;
    use dx_testing::serde_json::Value;
    use std::env::var;
    use std::fs;
    use std::io::Write as _;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use dx_test_scratch::{TempDir, scratch};

    struct Out {
        code: i32,
        stderr: String,
        stdout: String,
    }

    struct Env {
        base: PathBuf,
        home: PathBuf,
        project: PathBuf,
        session: &'static str,
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
    }

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|error| panic!("mkdir: {error}"));
        }
        fs::write(path, text).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    }

    fn on_path(env: &Env) -> String {
        let bin = env.base.join("dx-on-path");
        fs::create_dir_all(&bin).expect("dx bin dir");
        let link = bin.join("dx");
        if !link.exists() {
            symlink(env_file("DX_BIN"), &link).expect("link dx");
        }
        format!("{}:{}", bin.display(), var("PATH").unwrap_or_default())
    }

    fn run_with(program: &str, args: &[&str], cwd: &Path, env: &Env, stdin: &str) -> Out {
        run_env(program, args, cwd, env, stdin, &[])
    }

    fn run_env(
        program: &str,
        args: &[&str],
        cwd: &Path,
        env: &Env,
        stdin: &str,
        extra: &[(&str, &str)],
    ) -> Out {
        let mut child = Command::new(program)
            .args(args)
            .current_dir(cwd)
            .env("HOME", &env.home)
            .env("PATH", on_path(env))
            .env("XDG_CACHE_HOME", env.home.join(".cache"))
            .env("CLAUDE_CODE_SESSION_ID", env.session)
            .env("CLAUDE_PROJECT_DIR", &env.project)
            .env("GIT_CEILING_DIRECTORIES", &env.base)
            .envs(extra.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("spawn {program}: {error}"));
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(stdin.as_bytes())
            .expect("stdin write");
        let output = child.wait_with_output().expect("wait");
        Out {
            code: output.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        }
    }

    fn block(text: &str) -> String {
        let start = text.find("<!-- dx:begin -->").expect("begin marker");
        let end = text.find("<!-- dx:end -->").expect("end marker") + "<!-- dx:end -->".len();
        text.get(start..end)
            .expect("string slice within bounds")
            .replace("\r\n", "\n")
    }

    fn init(root: &Path, env: &Env) {
        let dx = env_file("DX_BIN");
        let path = dx_testing::fake_generate_bazel_path(
            &env.base.join("fake-bin"),
            &env_file("DX_FAKE_GENERATE"),
        );
        let python = env.base.join("fake-bin/python").display().to_string();
        let uv = env.base.join("fake-bin/uv").display().to_string();
        let out = run_env(
            dx.to_str().expect("utf8"),
            &[
                "init",
                "--apply",
                "--agents=claude,codex,gemini,copilot",
                "--workspace",
                root.to_str().expect("utf8"),
            ],
            root,
            env,
            "",
            &[
                ("PATH", path.as_str()),
                ("DX_UV_BIN", uv.as_str()),
                ("DX_UV_PYTHON", python.as_str()),
            ],
        );
        assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    }

    fn scratch_env(name: &str) -> (TempDir, PathBuf, Env) {
        let guard = scratch(name).unwrap();
        let base = guard.path().to_path_buf();
        let home = base.join("home");
        fs::create_dir_all(&home).expect("home");
        let root = base.join("app");
        fs::create_dir_all(&root).expect("root");
        let env = Env {
            base,
            home,
            project: root.clone(),
            session: "session-a",
        };
        (guard, root, env)
    }

    #[test]
    fn rules_dx_commits_what_dx_init_writes() {
        let (_guard, root, env) = scratch_env("dx-agents-drift-");
        init(&root, &env);
        assert_eq!(
            read(&root.join(".claude/settings.json")),
            read(&env_file("DX_CLAUDE_SETTINGS"))
        );
        assert_eq!(
            block(&read(&root.join("AGENTS.md"))),
            block(&read(&env_file("DX_AGENTS_MD")))
        );
    }

    fn hook_commands(settings: &str) -> Vec<(String, String)> {
        let parsed: Value = serde_json::from_str(settings).expect("settings json");
        let hooks = parsed["hooks"].as_object().expect("hooks");
        hooks
            .iter()
            .map(|(event, groups)| {
                let command = groups[0]["hooks"][0]["command"]
                    .as_str()
                    .expect("command")
                    .to_owned();
                (event.clone(), command)
            })
            .collect()
    }

    fn hook(commands: &[(String, String)], event: &str) -> String {
        commands
            .iter()
            .find(|entry| entry.0 == event)
            .map_or_else(|| panic!("no {event} hook"), |entry| entry.1.clone())
    }

    fn cache_dx(env: &Env, version: &str) {
        let os = if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x86_64"
        };
        let dir = env.home.join(".cache/dx/bin").join(version);
        fs::create_dir_all(&dir).expect("cache dir");
        let _copied =
            fs::copy(env_file("DX_BIN"), dir.join(format!("dx-{os}-{arch}"))).expect("cache dx");
    }

    fn consumer_repo(root: &Path, env: &Env, version: &str) {
        let origin = root.parent().expect("base").join("origin.git");
        drop(
            dx_test_scratch::git(
                root.parent().expect("base"),
                root.parent().expect("base"),
                &[
                    "init",
                    "--quiet",
                    "--bare",
                    "--initial-branch=main",
                    origin.to_str().expect("utf8"),
                ],
            )
            .unwrap(),
        );
        drop(
            dx_test_scratch::git(root, root, &["init", "--quiet", "--initial-branch=main"])
                .unwrap(),
        );
        write(
            &root.join("MODULE.bazel"),
            &format!(
                "module(name = \"consumer\")\n\nbazel_dep(name = \"rules_dx\", version = \"{version}\")\n"
            ),
        );
        init(root, env);
        cache_dx(env, version);
        drop(dx_test_scratch::git(root, root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(root, root, &["commit", "--quiet", "-m", "base"]).unwrap());
        drop(
            dx_test_scratch::git(
                root,
                root,
                &["remote", "add", "origin", origin.to_str().expect("utf8")],
            )
            .unwrap(),
        );
        drop(
            dx_test_scratch::git(root, root, &["push", "--quiet", "-u", "origin", "main"]).unwrap(),
        );
    }

    fn assert_guard_hook(root: &Path, env: &Env, guard: &str) {
        let blocked = run_with(
            "sh",
            &["-c", guard],
            root,
            env,
            "{\"tool_input\":{\"command\":\"git worktree add ../x\"}}",
        );
        assert_eq!(blocked.code, 2, "{}{}", blocked.stdout, blocked.stderr);
        assert!(
            blocked.stderr.contains("dx worktree add"),
            "{}",
            blocked.stderr
        );
        let allowed = run_with(
            "sh",
            &["-c", guard],
            root,
            env,
            "{\"tool_input\":{\"command\":\"ls\"}}",
        );
        assert_eq!(allowed.code, 0, "{}{}", allowed.stdout, allowed.stderr);
        let named = run_with(
            "sh",
            &["-c", guard],
            root,
            env,
            "{\"agent_id\":\"a1\",\"tool_input\":{\"command\":\"dx worktree release\"}}",
        );
        assert_eq!(named.code, 0, "{}{}", named.stdout, named.stderr);
        assert!(
            named
                .stdout
                .contains("export DX_WORKTREE_HOLDER='a1'\\ndx worktree release"),
            "{}",
            named.stdout
        );

        let test = run_with(
            "sh",
            &["-c", guard],
            root,
            env,
            "{\"agent_id\":\"a1\",\"tool_input\":{\"command\":\"dx test //x\"}}",
        );
        assert_eq!(test.code, 0, "{}{}", test.stdout, test.stderr);
        assert!(
            test.stdout
                .contains("export DX_WORKTREE_HOLDER='a1'\\ndx test //x"),
            "{}",
            test.stdout
        );
    }

    fn add_slot_and_refuse_second_session(
        launcher: &str,
        root: &Path,
        env: &Env,
        other: &Env,
    ) -> PathBuf {
        let added = run_with(
            launcher,
            &[
                "worktree",
                "add",
                "issue-1",
                "--create=origin/main",
                "--path-only",
            ],
            root,
            env,
            "",
        );
        assert_eq!(added.code, 0, "{}{}", added.stdout, added.stderr);
        let slot = PathBuf::from(added.stdout.trim());
        assert!(slot.join(".git").exists(), "{slot:?}");
        assert!(
            !slot.join("dx").exists(),
            "dx writes no launcher into a slot"
        );

        let taken = run_with(
            launcher,
            &["worktree", "add", "issue-1", "--path-only"],
            root,
            other,
            "",
        );
        assert_eq!(taken.code, 1, "{}{}", taken.stdout, taken.stderr);
        let busy = run_with(launcher, &["status"], &slot, other, "");
        assert_eq!(busy.code, 2, "{}{}", busy.stdout, busy.stderr);
        slot
    }

    fn assert_unknown_hook_keeps_leases(
        launcher: &str,
        root: &Path,
        env: &Env,
        remove: &str,
        remove_input: &str,
    ) {
        assert!(remove.contains("hook remove"), "{remove}");
        let before = run_with(launcher, &["worktree", "list"], root, env, "");
        assert_eq!(before.code, 0, "{}{}", before.stdout, before.stderr);
        let bogus = run_with(
            "sh",
            &["-c", &remove.replace("hook remove", "hook bogus")],
            root,
            env,
            remove_input,
        );
        assert_eq!(bogus.code, 2, "{}{}", bogus.stdout, bogus.stderr);
        assert!(
            bogus
                .stderr
                .contains("want one of: create, remove, stop, guard, bazel"),
            "{}",
            bogus.stderr
        );
        let after = run_with(launcher, &["worktree", "list"], root, env, "");
        let slots = |text: &str| {
            text.lines()
                .filter(|line| line.contains('\t'))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(
            slots(&before.stdout),
            slots(&after.stdout),
            "an unknown hook changed a lease"
        );
        assert!(
            slots(&after.stdout).contains("worktree-sub-one"),
            "{}",
            after.stdout
        );
    }

    fn assert_status_and_bazel_hook(launcher: &str, root: &Path, env: &Env) {
        let status = run_with(launcher, &["status"], root, env, "");
        assert!(
            status.stdout.contains("init: ok"),
            "{}{}",
            status.stdout,
            status.stderr
        );

        let bazel_hook = run_with(
            launcher,
            &["worktree", "hook", "bazel", "--", "build", "//..."],
            root,
            env,
            "",
        );
        assert_eq!(
            bazel_hook.code, 0,
            "{}{}",
            bazel_hook.stdout, bazel_hook.stderr
        );
        assert!(
            !bazel_hook.stderr.contains("refused"),
            "{}",
            bazel_hook.stderr
        );
    }

    #[test]
    fn an_agent_session_in_a_fresh_consumer_uses_the_launcher_and_hooks() {
        let (_guard, root, env) = scratch_env("dx-agents-consumer-");
        let version = dx_testing::rules_dx_source()
            .and_then(|source| dx_testing::rules_dx_version(&source))
            .expect("rules_dx version");
        consumer_repo(&root, &env, &version);

        let launcher = "dx";
        let version_run = run_with(launcher, &["--version"], &root, &env, "");
        assert_eq!(
            version_run.code, 0,
            "{}{}",
            version_run.stdout, version_run.stderr
        );

        let commands = hook_commands(&read(&root.join(".claude/settings.json")));
        assert_eq!(commands.len(), 4);

        let guard = hook(&commands, "PreToolUse");
        assert_guard_hook(&root, &env, &guard);

        let other = Env {
            base: env.base.clone(),
            home: env.home.clone(),
            project: root.clone(),
            session: "session-b",
        };
        let slot = add_slot_and_refuse_second_session(launcher, &root, &env, &other);

        let create = hook(&commands, "WorktreeCreate");
        let sub = run_with(
            "sh",
            &["-c", &create],
            &root,
            &env,
            &format!(
                "{{\"name\":\"sub one\",\"cwd\":{:?}}}",
                root.to_str().expect("utf8")
            ),
        );
        assert_eq!(sub.code, 0, "{}{}", sub.stdout, sub.stderr);
        let sub_path = PathBuf::from(sub.stdout.trim());
        assert!(sub_path.join(".git").exists(), "{sub_path:?}");
        assert_ne!(sub_path, slot);

        let remove = hook(&commands, "WorktreeRemove");
        let remove_input = format!(
            "{{\"worktree_path\":{:?}}}",
            sub_path.to_str().expect("utf8")
        );
        assert_unknown_hook_keeps_leases(launcher, &root, &env, &remove, &remove_input);

        let removed = run_with("sh", &["-c", &remove], &root, &env, &remove_input);
        assert_eq!(removed.code, 0, "{}{}", removed.stdout, removed.stderr);

        let released = run_with(launcher, &["worktree", "release"], &slot, &env, "");
        assert_eq!(released.code, 0, "{}{}", released.stdout, released.stderr);

        let again = run_with(
            launcher,
            &[
                "worktree",
                "add",
                "issue-2",
                "--create=origin/main",
                "--path-only",
            ],
            &root,
            &other,
            "",
        );
        assert_eq!(again.code, 0, "{}{}", again.stdout, again.stderr);
        let warm = PathBuf::from(again.stdout.trim());
        assert!(warm == slot || warm == sub_path, "{warm:?} is a new slot");

        assert_status_and_bazel_hook(launcher, &root, &env);
    }

    fn hook_repo(name: &str) -> (TempDir, PathBuf, Env) {
        let (guard, root, env) = scratch_env(name);
        let origin = root.parent().expect("base").join("origin.git");
        drop(
            dx_test_scratch::git(
                root.parent().expect("base"),
                root.parent().expect("base"),
                &[
                    "init",
                    "--quiet",
                    "--bare",
                    "--initial-branch=main",
                    origin.to_str().expect("utf8"),
                ],
            )
            .unwrap(),
        );
        drop(
            dx_test_scratch::git(&root, &root, &["init", "--quiet", "--initial-branch=main"])
                .unwrap(),
        );
        write(&root.join("MODULE.bazel"), "module(name = \"consumer\")\n");
        drop(dx_test_scratch::git(&root, &root, &["add", "."]).unwrap());
        drop(dx_test_scratch::git(&root, &root, &["commit", "--quiet", "-m", "base"]).unwrap());
        drop(
            dx_test_scratch::git(
                &root,
                &root,
                &["remote", "add", "origin", origin.to_str().expect("utf8")],
            )
            .unwrap(),
        );
        drop(
            dx_test_scratch::git(&root, &root, &["push", "--quiet", "-u", "origin", "main"])
                .unwrap(),
        );
        (guard, root, env)
    }

    #[test]
    fn hooks_ignore_bad_defaults_and_bad_input() {
        let (_guard, root, env) = hook_repo("dx-agents-hooks-");

        let dx_bin = env_file("DX_BIN");
        let dx = dx_bin.to_str().expect("utf8");
        let bad = [("DX_OUTPUT", "yaml")];
        let run = |args: &[&str], stdin: &str| run_env(dx, args, &root, &env, stdin, &bad);

        let allowed = run(
            &["worktree", "hook", "guard"],
            "{\"tool_input\":{\"command\":\"ls\"}}",
        );
        assert_eq!(allowed.code, 0, "{}{}", allowed.stdout, allowed.stderr);
        assert_eq!(allowed.stdout, "");
        let empty = run(&["worktree", "hook", "guard"], "");
        assert_eq!(empty.code, 0, "{}{}", empty.stdout, empty.stderr);
        assert!(
            empty.stderr.contains("command not checked"),
            "{}",
            empty.stderr
        );
        let blocked = run(
            &["worktree", "hook", "guard"],
            "{\"tool_input\":{\"command\":\"git worktree add ../x\"}}",
        );
        assert_eq!(blocked.code, 2, "{}{}", blocked.stdout, blocked.stderr);

        let bad_create = run(&["worktree", "hook", "create"], "");
        assert_eq!(
            bad_create.code, 1,
            "{}{}",
            bad_create.stdout, bad_create.stderr
        );

        let created = run(
            &["worktree", "hook", "create"],
            &format!(
                "{{\"name\":\"one\",\"cwd\":{:?}}}",
                root.to_str().expect("utf8")
            ),
        );
        assert_eq!(created.code, 0, "{}{}", created.stdout, created.stderr);
        assert_eq!(created.stdout.lines().count(), 1, "{}", created.stdout);
        let path = PathBuf::from(created.stdout.trim());
        assert!(path.join(".git").exists(), "{path:?}");

        let stopped = run(&["worktree", "hook", "stop"], "{\"agent_id\":\"one\"}");
        assert_eq!(stopped.code, 0, "{}{}", stopped.stdout, stopped.stderr);
        let removed = run(
            &["worktree", "hook", "remove"],
            &format!("{{\"worktree_path\":{:?}}}", path.to_str().expect("utf8")),
        );
        assert_eq!(removed.code, 0, "{}{}", removed.stdout, removed.stderr);

        let version = run(&["status"], "");
        assert_eq!(version.code, 2, "{}{}", version.stdout, version.stderr);
    }

    #[test]
    fn hooks_fall_back_to_the_bazel_run_working_directory() {
        let (_guard, root, env) = hook_repo("dx-agents-hooks-bazel-run-");
        let base = root.parent().expect("base");
        let runfiles = base.join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        let dx_bin = env_file("DX_BIN");
        let dx = dx_bin.to_str().expect("utf8");
        let user_dir = [
            ("BUILD_WORKSPACE_DIRECTORY", root.to_str().expect("utf8")),
            ("BUILD_WORKING_DIRECTORY", root.to_str().expect("utf8")),
        ];
        let run = |args: &[&str], stdin: &str| run_env(dx, args, &runfiles, &env, stdin, &user_dir);

        let created = run(&["worktree", "hook", "create"], "{\"name\":\"two\"}");
        assert_eq!(created.code, 0, "{}{}", created.stdout, created.stderr);
        assert_eq!(created.stdout.lines().count(), 1, "{}", created.stdout);
        let path = PathBuf::from(created.stdout.trim());
        assert!(path.join(".git").exists(), "{path:?}");
        assert!(
            path.starts_with(env.home.join(".cache/dx/worktrees/app")),
            "{path:?}"
        );

        let removed = run(
            &["worktree", "hook", "remove"],
            &format!("{{\"worktree_path\":{:?}}}", path.to_str().expect("utf8")),
        );
        assert_eq!(removed.code, 0, "{}{}", removed.stdout, removed.stderr);
    }
}
