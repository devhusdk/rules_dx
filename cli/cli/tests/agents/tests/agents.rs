#[cfg(test)]
mod tests {
    use dx_testing::cli::next_steps;
    use dx_testing::env_file;
    use dx_testing::{read, write};
    use serde_json::Value;
    use std::fs;
    use std::io::{ErrorKind, Write as _};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use dx_test_scratch::{TempDir, tempdir};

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

    fn on_path() -> std::ffi::OsString {
        let dx = dx_testing::dx_binary();
        dx_test_git::path_with_git([dx.parent().expect("dx is in a directory").to_path_buf()])
    }

    fn run_hook(command: &str, cwd: &Path, env: &Env, stdin: &str) -> Out {
        let mut words = command.split_whitespace();
        assert_eq!(words.next(), Some("dx"), "{command}");
        let args: Vec<&str> = words.collect();
        run_with(
            dx_testing::dx_binary().to_str().expect("utf8"),
            &args,
            cwd,
            env,
            stdin,
        )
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
        let mut command = Command::new(program);
        let mut child = dx_testing::hermetic_env(&mut command, &env.home)
            .args(args)
            .current_dir(cwd)
            .env("PATH", on_path())
            .env("CLAUDE_CODE_SESSION_ID", env.session)
            .env("CLAUDE_PROJECT_DIR", &env.project)
            .env("GIT_CEILING_DIRECTORIES", &env.base)
            .env("DX_RELEASE_BASE_URL", dx_testing::http::release_base())
            .envs(extra.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("spawn {program}: {error}"));
        let written = child
            .stdin
            .take()
            .expect("stdin")
            .write_all(stdin.as_bytes());
        if let Err(error) = written {
            // Why: a refused command may exit before it reads its input.
            assert_eq!(error.kind(), ErrorKind::BrokenPipe, "stdin write: {error}");
        }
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
        let dx = dx_testing::dx_binary();
        let fake = dx_testing::fake_generate_bazel_path(
            &env.base.join("fake-bin"),
            &env_file("DX_FAKE_GENERATE"),
        );
        let path = dx_test_git::path_with_git(std::env::split_paths(&fake));
        let path = path.to_str().expect("utf8");
        let python = env
            .base
            .join("fake-bin")
            .join(dx_path::host::host_filename("python"))
            .display()
            .to_string();
        let uv = env
            .base
            .join("fake-bin")
            .join(dx_path::host::host_filename("uv"))
            .display()
            .to_string();
        let mut args = vec![
            "init",
            "--apply",
            "--agents=claude,codex,gemini,copilot",
            "--workspace",
            root.to_str().expect("utf8"),
        ];
        args.extend(dx_testing::cli::host_license_args());
        let out = run_env(
            dx.to_str().expect("utf8"),
            &args,
            root,
            env,
            "",
            &[
                ("PATH", path),
                ("DX_UV_BIN", uv.as_str()),
                ("DX_UV_PYTHON", python.as_str()),
            ],
        );
        assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    }

    fn scratch_env(name: &str) -> (TempDir, PathBuf, Env) {
        let guard = tempdir(name);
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

    fn consumer_repo(root: &Path, env: &Env, version: &str) {
        let origin = root.parent().expect("base").join("origin.git");
        dx_test_git::init_bare(&origin, root.parent().expect("base"));
        dx_test_git::init_main(root, root);
        write(
            &root.join("MODULE.bazel"),
            format!(
                "module(name = \"consumer\")\n\nbazel_dep(name = \"rules_dx\", version = \"{version}\")\n"
            ),
        );
        init(root, env);
        dx_test_git::commit_all(root, root, "base");
        drop(dx_test_git::git_ok(
            root,
            root,
            &["remote", "add", "origin", origin.to_str().expect("utf8")],
        ));
        drop(dx_test_git::git_ok(
            root,
            root,
            &["push", "--quiet", "-u", "origin", "main"],
        ));
    }

    const GUARD_REFUSAL: &str =
        "dx: use `dx worktree add <branch>` instead of `git worktree add`\n";

    fn rewritten_command(stdout: &str) -> String {
        let output: Value = serde_json::from_str(stdout).expect("hook output json");
        assert_eq!(
            output["hookSpecificOutput"]["hookEventName"], "PreToolUse",
            "{stdout}"
        );
        output["hookSpecificOutput"]["updatedInput"]["command"]
            .as_str()
            .unwrap_or_else(|| panic!("no rewritten command: {stdout}"))
            .to_owned()
    }

    fn assert_guard_hook(root: &Path, env: &Env, guard: &str) {
        let blocked = run_hook(
            guard,
            root,
            env,
            "{\"tool_input\":{\"command\":\"git worktree add ../x\"}}",
        );
        assert_eq!(blocked.code, 2, "{}{}", blocked.stdout, blocked.stderr);
        assert_eq!(
            (blocked.stdout.as_str(), blocked.stderr.as_str()),
            ("", GUARD_REFUSAL)
        );
        let allowed = run_hook(guard, root, env, "{\"tool_input\":{\"command\":\"ls\"}}");
        assert_eq!(allowed.code, 0, "{}{}", allowed.stdout, allowed.stderr);
        assert_eq!((allowed.stdout.as_str(), allowed.stderr.as_str()), ("", ""));
        let named = run_hook(
            guard,
            root,
            env,
            "{\"agent_id\":\"a1\",\"tool_input\":{\"command\":\"dx worktree release\"}}",
        );
        assert_eq!(named.code, 0, "{}{}", named.stdout, named.stderr);
        assert_eq!(
            rewritten_command(&named.stdout),
            "export DX_WORKTREE_HOLDER='a1'\ndx worktree release"
        );

        let test = run_hook(
            guard,
            root,
            env,
            "{\"agent_id\":\"a1\",\"tool_input\":{\"command\":\"dx test //x\"}}",
        );
        assert_eq!(test.code, 0, "{}{}", test.stdout, test.stderr);
        assert_eq!(
            rewritten_command(&test.stdout),
            "export DX_WORKTREE_HOLDER='a1'\ndx test //x"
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

    fn slot_rows(list: &str) -> Vec<Vec<&str>> {
        list.lines()
            .filter(|line| line.contains('\t'))
            .map(|line| line.split('\t').collect())
            .collect()
    }

    fn assert_unknown_hook_keeps_leases(
        launcher: &str,
        root: &Path,
        env: &Env,
        remove_input: &str,
    ) {
        let before = run_with(launcher, &["worktree", "list"], root, env, "");
        assert_eq!(before.code, 0, "{}{}", before.stdout, before.stderr);
        let bogus = run_hook("dx worktree hook bogus", root, env, remove_input);
        assert_eq!(bogus.code, 2, "{}{}", bogus.stdout, bogus.stderr);
        assert_eq!(
            bogus.stderr.lines().next(),
            Some(
                "dx: unknown dx worktree hook \"bogus\": want one of: create, remove, stop, guard, bazel"
            ),
            "{}",
            bogus.stderr
        );
        let after = run_with(launcher, &["worktree", "list"], root, env, "");
        assert_eq!(
            slot_rows(&before.stdout),
            slot_rows(&after.stdout),
            "an unknown hook changed a lease"
        );
        let branches: Vec<&str> = slot_rows(&after.stdout).iter().map(|row| row[1]).collect();
        assert_eq!(
            branches,
            ["issue-1", "worktree-sub-one"],
            "{}",
            after.stdout
        );
    }

    fn assert_status_and_bazel_hook(launcher: &str, root: &Path, env: &Env) {
        let status = run_with(
            launcher,
            &["status", "--output=json", "--all"],
            root,
            env,
            "",
        );
        assert_eq!(status.code, 0, "{}{}", status.stdout, status.stderr);
        let events = dx_testing::cli::json_events(&status.stdout);
        let init: Vec<(&Value, &Value)> = dx_testing::cli::events_of_kind(&events, "status")
            .into_iter()
            .filter(|event| event["name"] == "init")
            .map(|event| (&event["severity"], &event["detail"]))
            .collect();
        assert_eq!(
            init,
            [(
                &Value::from("info"),
                &Value::from("every file dx init writes is current")
            )],
            "{}",
            status.stdout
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
        assert_eq!(
            (bazel_hook.stdout.as_str(), bazel_hook.stderr.as_str()),
            ("", "")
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
        assert_eq!(
            commands,
            [
                ("PreToolUse", "dx worktree hook guard"),
                ("SubagentStop", "dx worktree hook stop"),
                ("WorktreeCreate", "dx worktree hook create"),
                ("WorktreeRemove", "dx worktree hook remove"),
            ]
            .map(|(event, command)| (event.to_owned(), command.to_owned()))
        );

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
        let sub = run_hook(
            &create,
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
        assert_unknown_hook_keeps_leases(launcher, &root, &env, &remove_input);

        let removed = run_hook(&remove, &root, &env, &remove_input);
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
        dx_test_git::init_bare(&origin, root.parent().expect("base"));
        dx_test_git::init_main(&root, &root);
        write(&root.join("MODULE.bazel"), "module(name = \"consumer\")\n");
        dx_test_git::commit_all(&root, &root, "base");
        drop(dx_test_git::git_ok(
            &root,
            &root,
            &["remote", "add", "origin", origin.to_str().expect("utf8")],
        ));
        drop(dx_test_git::git_ok(
            &root,
            &root,
            &["push", "--quiet", "-u", "origin", "main"],
        ));
        (guard, root, env)
    }

    #[test]
    fn hooks_ignore_bad_defaults_and_bad_input() {
        let (_guard, root, env) = hook_repo("dx-agents-hooks-");

        let dx_bin = dx_testing::dx_binary();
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
        assert_eq!(
            (empty.stdout.as_str(), empty.stderr.as_str()),
            (
                "",
                "dx worktree: hook guard: hook input: EOF while parsing a value at line 1 column 0; pass the agent's hook JSON on stdin; command not checked\n"
            )
        );
        let blocked = run(
            &["worktree", "hook", "guard"],
            "{\"tool_input\":{\"command\":\"git worktree add ../x\"}}",
        );
        assert_eq!(blocked.code, 2, "{}{}", blocked.stdout, blocked.stderr);
        assert_eq!(
            (blocked.stdout.as_str(), blocked.stderr.as_str()),
            ("", GUARD_REFUSAL)
        );

        let bad_create = run(&["worktree", "hook", "create"], "");
        assert_eq!(
            bad_create.code, 1,
            "{}{}",
            bad_create.stdout, bad_create.stderr
        );
        assert_eq!(
            (bad_create.stdout.as_str(), bad_create.stderr.lines().next()),
            (
                "",
                Some(
                    "dx: bad_hook_input: hook input: EOF while parsing a value at line 1 column 0; pass the agent's hook JSON on stdin"
                )
            )
        );
        assert_eq!(
            next_steps(&bad_create.stderr).len(),
            1,
            "{}",
            bad_create.stderr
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
        assert_eq!(
            version.stderr.lines().next(),
            Some("dx: unknown --output \"yaml\": want text|json"),
            "{}",
            version.stderr
        );
    }

    #[test]
    fn hooks_fall_back_to_the_bazel_run_working_directory() {
        let (_guard, root, env) = hook_repo("dx-agents-hooks-bazel-run-");
        let base = root.parent().expect("base");
        let runfiles = base.join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        let dx_bin = dx_testing::dx_binary();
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
        assert_eq!(
            path.parent(),
            Some(env.home.join(".cache/dx/worktrees/app").as_path())
        );

        let removed = run(
            &["worktree", "hook", "remove"],
            &format!("{{\"worktree_path\":{:?}}}", path.to_str().expect("utf8")),
        );
        assert_eq!(removed.code, 0, "{}{}", removed.stdout, removed.stderr);
    }
}
