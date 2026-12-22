#[cfg(test)]
mod tests {
    use core::fmt::Write as _;
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    use std::io::Write as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};

    use dx_shim::protocol;
    use dx_shim::spec;

    #[cfg(unix)]
    use release_server::Reply;
    use release_server::Server;

    const CHILDREN: i32 = 4;
    const VERSION: &str = "1.2.3";
    const SPEC: &str = r#"{"binary": "bazel-bin/cli/cli/dx", "flags": ".cache/dx/shim_flags.json", "target": "//cli/cli:dx"}"#;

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
            server.release(VERSION, &asset, &fake, &fake);
            let workspace = dx_test_scratch::tempdir("dx-shim-");
            fs::write(workspace.path().join("MODULE.bazel"), module(VERSION)).expect("module");
            Self {
                server,
                cache: dx_test_scratch::tempdir("dx-shim-"),
                outputs: dx_test_scratch::tempdir("dx-shim-"),
                workspace,
            }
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

        fn place_built_dx(&self) {
            let bazel_bin = self.workspace.path().join("bazel-bin");
            let dir = self.outputs.path().join("cli/cli");
            fs::create_dir_all(&dir).expect("bazel-bin");
            if !bazel_bin.exists() {
                dx_os_sys_core::fs::link_dir(self.outputs.path(), &bazel_bin)
                    .expect("bazel-bin link");
            }
            let built = dir.join(dx_path::host::host_filename("dx"));
            dx_testing::copy_executable(&dx_testing::env_file("DX_FAKE_BIN"), &built);
            dx_os_sys_core::fs::make_writable(&built);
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

    fn write_spec(root: &Path, spec: &str) {
        let file = root.join(spec::SPEC_FILE);
        fs::create_dir_all(file.parent().expect("spec dir")).expect("spec dir");
        fs::write(file, spec).expect("spec");
    }

    fn rules_dx_repo(root: &Path) {
        fs::write(root.join("MODULE.bazel"), "module(name = \"rules_dx\")\n").expect("module");
        write_spec(root, SPEC);
    }

    fn module(version: &str) -> String {
        format!("module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"{version}\")\n")
    }

    fn stdout(output: &Output) -> String {
        String::from_utf8_lossy(&output.stdout).into_owned()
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
            .env(
                "DX_RELEASE_BASE_URL",
                release_server::dead_base().expect("dead base"),
            )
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
        fixture.server.release("1.2.4", &asset, &fake, &fake);
        fs::write(
            fixture.workspace.path().join("MODULE.bazel"),
            module("1.2.4"),
        )
        .expect("bump");
        let (bin, log) = Fixture::stub_bazel();
        let output = fixture.run_with_bazel(bin.path(), &["x", "y"]);
        dx_testing::assert_success(&output);
        assert_eq!(stdout(&output), "shim=1\narg=[x]\narg=[y]\n");
        assert!(fixture.cache.path().join("bin/1.2.4").is_dir());
        assert!(!log.exists(), "bazel must not run for a release");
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
        fixture.place_built_dx();
        let output = fixture.run_with_bazel(bin.path(), &["b"]);
        dx_testing::assert_success(&output);
        assert_eq!(stdout(&output), "shim=1\narg=[b]\n");
        let calls = fs::read_to_string(log).expect("log");
        assert_eq!(
            calls,
            "run @rules_dx//dx/launch:dx -- a\nbuild //cli/cli:dx\n"
        );
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[test]
    fn the_rules_dx_repo_skips_bazel_only_while_inputs_and_binary_match_its_last_build() {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let (bin, log) = Fixture::stub_bazel();
        rules_dx_repo(root);
        fs::write(root.join("main.rs"), "fn main() {}\n").expect("source");
        fixture.place_built_dx();
        dx_os_sys_core::fs::make_writable(bin.path());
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

        let moved = fixture.outputs.path().join("tool");
        fs::create_dir_all(&moved).expect("moved dir");
        let built = moved.join(dx_path::host::host_filename("dx"));
        dx_testing::copy_executable(&dx_testing::env_file("DX_FAKE_BIN"), &built);
        dx_os_sys_core::fs::make_writable(&built);
        write_spec(
            root,
            r#"{"binary": "bazel-bin/tool/dx", "flags": "tool.json", "target": "//tool:dx"}"#,
        );
        assert_eq!(run("three"), "build //tool:dx");
        fs::write(
            root.join("tool.json"),
            r#"{"startup": [], "options": ["--x"]}"#,
        )
        .expect("flags");
        assert_eq!(run("four"), "build --x //tool:dx");
        fs::remove_file(
            fixture
                .outputs
                .path()
                .join("cli/cli")
                .join(dx_path::host::host_filename("dx")),
        )
        .expect("old binary");
        assert_eq!(run("five"), "build --x //tool:dx");
        assert_eq!(fixture.server.hits(), 0usize);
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
            fs::read_to_string(self.bin.path().join("calls")).expect("log")
        }

        fn commit(&self, marker: &str) {
            fs::write(self.root().join("marker"), marker).expect("marker");
            dx_test_git::commit_all(self.root(), self.root(), marker);
        }

        fn new() -> Self {
            let fixture = Fixture::new();
            let bin = dx_test_scratch::tempdir("dx-shim-");
            let script = format!(
                "#!/bin/sh\necho \"$(pwd) $*\" >> '{}'\n[ \"$(cat marker)\" != broken ] || exit 1\nmkdir -p bazel-bin/cli/cli\nprintf '#!/bin/sh\\necho \"shim=$DX_SHIM cwd=$(pwd) $*\"\\n' > bazel-bin/cli/cli/dx\nchmod +x bazel-bin/cli/cli/dx\n",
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
            let mut path = self.bin.path().as_os_str().to_owned();
            path.push(":");
            path.push(env::var_os("PATH").unwrap_or_default());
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
    fn a_multi_line_dep_runs_bazel() {
        let fixture = Fixture::new();
        fs::write(
            fixture.workspace.path().join("MODULE.bazel"),
            format!("bazel_dep(\n    name = \"rules_dx\",\n    version = \"{VERSION}\",\n)\n"),
        )
        .expect("module");
        let (bin, log) = Fixture::stub_bazel();
        let output = fixture.run_with_bazel(bin.path(), &["m"]);
        dx_testing::assert_success(&output);
        assert_eq!(stderr(&output), "");
        assert_eq!(
            fs::read_to_string(log).expect("log"),
            "run @rules_dx//dx/launch:dx -- m\n"
        );
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[test]
    fn dx_version_env_still_uses_the_sidecar() {
        let fixture = Fixture::new();
        fs::remove_file(fixture.workspace.path().join("MODULE.bazel")).expect("rm");
        let output = fixture
            .command(fixture.workspace.path(), &["x"])
            .env("DX_VERSION", VERSION)
            .run_output()
            .expect("run");
        dx_testing::assert_success(&output);
        assert!(fixture.server.hits() >= 2usize);
        let where_output = fixture
            .command(fixture.workspace.path(), &["shim", "where"])
            .env("DX_VERSION", VERSION)
            .run_output()
            .expect("run");
        assert!(stdout(&where_output).contains("source: DX_VERSION\n"));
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
        assert_eq!(release_server::leftovers(&dir), Vec::<String>::new());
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
    #[test]
    fn sigterm_mid_download_leaves_no_part_file() {
        use core::time::Duration;
        let fixture = Fixture::new();
        let (asset, _) = release_server::host_asset().expect("supported host");
        fixture
            .server
            .route(&format!("/v{VERSION}/{asset}"), Reply::Stall);
        let mut child = fixture
            .command(fixture.workspace.path(), &["--version"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn launcher");
        let dir = fixture.cache.path().join("bin").join(VERSION);
        let has_part = || {
            fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        };
        dx_test_wait::watch_until(
            &dir.join("download"),
            "a download starting",
            Duration::from_secs(20),
            has_part,
        )
        .expect("download starts");
        let _killed = Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .run_status()
            .expect("kill");
        let status = child.wait().expect("wait");
        assert_eq!(status.code(), Some(143i32));
        assert!(!has_part());
    }
}
