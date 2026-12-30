#[cfg(test)]
mod tests {
    use core::fmt::Write as _;
    use dx_testing::CommandExt as _;
    use dx_testing::http::{GRPC_ACCEPTS, GRPC_REJECTS, grpc_cache};
    use std::env;
    use std::fs;
    use std::io::Write as _;
    use std::path::{Path, PathBuf};
    #[cfg(unix)]
    use std::process::ExitStatus;
    use std::process::{Command, Output, Stdio};

    use dx_shim::protocol;
    use dx_shim::spec;
    use serde_json::Value;

    #[cfg(unix)]
    use release_server::Reply;
    use release_server::Server;

    const CHILDREN: i32 = 4;
    const VERSION: &str = "1.2.3";
    const SPEC: &str = r#"{"binary": "bazel-bin/cli/cli/dx", "flags": ".cache/dx/shim_flags.json", "target": "//cli/cli:dx"}"#;

    const CACHED_MODULE: &str = "module(name = \"rules_dx\")\ndx = use_extension(\"//core:extensions.bzl\", \"dx\")\ndx.settings(cache_key_header = \"x-buildbuddy-api-key\")\n";
    const CACHE: &str = "--config=dx_remote_cache";
    const KEY: (&str, &str) = ("DX_REMOTE_CACHE_KEY", "secret-key");

    struct Fixture {
        cache: dx_test_scratch::TempDir,
        outputs: dx_test_scratch::TempDir,
        server: Server,
        workspace: dx_test_scratch::TempDir,
    }

    impl Fixture {
        fn command(&self, cwd: &Path, args: &[&str]) -> Command {
            let mut command = Command::new(launcher_bin());
            let _cleared = command.env_clear();
            let _configured = dx_testing::hermetic_env(&mut command, self.cache.path())
                .args(args)
                .current_dir(cwd)
                .env("DX_RELEASE_BASE_URL", self.server.base());
            if let Some(root) = env::var_os("SystemRoot") {
                let _root = command.env("SystemRoot", root);
            }
            command
        }

        fn new() -> Self {
            let server = Server::start().expect("server");
            let (asset, _) = release_server::host_asset().expect("supported host");
            let fake = fake_dx();
            server.release(VERSION, &asset, &fake).expect("release");
            let workspace = dx_test_scratch::tempdir("dx-shim-");
            fs::write(workspace.path().join("MODULE.bazel"), module(VERSION)).expect("module");
            write_lock(workspace.path(), VERSION, &fake);
            Self {
                server,
                cache: dx_test_scratch::tempdir("dx-shim-"),
                outputs: dx_test_scratch::tempdir("dx-shim-"),
                workspace,
            }
        }

        fn cached_dx(&self) -> PathBuf {
            let (_, file) = release_server::host_asset().expect("supported host");
            self.cache.path().join("bin").join(VERSION).join(file)
        }

        fn run(&self, args: &[&str]) -> Output {
            self.command(self.workspace.path(), args)
                .run_output()
                .expect("run launcher")
        }

        fn run_with_bazel(&self, bin: &Path, args: &[&str]) -> Output {
            self.command(self.workspace.path(), args)
                .env("PATH", bin)
                .env("DX_STUB_CALLS", bin.join("calls"))
                .run_output()
                .expect("run launcher")
        }

        fn built_tree(&self) -> PathBuf {
            self.outputs.path().join("execroot/_main/bazel-out/bin")
        }

        fn place_built_dx(&self) {
            let bazel_bin = self.workspace.path().join("bazel-bin");
            let dir = self.built_tree().join("cli/cli");
            fs::create_dir_all(&dir).expect("bazel-bin");
            fs::create_dir_all(self.outputs.path().join("external")).expect("external");
            if !bazel_bin.exists() {
                dx_os_sys_core::fs::link_dir(&self.built_tree(), &bazel_bin)
                    .expect("bazel-bin link");
            }
            let built = dir.join(dx_path::host::host_filename("dx"));
            dx_testing::copy_executable(&dx_testing::env_file("DX_FAKE_BIN"), &built);
            dx_tool_sys::fs::make_writable(&built);
        }

        fn stub_bazel() -> (dx_test_scratch::TempDir, PathBuf) {
            let bin = dx_test_scratch::tempdir("dx-shim-");
            let log = bin.path().join("calls");
            drop(dx_testing::stub_tool(bin.path(), "bazel"));
            (bin, log)
        }
    }

    fn fake_dx() -> Vec<u8> {
        fs::read(dx_testing::env_file("DX_FAKE_BIN")).expect("fake dx")
    }

    fn launcher_bin() -> PathBuf {
        let raw = env::var_os("DX_SHIM_BIN")
            .map(|_| dx_testing::env_file("DX_SHIM_BIN"))
            .or_else(|| option_env!("CARGO_BIN_EXE_dx").map(PathBuf::from))
            .expect("DX_SHIM_BIN");
        fs::canonicalize(raw).expect("launcher binary")
    }

    fn write_lock(root: &Path, version: &str, binary: &[u8]) {
        let (asset, _) = release_server::host_asset().expect("supported host");
        let sha256 = dx_digest::sha256_hex(binary);
        fs::write(
            root.join("MODULE.bazel.lock"),
            format!(
                r#"{{"facts": {{"@@rules_dx+//core:extensions.bzl%dx_prebuilt": {{"{version}": {{"{asset}": "{sha256}"}}}}}}}}"#
            ),
        )
        .expect("lock");
    }

    fn write_spec(root: &Path, spec: &str) {
        let file = root.join(spec::SPEC_FILE);
        fs::create_dir_all(file.parent().expect("spec dir")).expect("spec dir");
        fs::write(file, spec).expect("spec");
    }

    fn record_no_flags(root: &Path) {
        spec::Spec::read(root)
            .expect("spec")
            .write_flags(root, &spec::Flags::default())
            .expect("flags");
    }

    fn rules_dx_repo(root: &Path) {
        fs::write(root.join("MODULE.bazel"), "module(name = \"rules_dx\")\n").expect("module");
        write_spec(root, SPEC);
        record_no_flags(root);
    }

    fn module(version: &str) -> String {
        format!("module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"{version}\")\n")
    }

    fn stdout(output: &Output) -> String {
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn events(output: &Output) -> Vec<Value> {
        stdout(output)
            .lines()
            .map(|line| serde_json::from_str(line).expect("event"))
            .collect()
    }

    fn stderr(output: &Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    #[test]
    fn passes_args_through_unchanged() {
        let fixture = Fixture::new();
        let args = [
            "a b",
            "\"quoted\"",
            "it's",
            "\u{fc}n\u{ef}c\u{f8}d\u{e9} \u{2713}",
            "",
            "--flag=x y",
        ];
        let output = fixture.run(&args);
        dx_testing::assert_success(&output);
        let mut want = String::from("shim=1\n");
        for arg in args {
            writeln!(want, "arg=[{arg}]").expect("write");
        }
        assert_eq!(stdout(&output), want);
        assert_eq!(stderr(&output), "");
    }

    #[cfg(unix)]
    #[test]
    fn passes_non_utf8_args_through() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;
        let fixture = Fixture::new();
        let raw = OsStr::from_bytes(b"\xff\xfe");
        let output = fixture
            .command(fixture.workspace.path(), &[])
            .arg(raw)
            .run_output()
            .expect("run");
        dx_testing::assert_success(&output);
        assert!(output.stdout.ends_with(b"arg=[\xff\xfe]\n"));
    }

    #[test]
    fn inherits_stdin_and_stdout() {
        let fixture = Fixture::new();
        let mut child = fixture
            .command(fixture.workspace.path(), &["stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(b"piped input\n")
            .expect("write");
        let output = child.wait_with_output().expect("wait");
        dx_testing::assert_success(&output);
        assert!(stdout(&output).ends_with("arg=[stdin]\npiped input\n"));
    }

    #[test]
    fn exit_codes_pass_through() {
        let fixture = Fixture::new();
        let codes: [i32; 3] = [0, 3, 42];
        for code in codes {
            let output = fixture.run(&["exit", &code.to_string()]);
            dx_testing::assert_exit_code(&output, code);
        }
    }

    #[cfg(unix)]
    #[test]
    fn signal_exit_passes_through() {
        use std::os::unix::process::ExitStatusExt as _;
        let fixture = Fixture::new();
        let output = fixture.run(&["kill"]);
        assert_eq!(output.status.signal(), Some(15i32));
        let mut shell = Command::new("/bin/sh");
        let _cleared = shell.env_clear();
        let shell = dx_testing::hermetic_env(&mut shell, fixture.cache.path())
            .arg("-c")
            .arg("\"$0\" kill; echo $?")
            .arg(launcher_bin())
            .current_dir(fixture.workspace.path())
            .env("DX_RELEASE_BASE_URL", fixture.server.base())
            .run_output()
            .expect("sh");
        assert_eq!(stdout(&shell).lines().last(), Some("143"));
    }

    #[test]
    fn second_run_is_offline() {
        let fixture = Fixture::new();
        dx_testing::assert_success(&fixture.run(&["one"]));
        let output = fixture
            .command(fixture.workspace.path(), &["two"])
            .env("DX_RELEASE_BASE_URL", release_server::DEAD_BASE)
            .run_output()
            .expect("run");
        dx_testing::assert_success(&output);
        assert!(stdout(&output).ends_with("arg=[two]\n"));
    }

    #[test]
    fn bumping_the_bazel_dep_fetches_that_release() {
        let fixture = Fixture::new();
        let (asset, _) = release_server::host_asset().expect("supported host");
        let fake = fake_dx();
        fixture
            .server
            .release("1.2.4", &asset, &fake)
            .expect("release");
        let root = fixture.workspace.path();
        fs::write(root.join("MODULE.bazel"), module("1.2.4")).expect("bump");
        write_lock(root, "1.2.4", &fake);
        let (bin, log) = Fixture::stub_bazel();
        let output = fixture.run_with_bazel(bin.path(), &["x", "y"]);
        dx_testing::assert_success(&output);
        assert_eq!(stdout(&output), "shim=1\narg=[x]\narg=[y]\n");
        assert!(fixture.cache.path().join("bin/1.2.4").is_dir());
        assert!(!log.exists(), "bazel must not run for a release");
    }

    #[test]
    fn a_release_the_lock_does_not_pin_runs_through_bazel() {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let (bin, log) = Fixture::stub_bazel();
        fs::write(root.join("MODULE.bazel"), module("1.2.4")).expect("bump");
        dx_testing::assert_success(&fixture.run_with_bazel(bin.path(), &["bumped"]));
        fs::write(root.join("MODULE.bazel"), module(VERSION)).expect("module");
        fs::remove_file(root.join("MODULE.bazel.lock")).expect("rm lock");
        dx_testing::assert_success(&fixture.run_with_bazel(bin.path(), &["unlocked"]));
        assert_eq!(
            fs::read_to_string(log).expect("log"),
            "run --check_direct_dependencies=off @rules_dx//dx/launch:dx -- bumped\nrun --check_direct_dependencies=off @rules_dx//dx/launch:dx -- unlocked\n"
        );
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[test]
    fn a_lock_check_through_bazel_leaves_the_lock_alone() {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let (bin, log) = Fixture::stub_bazel();
        fs::remove_file(root.join("MODULE.bazel.lock")).expect("rm lock");
        for words in [&["lock"][..], &["lock", "--apply"]] {
            dx_testing::assert_success(&fixture.run_with_bazel(bin.path(), words));
        }
        assert_eq!(
            fs::read_to_string(log).expect("log"),
            "run --check_direct_dependencies=off --lockfile_mode=off @rules_dx//dx/launch:dx -- lock\nrun --check_direct_dependencies=off @rules_dx//dx/launch:dx -- lock --apply\n"
        );
    }

    #[test]
    fn a_binary_the_lock_does_not_pin_is_never_run() {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        write_lock(root, VERSION, b"the pinned dx");
        let output = fixture.run(&["x"]);
        dx_testing::assert_exit_code(&output, 1);
        assert_eq!(stdout(&output), "");
        let message = stderr(&output);
        for part in [
            dx_digest::sha256_hex(b"the pinned dx"),
            dx_digest::sha256_hex(&fake_dx()),
        ] {
            assert!(message.contains(&part), "{message}");
        }
        assert!(!fixture.cached_dx().exists());
    }

    #[test]
    fn a_cached_binary_that_changed_is_not_run_until_it_is_deleted() {
        let fixture = Fixture::new();
        let (bin, log) = Fixture::stub_bazel();
        dx_testing::assert_success(&fixture.run(&["one"]));
        let hits = fixture.server.hits();
        let cached = fixture.cached_dx();
        let changed = [fake_dx(), b"changed".to_vec()].concat();
        fs::write(&cached, &changed).expect("change");
        for _ in 0i32..2i32 {
            let output = fixture.run_with_bazel(bin.path(), &["two"]);
            dx_testing::assert_exit_code(&output, 1);
            assert_eq!(stdout(&output), "");
            let message = stderr(&output);
            for part in [
                cached.display().to_string(),
                dx_digest::sha256_hex(&fake_dx()),
                dx_digest::sha256_hex(&changed),
            ] {
                assert!(message.contains(&part), "{message}");
            }
        }
        assert_eq!(fixture.server.hits(), hits);
        assert!(!log.exists(), "bazel must not hide a changed binary");
        fs::remove_file(&cached).expect("delete");
        let output = fixture.run(&["three"]);
        dx_testing::assert_success(&output);
        assert_eq!(stdout(&output), "shim=1\narg=[three]\n");
    }

    #[test]
    fn a_newer_version_downloads_its_archive_and_keeps_the_older_binary() {
        const NEWER: &str = "1.3.0";
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let (asset, file) = release_server::host_asset().expect("supported host");
        let newer = [fake_dx(), b"newer".to_vec()].concat();
        dx_testing::assert_success(&fixture.run(&["old"]));
        fixture
            .server
            .release(NEWER, &asset, &newer)
            .expect("release");
        fs::write(root.join("MODULE.bazel"), module(NEWER)).expect("module");
        write_lock(root, NEWER, &newer);
        let hits = fixture.server.hits();
        let output = fixture.run(&["new"]);
        dx_testing::assert_success(&output);
        assert_eq!(stdout(&output), "shim=1\narg=[new]\n");
        assert_eq!(fixture.server.hits(), hits + 1);
        let installed = fixture.cache.path().join("bin").join(NEWER).join(file);
        assert_eq!(fs::read(installed).expect("newer dx"), newer);
        assert_eq!(fs::read(fixture.cached_dx()).expect("older dx"), fake_dx());
    }

    #[test]
    fn a_source_override_or_the_rules_dx_repo_runs_bazel_from_source() {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let (bin, log) = Fixture::stub_bazel();
        fs::write(
            root.join("MODULE.bazel"),
            format!(
                "{}local_path_override(\n    module_name = \"rules_dx\",\n    path = \"../rules_dx\",\n)\n",
                module(VERSION)
            ),
        )
        .expect("override");
        dx_testing::assert_success(&fixture.run_with_bazel(bin.path(), &["a"]));
        fs::write(
            root.join("MODULE.bazel"),
            format!("module(name = \"rules_dx\")\n{}", module(VERSION)),
        )
        .expect("override");
        write_spec(root, SPEC);
        record_no_flags(root);
        fixture.place_built_dx();
        let output = fixture.run_with_bazel(bin.path(), &["b"]);
        dx_testing::assert_success(&output);
        assert_eq!(stdout(&output), "shim=1\narg=[b]\n");
        let calls = fs::read_to_string(log).expect("log");
        assert_eq!(
            calls,
            "run --check_direct_dependencies=off @rules_dx//dx/launch:dx -- a\nbuild //cli/cli:dx\n"
        );
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[test]
    fn a_stale_generated_include_is_refreshed_by_a_dx_built_from_the_rules_dx_source() {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let (bin, _) = Fixture::stub_bazel();
        let source = dx_test_scratch::tempdir("dx-shim-");
        write_spec(source.path(), SPEC);
        fixture.place_built_dx();
        fs::write(
            root.join("MODULE.bazel"),
            format!(
                "{}local_path_override(\n    module_name = \"rules_dx\",\n    path = \"../rules_dx\",\n)\ninclude(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n",
                module(VERSION)
            ),
        )
        .expect("module");
        let location = format!(
            "{}/dx/launch/BUILD.bazel:1:1: alias rule @@rules_dx+//dx/launch:dx\n",
            source.path().display()
        );
        let reply = |name: &str, text: &str| fs::write(bin.path().join(name), text).expect(name);
        reply("bazel.exit", "0");
        reply("bazel.query.stdout", &location);
        reply(
            "bazel.stdout",
            &format!("{}\n", fixture.built_tree().display()),
        );
        let run = |args: &[&str]| {
            drop(fs::remove_file(bin.path().join("bazel.calls")));
            let output = fixture.run_with_bazel(bin.path(), args);
            dx_testing::assert_success(&output);
            let calls = dx_testing::read(&bin.path().join("bazel.calls"));
            let verbs = calls
                .lines()
                .map(|call| call.split('=').next().unwrap_or_default().to_owned())
                .collect::<Vec<_>>();
            (stdout(&output), verbs)
        };

        assert_eq!(run(&["generate", "--apply"]).1, ["build", "run"]);

        reply("bazel.build.exit", "1");
        assert_eq!(run(&["build", "//..."]).1, ["run"]);

        let (out, verbs) = run(&["generate", "--apply"]);
        assert_eq!(out, "shim=1\narg=[generate]\narg=[--apply]\n");
        assert_eq!(
            verbs,
            ["build", "query", "--max_idle_secs", "--max_idle_secs"]
        );

        fs::write(
            root.join("MODULE.bazel"),
            format!(
                "{}local_path_override(\n    module_name = \"rules_dx\",\n    path = \"../rules_dx\",\n)\n",
                module(VERSION)
            ),
        )
        .expect("module without the include");
        assert_eq!(run(&["generate", "--apply"]).1, ["run"]);
        assert_eq!(
            run(&["init", "--apply"]).1,
            ["build", "query", "--max_idle_secs", "--max_idle_secs"]
        );
    }

    #[test]
    fn the_rules_dx_repo_skips_bazel_only_while_inputs_and_binary_match_its_last_build() {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let (bin, log) = Fixture::stub_bazel();
        rules_dx_repo(root);
        fs::write(root.join("main.rs"), "fn main() {}\n").expect("source");
        fixture.place_built_dx();
        dx_tool_sys::fs::make_writable(bin.path());
        let settle = || {
            dx_test_scratch::settle_tree(root).expect("settle workspace");
            dx_test_scratch::settle_tree(bin.path()).expect("settle bazel");
            dx_test_scratch::settle_tree(fixture.outputs.path()).expect("settle outputs");
        };
        let builds = |arg: &str| {
            let output = fixture.run_with_bazel(bin.path(), &[arg]);
            dx_testing::assert_success(&output);
            assert_eq!(stdout(&output), format!("shim=1\narg=[{arg}]\n"));
            fs::read_to_string(&log)
                .expect("log")
                .matches("build //cli/cli:dx\n")
                .count()
        };
        settle();
        assert_eq!(builds("one"), 1);
        assert_eq!(builds("two"), 1);
        fs::write(root.join("main.rs"), "fn main() { edited() }\n").expect("edit");
        assert_eq!(builds("three"), 2);
        assert_eq!(builds("four"), 3);
        settle();
        assert_eq!(builds("five"), 4);
        assert_eq!(builds("six"), 4);
        fixture.place_built_dx();
        dx_test_scratch::settle_tree(fixture.outputs.path()).expect("settle outputs");
        assert_eq!(builds("seven"), 5);
        assert_eq!(builds("eight"), 5);
        let host = dx_test_scratch::tempdir("dx-shim-");
        let sdk = host.path().join("sdk.conf");
        let marker = fixture.outputs.path().join("external/+sdk.marker");
        let recorded = sdk.display().to_string().replace('\\', "/");
        fs::write(&marker, format!("0123\nFILE:{recorded} ENOENT\n")).expect("marker");
        fs::write(root.join("main.rs"), "fn main() { again() }\n").expect("edit");
        settle();
        assert_eq!(builds("nine"), 6);
        assert_eq!(builds("ten"), 6);
        fs::write(&sdk, "installed").expect("host file");
        assert_eq!(builds("eleven"), 7);
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[cfg(unix)]
    #[test]
    fn the_rules_dx_repo_skips_bazel_right_after_a_build_that_replaced_dx() {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let bin = dx_test_scratch::tempdir("dx-shim-");
        let log = bin.path().join("calls");
        let script = format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nnext=bazel-bin/cli/cli/next\nprintf '#!/bin/sh\\necho \"shim=$DX_SHIM $*\"\\n' > $next\n/bin/chmod +x $next\n/bin/mv $next bazel-bin/cli/cli/dx\n",
            log.display()
        );
        dx_testing::executable_script(&bin.path().join("bazel"), &script);
        rules_dx_repo(root);
        fixture.place_built_dx();
        dx_test_scratch::settle_tree(root).expect("settle workspace");
        dx_test_scratch::settle_tree(bin.path()).expect("settle bazel");
        dx_test_scratch::settle_tree(fixture.outputs.path()).expect("settle outputs");
        for arg in ["one", "two", "three"] {
            let output = fixture
                .command(root, &[arg])
                .env("PATH", bin.path())
                .run_output()
                .expect("run launcher");
            dx_testing::assert_success(&output);
            assert_eq!(stdout(&output), format!("shim=1 {arg}\n"));
            let calls = fs::read_to_string(&log).expect("log");
            assert_eq!(calls, "build //cli/cli:dx\n");
        }
    }

    #[test]
    fn the_rules_dx_repo_builds_and_runs_what_its_spec_and_recorded_flags_name() {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let (bin, log) = Fixture::stub_bazel();
        rules_dx_repo(root);
        fixture.place_built_dx();
        let run = |arg: &str| {
            let output = fixture.run_with_bazel(bin.path(), &[arg]);
            dx_testing::assert_success(&output);
            assert_eq!(stdout(&output), format!("shim=1\narg=[{arg}]\n"));
            let calls = fs::read_to_string(&log).expect("log");
            calls.lines().last().expect("a build").to_owned()
        };
        assert_eq!(run("one"), "build //cli/cli:dx");

        let flags = spec::Flags::new(
            vec!["--max_idle_secs=5".to_owned()],
            vec!["--config=dev".to_owned()],
        );
        let current = spec::Spec::read(root).expect("spec");
        current.write_flags(root, &flags).expect("flags");
        assert_eq!(
            run("two"),
            "--max_idle_secs=5 build --config=dev //cli/cli:dx"
        );

        let moved = fixture.built_tree().join("tool");
        fs::create_dir_all(&moved).expect("moved dir");
        let built = moved.join(dx_path::host::host_filename("dx"));
        dx_testing::copy_executable(&dx_testing::env_file("DX_FAKE_BIN"), &built);
        dx_tool_sys::fs::make_writable(&built);
        write_spec(
            root,
            r#"{"binary": "bazel-bin/tool/dx", "flags": "tool.json", "target": "//tool:dx"}"#,
        );
        record_no_flags(root);
        assert_eq!(run("three"), "build //tool:dx");
        fs::write(
            root.join("tool.json"),
            r#"{"startup": [], "options": ["--x"]}"#,
        )
        .expect("flags");
        assert_eq!(run("four"), "build --x //tool:dx");
        fs::remove_file(
            fixture
                .built_tree()
                .join("cli/cli")
                .join(dx_path::host::host_filename("dx")),
        )
        .expect("old binary");
        assert_eq!(run("five"), "build --x //tool:dx");
        assert_eq!(fixture.server.hits(), 0usize);
    }

    fn cached_build(answer: &'static str, vars: &[(&str, &str)], recorded: &[&str]) -> Vec<String> {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let (port, _log) = grpc_cache(move |_| answer).expect("cache");
        fs::write(root.join("MODULE.bazel"), CACHED_MODULE).expect("module");
        fs::write(
            root.join(".bazelrc"),
            format!("common:dx_remote_cache --remote_cache=grpc://127.0.0.1:{port}\n"),
        )
        .expect("bazelrc");
        write_spec(
            root,
            r#"{"binary": "bazel-bin/cli/cli/dx", "flags": "f.json", "options": ["--config=dev"], "target": "//cli/cli:dx"}"#,
        );
        if !recorded.is_empty() {
            let options = recorded.iter().map(|&flag| flag.to_owned()).collect();
            spec::Spec::read(root)
                .expect("spec")
                .write_flags(root, &spec::Flags::new(Vec::new(), options))
                .expect("flags");
        }
        fixture.place_built_dx();
        let (bin, log) = Fixture::stub_bazel();
        let output = fixture
            .command(root, &["x"])
            .env("PATH", bin.path())
            .env("DX_STUB_CALLS", &log)
            .envs(vars.iter().copied())
            .run_output()
            .expect("run launcher");
        dx_testing::assert_success(&output);
        let call = fs::read_to_string(&log).expect("log");
        assert!(!call.contains(KEY.1), "the key is in the arguments");
        let words: Vec<String> = call.split_whitespace().map(str::to_owned).collect();
        assert_eq!(words.last().map(String::as_str), Some("//cli/cli:dx"));
        words
    }

    #[test]
    fn the_first_build_of_a_fresh_clone_uses_the_remote_cache_when_a_key_works() {
        const READ_ONLY: &str = "--noremote_upload_local_results";
        for (vars, answer, cache, read_only) in [
            (vec![], GRPC_ACCEPTS, false, false),
            (vec![KEY], GRPC_ACCEPTS, true, false),
            (vec![KEY], GRPC_REJECTS, false, false),
            (
                vec![KEY, ("DX_REMOTE_CACHE_OFF", "1")],
                GRPC_ACCEPTS,
                false,
                false,
            ),
            (
                vec![KEY, ("DX_REMOTE_CACHE_READ_ONLY", "1")],
                GRPC_ACCEPTS,
                true,
                true,
            ),
        ] {
            let words = cached_build(answer, &vars, &[]);
            for (flag, wanted) in [
                ("--config=dev", true),
                (CACHE, cache),
                (READ_ONLY, read_only),
            ] {
                assert_eq!(
                    words.iter().any(|word| word == flag),
                    wanted,
                    "{vars:?} {flag}: {words:?}"
                );
            }
        }
    }

    #[test]
    fn recorded_flags_lose_the_remote_cache_once_the_key_is_rejected() {
        for (answer, want) in [
            (GRPC_ACCEPTS, vec!["build", CACHE, "//cli/cli:dx"]),
            (
                GRPC_REJECTS,
                vec!["build", CACHE, "--remote_cache=", "//cli/cli:dx"],
            ),
        ] {
            assert_eq!(cached_build(answer, &[KEY], &[CACHE]), want);
        }
    }

    #[cfg(unix)]
    struct SourceRepo {
        bin: dx_test_scratch::TempDir,
        fixture: Fixture,
    }

    #[cfg(unix)]
    impl SourceRepo {
        fn build_dir(&self) -> PathBuf {
            let dirs = fs::read_dir(self.fixture.cache.path().join("source"))
                .expect("source")
                .map(|entry| fs::canonicalize(entry.expect("entry").path()).expect("build dir"))
                .collect::<Vec<_>>();
            let [dir] = dirs.as_slice() else {
                panic!("one build dir: {dirs:?}");
            };
            dir.clone()
        }

        fn builds(&self) -> String {
            fs::read_to_string(self.bin.path().join("calls"))
                .expect("log")
                .split_inclusive('\n')
                .flat_map(|call| call.split_inclusive(' '))
                .filter(|word| !word.starts_with("--") || word.starts_with("--max_idle_secs="))
                .collect()
        }

        fn commit(&self, marker: &str) {
            fs::write(self.root().join("marker"), marker).expect("marker");
            dx_test_git::commit_all(self.root(), self.root(), marker);
        }

        fn new() -> Self {
            let fixture = Fixture::new();
            let bin = dx_test_scratch::tempdir("dx-shim-");
            let script = format!(
                "#!/bin/sh\necho \"$(pwd) $*\" >> '{}'\n[ \"$(cat marker)\" != broken ] || {{ echo 'ERROR: lib.rs:1: mismatched types' >&2; exit 7; }}\nmkdir -p bazel-bin/cli/cli\nprintf '#!/bin/sh\\necho \"shim=$DX_SHIM cwd=$(pwd) $*\"\\n' > bazel-bin/cli/cli/dx\nchmod +x bazel-bin/cli/cli/dx\n",
                bin.path().join("calls").display()
            );
            dx_testing::executable_script(&bin.path().join("bazel"), &script);
            let repo = Self { bin, fixture };
            rules_dx_repo(repo.root());
            dx_test_git::init_main(repo.root(), repo.root());
            repo.commit("one");
            repo
        }

        fn output(&self, cwd: &Path, args: &[&str]) -> Output {
            let path = dx_test_git::path_with_git([self.bin.path().to_path_buf()]);
            self.fixture
                .command(cwd, args)
                .env("PATH", path)
                .run_output()
                .expect("run launcher")
        }

        fn root(&self) -> &Path {
            self.fixture.workspace.path()
        }

        fn runs(&self, cwd: &Path, args: &[&str]) {
            let output = self.output(cwd, args);
            dx_testing::assert_success(&output);
            assert_eq!(
                stdout(&output),
                format!("shim=1 cwd={} {}\n", cwd.display(), args.join(" "))
            );
        }

        fn slot(&self, slots: &dx_test_scratch::TempDir) -> PathBuf {
            let slot = fs::canonicalize(slots.path()).expect("slots").join("1");
            drop(dx_test_git::git_ok(
                self.root(),
                self.root(),
                &[
                    "worktree",
                    "add",
                    "--quiet",
                    "-b",
                    "topic",
                    &slot.to_string_lossy(),
                ],
            ));
            slot
        }
    }

    #[cfg(unix)]
    #[test]
    fn worktree_in_the_main_checkout_runs_dx_built_from_head_elsewhere() {
        let repo = SourceRepo::new();
        let here = fs::canonicalize(repo.root()).expect("canonical");
        fs::write(here.join("dirty"), "uncommitted").expect("dirty");
        repo.runs(&here, &["worktree", "list"]);
        repo.runs(&here, &["worktree", "list"]);
        let dir = repo.build_dir();
        let src = dir.join("src");
        let built = format!("{} --max_idle_secs=600 build //cli/cli:dx\n", src.display());
        assert_eq!(repo.builds(), built);
        assert_eq!(
            fs::read_to_string(dir.join("checkout")).expect("checkout"),
            here.to_string_lossy()
        );
        assert_eq!(
            fs::read_to_string(src.join("marker")).expect("marker"),
            "one"
        );
        assert!(!src.join("dirty").exists());

        drop(dx_test_git::git_ok(
            &here,
            &here,
            &["mv", "marker", "other"],
        ));
        drop(dx_test_git::git_ok(
            &here,
            &here,
            &["commit", "-q", "-m", "two"],
        ));
        repo.runs(&here, &["worktree", "list"]);
        assert_eq!(repo.builds(), built.repeat(2));
        assert!(!src.join("marker").exists());
        assert_eq!(fs::read_to_string(src.join("other")).expect("other"), "one");

        repo.runs(&here, &["check"]);
        assert_eq!(
            repo.builds(),
            format!("{built}{built}{} build //cli/cli:dx\n", here.display())
        );
    }

    #[cfg(unix)]
    #[test]
    fn worktree_in_a_slot_runs_the_last_build_of_the_main_checkout() {
        let repo = SourceRepo::new();
        let slots = dx_test_scratch::tempdir("dx-shim-");
        let slot = repo.slot(&slots);
        fs::write(slot.join("marker"), "changed in the slot").expect("marker");

        repo.runs(&slot, &["worktree", "release"]);
        let dir = repo.build_dir();
        let src = dir.join("src");
        let built = format!("{} --max_idle_secs=600 build //cli/cli:dx\n", src.display());
        assert_eq!(repo.builds(), built);
        assert_eq!(
            fs::read_to_string(src.join("marker")).expect("marker"),
            "one"
        );

        fs::write(slot.join("marker"), "changed again").expect("marker");
        repo.commit("two");
        fs::remove_dir_all(src.join("bazel-bin")).expect("pruned output base");
        for args in [
            ["worktree", "release"].as_slice(),
            &["worktree", "--help"],
            &["worktree", "release", "--help"],
            &["--verbose", "worktree", "list"],
        ] {
            repo.runs(&slot, args);
        }
        assert_eq!(repo.builds(), built);

        let here = fs::canonicalize(repo.root()).expect("canonical");
        repo.runs(&here, &["worktree", "list"]);
        assert_eq!(repo.builds(), built.repeat(2));

        fs::write(dir.join("index.lock"), "").expect("killed git");
        repo.commit("broken");
        dx_testing::assert_exit_code(&repo.output(&here, &["worktree", "list"]), 1);
        assert_eq!(repo.builds(), built.repeat(3));
        repo.runs(&slot, &["worktree", "release"]);
        assert_eq!(repo.builds(), built.repeat(3));

        repo.commit("two");
        repo.runs(&here, &["worktree", "list"]);
        assert_eq!(repo.builds(), built.repeat(3));

        repo.runs(&slot, &["check"]);
        assert_eq!(
            repo.builds(),
            format!("{}{} build //cli/cli:dx\n", built.repeat(3), slot.display())
        );
    }

    #[cfg(unix)]
    #[test]
    fn version_builds_dx_in_the_main_checkout_and_reads_the_module_in_a_slot() {
        let repo = SourceRepo::new();
        let slots = dx_test_scratch::tempdir("dx-shim-");
        let slot = repo.slot(&slots);
        fs::write(
            slot.join("MODULE.bazel"),
            "module(\n    name = \"rules_dx\",\n    version = \"9.8.7\",\n)\n",
        )
        .expect("module");
        for flag in ["--version", "-V"] {
            let output = repo.output(&slot, &[flag]);
            dx_testing::assert_success(&output);
            assert_eq!(stdout(&output), "dx 9.8.7\n");
        }
        assert!(!repo.bin.path().join("calls").exists(), "bazel ran");

        let here = fs::canonicalize(repo.root()).expect("canonical");
        repo.runs(&here, &["--version"]);
        assert_eq!(
            repo.builds(),
            format!("{} build //cli/cli:dx\n", here.display())
        );

        repo.runs(&slot, &["--help"]);
        assert_eq!(
            repo.builds(),
            format!(
                "{} build //cli/cli:dx\n{} build //cli/cli:dx\n",
                here.display(),
                slot.display()
            )
        );
    }

    #[test]
    fn a_module_without_a_rules_dx_dep_stops_with_the_next_step() {
        let fixture = Fixture::new();
        fs::write(
            fixture.workspace.path().join("MODULE.bazel"),
            "module(name = \"app\")\n",
        )
        .expect("module");
        let (bin, log) = Fixture::stub_bazel();
        let output = fixture.run_with_bazel(bin.path(), &["m"]);
        dx_testing::assert_exit_code(&output, 1);
        let text = stderr(&output);
        assert!(
            text.contains("MODULE.bazel") && text.contains("add bazel_dep(name = \"rules_dx\""),
            "{text}"
        );
        assert!(!log.exists(), "bazel ran");
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[test]
    fn dx_version_runs_only_the_binary_dx_sha256_names() {
        let fixture = Fixture::new();
        fs::remove_file(fixture.workspace.path().join("MODULE.bazel")).expect("rm");
        let run = |args: &[&str], sha256: Option<&str>| {
            let mut command = fixture.command(fixture.workspace.path(), args);
            let _versioned = command.env("DX_VERSION", VERSION);
            if let Some(value) = sha256 {
                let _pinned = command.env("DX_SHA256", value);
            }
            command.run_output().expect("run")
        };
        let unpinned = run(&["x"], None);
        dx_testing::assert_exit_code(&unpinned, 2);
        assert!(
            stderr(&unpinned).contains("DX_SHA256"),
            "{}",
            stderr(&unpinned)
        );
        assert_eq!(fixture.server.hits(), 0usize);
        let sha256 = dx_digest::sha256_hex(&fake_dx());
        let output = run(&["x"], Some(&sha256));
        dx_testing::assert_success(&output);
        assert_eq!(stdout(&output), "shim=1\narg=[x]\n");
        let located = run(&["shim", "where"], Some(&sha256));
        assert!(stdout(&located).contains("source: DX_VERSION\n"));
        let other = dx_digest::sha256_hex(b"other");
        dx_testing::assert_exit_code(&run(&["x"], Some(&other)), 1);
    }

    #[test]
    fn ssl_cert_file_replaces_the_trust_store_for_the_download() {
        let fixture = Fixture::new();
        let missing = fixture.cache.path().join("missing.pem");
        let output = fixture
            .command(fixture.workspace.path(), &[])
            .env("SSL_CERT_FILE", &missing)
            .run_output()
            .expect("run");
        dx_testing::assert_exit_code(&output, 1);
        assert_eq!(stdout(&output), "");
        let prefix = format!("dx: SSL_CERT_FILE={}: ", missing.display());
        let message = stderr(&output);
        assert!(message.starts_with(&prefix), "{message}");
        assert!(message.contains("docs/proxy-and-ca.html"), "{message}");
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[test]
    fn concurrent_first_runs_share_one_download() {
        let fixture = Fixture::new();
        let children: Vec<_> = (0i32..CHILDREN)
            .map(|code| {
                fixture
                    .command(fixture.workspace.path(), &["exit", &code.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn()
                    .expect("spawn")
            })
            .collect();
        for (code, child) in (0i32..CHILDREN).zip(children) {
            let output = child.wait_with_output().expect("wait");
            dx_testing::assert_exit_code(&output, code);
        }
        let dir = fixture.cache.path().join("bin").join(VERSION);
        let (_, file) = release_server::host_asset().expect("supported host");
        let mut names: Vec<String> = fs::read_dir(&dir)
            .expect("dir")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, [file.clone(), format!("{file}.sha256")]);
    }

    #[test]
    fn shim_version_and_where() {
        let fixture = Fixture::new();
        let output = fixture.run(&["shim", "version"]);
        dx_testing::assert_exit_code(&output, 0);
        assert_eq!(
            stdout(&output),
            format!("dx-shim {}\n", protocol::SHIM_VERSION)
        );
        let located = fixture.run(&["shim", "where"]);
        dx_testing::assert_exit_code(&located, 0);
        let text = stdout(&located);
        assert!(
            text.starts_with(&format!("version: {VERSION}\nsource: MODULE.bazel\n")),
            "{text}"
        );
        assert!(text.ends_with("cached: no\n"), "{text}");
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[cfg(unix)]
    #[test]
    fn where_prints_a_non_utf8_binary_path_byte_for_byte() {
        use std::ffi::OsString;
        use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
        let fixture = Fixture::new();
        let mut raw = fixture.cache.path().as_os_str().as_bytes().to_vec();
        raw.extend_from_slice(b"/\xff\xfe");
        let cache = OsString::from_vec(raw.clone());
        let output = fixture
            .command(fixture.workspace.path(), &["shim", "where"])
            .env("DX_CACHE_DIR", &cache)
            .run_output()
            .expect("run launcher");
        dx_testing::assert_exit_code(&output, 0);
        assert!(
            output
                .stdout
                .windows(raw.len())
                .any(|window| window == raw.as_slice()),
            "{}",
            stdout(&output)
        );
    }

    #[test]
    fn a_failure_is_a_json_event_when_json_is_wanted() {
        let fixture = Fixture::new();
        fs::write(
            fixture.workspace.path().join("MODULE.bazel"),
            "module(name = \"app\")\n",
        )
        .expect("module");
        let agent = Some(("CLAUDECODE", "1"));
        for (args, var, json) in [
            (&["test", "--output=json"][..], None, true),
            (&["test", "--output", "json"], None, true),
            (&["test", "-ojson"], None, true),
            (&["test"], Some(("DX_OUTPUT", "json")), true),
            (&["test"], agent, true),
            (&["test"], None, false),
            (&["test", "--output=text"], agent, false),
            (&["run", "//app", "--", "--output=json"], None, false),
        ] {
            let output = fixture
                .command(fixture.workspace.path(), args)
                .envs(var)
                .run_output()
                .expect("run launcher");
            dx_testing::assert_exit_code(&output, 1);
            assert!(stderr(&output).starts_with("dx: "), "{args:?} {var:?}");
            let events = events(&output);
            let codes = events
                .iter()
                .map(|event| (event["event"].as_str(), event["code"].as_str()))
                .collect::<Vec<_>>();
            let want = [
                (Some("error"), Some("invalid_config")),
                (Some("command_finished"), None),
            ];
            assert_eq!(
                codes,
                if json { &want[..] } else { &[] },
                "{args:?} {var:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_dx_build_reports_the_error_and_not_the_bazel_command_line() {
        let repo = SourceRepo::new();
        repo.commit("broken");
        let here = fs::canonicalize(repo.root()).expect("canonical");
        let output = repo.output(&here, &["test", "--output=json"]);
        dx_testing::assert_exit_code(&output, 1);
        let text = stderr(&output);
        assert!(
            text.starts_with("ERROR: lib.rs:1: mismatched types\n"),
            "{text}"
        );
        assert!(!text.contains("//cli/cli:dx"), "{text}");
        let events = events(&output);
        let [error, finished] = events.as_slice() else {
            panic!("an error and the end: {events:?}");
        };
        assert_eq!(error["code"], "bazel_failed");
        assert_eq!(error["exit_code"], 7);
        assert_eq!(error["excerpt"], "ERROR: lib.rs:1: mismatched types");
        assert_eq!(finished["exit_code"], 1);
    }

    #[test]
    fn unknown_shim_commands_are_usage_errors() {
        let fixture = Fixture::new();
        for (args, want) in [
            (&["shim", "prune"][..], "'prune'"),
            (&["shim", "bogus"], "'bogus'"),
            (&["shim"], "needs a command"),
            (&["shim", "version", "--check"], "takes no arguments"),
        ] {
            let output = fixture.run(args);
            assert_eq!(output.status.code(), Some(2i32), "{args:?}");
            let text = stderr(&output);
            assert!(text.starts_with("dx: "), "{args:?}: {text}");
            assert!(text.contains(want), "{args:?}: {text}");
        }
    }

    #[cfg(unix)]
    fn interrupt_download(fixture: &Fixture, signal: &str) -> ExitStatus {
        let (asset, _) = release_server::host_asset().expect("supported host");
        fixture.server.route(
            &format!("/v{VERSION}/{}", protocol::archive_name(&asset)),
            Reply::Stall,
        );
        let mut child = fixture
            .command(fixture.workspace.path(), &["--version"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn launcher");
        let cached = fixture.cached_dx();
        let dir = cached.parent().expect("dir");
        dx_test_wait::watch_until(
            &dir.join("download"),
            "a download starting",
            dx_test_wait::time_left(),
            || has_part(dir),
        )
        .expect("download starts");
        let _killed = Command::new("kill")
            .args([signal, &child.id().to_string()])
            .run_status()
            .expect("kill");
        child.wait().expect("wait")
    }

    #[cfg(unix)]
    fn has_part(dir: &Path) -> bool {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
    }

    #[cfg(unix)]
    fn assert_the_next_run_downloads_dx(fixture: &Fixture) {
        assert!(!fixture.cached_dx().exists());
        let (asset, _) = release_server::host_asset().expect("supported host");
        fixture
            .server
            .release(VERSION, &asset, &fake_dx())
            .expect("release");
        let output = fixture.run(&["after"]);
        dx_testing::assert_success(&output);
        assert_eq!(stdout(&output), "shim=1\narg=[after]\n");
    }

    #[cfg(unix)]
    #[test]
    fn sigterm_mid_download_leaves_no_part_file() {
        let fixture = Fixture::new();
        let status = interrupt_download(&fixture, "-TERM");
        assert_eq!(status.code(), Some(143i32));
        assert!(!has_part(fixture.cached_dx().parent().expect("dir")));
        assert_the_next_run_downloads_dx(&fixture);
    }

    #[cfg(unix)]
    #[test]
    fn a_download_killed_midway_never_runs() {
        use std::os::unix::process::ExitStatusExt as _;
        let fixture = Fixture::new();
        let status = interrupt_download(&fixture, "-KILL");
        assert_eq!(status.signal(), Some(9i32));
        assert_the_next_run_downloads_dx(&fixture);
    }
}
