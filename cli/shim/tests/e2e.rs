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

    #[cfg(unix)]
    use release_server::Reply;
    use release_server::Server;

    const CHILDREN: i32 = 4;
    const VERSION: &str = "1.2.3";

    struct Fixture {
        cache: dx_test_scratch::TempDir,
        server: Server,
        workspace: dx_test_scratch::TempDir,
    }

    impl Fixture {
        fn command(&self, cwd: &Path, args: &[&str]) -> Command {
            let mut command = Command::new(launcher_bin());
            let _configured = command
                .args(args)
                .current_dir(cwd)
                .env_clear()
                .env("HOME", self.cache.path())
                .env("USERPROFILE", self.cache.path())
                .env("DX_CACHE_DIR", self.cache.path())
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
            let workspace = dx_test_scratch::scratch("dx-shim-").expect("workspace");
            fs::write(workspace.path().join("MODULE.bazel"), module(VERSION)).expect("module");
            Self {
                server,
                cache: dx_test_scratch::scratch("dx-shim-").expect("cache"),
                workspace,
            }
        }

        fn run(&self, args: &[&str]) -> Output {
            self.command(self.workspace.path(), args)
                .run_output()
                .expect("run launcher")
        }

        #[cfg(unix)]
        fn run_with_bazel(&self, bin: &Path, args: &[&str]) -> Output {
            self.command(self.workspace.path(), args)
                .env("PATH", bin)
                .run_output()
                .expect("run launcher")
        }

        #[cfg(unix)]
        fn stub_bazel() -> (dx_test_scratch::TempDir, PathBuf) {
            let bin = dx_test_scratch::scratch("dx-shim-").expect("bin");
            let log = bin.path().join("calls");
            let script = format!("#!/bin/sh\necho \"$@\" >> '{}'\n", log.display());
            let path = bin.path().join("bazel");
            dx_testing::executable_script(&path, &script);
            (bin, log)
        }
    }

    fn fake_dx() -> Vec<u8> {
        fs::read(env::var("DX_FAKE_BIN").expect("DX_FAKE_BIN")).expect("fake dx")
    }

    fn launcher_bin() -> PathBuf {
        let raw = env::var("DX_SHIM_BIN")
            .ok()
            .or_else(|| option_env!("CARGO_BIN_EXE_dx").map(str::to_owned))
            .expect("DX_SHIM_BIN");
        fs::canonicalize(raw).expect("launcher binary")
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
        assert!(output.status.success(), "{}", stderr(&output));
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
        assert!(output.status.success(), "{}", stderr(&output));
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
        assert!(output.status.success());
        assert!(stdout(&output).ends_with("arg=[stdin]\npiped input\n"));
    }

    #[test]
    fn exit_codes_pass_through() {
        let fixture = Fixture::new();
        let codes: [i32; 3] = [0, 3, 42];
        for code in codes {
            let output = fixture.run(&["exit", &code.to_string()]);
            assert_eq!(output.status.code(), Some(code));
        }
    }

    #[cfg(unix)]
    #[test]
    fn signal_exit_passes_through() {
        use std::os::unix::process::ExitStatusExt as _;
        let fixture = Fixture::new();
        let output = fixture.run(&["kill"]);
        assert_eq!(output.status.signal(), Some(15i32));
        let shell = Command::new("/bin/sh")
            .arg("-c")
            .arg("\"$0\" kill; echo $?")
            .arg(launcher_bin())
            .current_dir(fixture.workspace.path())
            .env_clear()
            .env("DX_CACHE_DIR", fixture.cache.path())
            .env("DX_RELEASE_BASE_URL", fixture.server.base())
            .run_output()
            .expect("sh");
        assert_eq!(stdout(&shell).lines().last(), Some("143"));
    }

    #[test]
    fn second_run_is_offline() {
        let fixture = Fixture::new();
        assert!(fixture.run(&["one"]).status.success());
        let output = fixture
            .command(fixture.workspace.path(), &["two"])
            .env(
                "DX_RELEASE_BASE_URL",
                release_server::dead_base().expect("dead base"),
            )
            .run_output()
            .expect("run");
        assert!(output.status.success(), "{}", stderr(&output));
        assert!(stdout(&output).ends_with("arg=[two]\n"));
    }

    #[test]
    fn finds_module_bazel_from_a_nested_directory() {
        let fixture = Fixture::new();
        let nested = fixture.workspace.path().join("a/b/c");
        fs::create_dir_all(&nested).expect("nested");
        let output = fixture.command(&nested, &["x"]).run_output().expect("run");
        assert!(output.status.success(), "{}", stderr(&output));
        let (_, file) = release_server::host_asset().expect("supported host");
        assert!(
            fixture
                .cache
                .path()
                .join("bin")
                .join(VERSION)
                .join(file)
                .is_file()
        );
    }

    #[test]
    fn dx_version_env_overrides_module_bazel() {
        let fixture = Fixture::new();
        let (asset, _) = release_server::host_asset().expect("supported host");
        let fake = fake_dx();
        fixture.server.release("4.5.6", &asset, &fake, &fake);
        let output = fixture
            .command(fixture.workspace.path(), &[])
            .env("DX_VERSION", "4.5.6")
            .run_output()
            .expect("run");
        assert!(output.status.success(), "{}", stderr(&output));
        assert!(fixture.cache.path().join("bin/4.5.6").is_dir());
        assert!(!fixture.cache.path().join("bin").join(VERSION).exists());
    }

    #[cfg(unix)]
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
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(stdout(&output), "shim=1\narg=[x]\narg=[y]\n");
        assert!(fixture.cache.path().join("bin/1.2.4").is_dir());
        assert!(!log.exists(), "bazel must not run for a release");
    }

    #[cfg(unix)]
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
        assert!(fixture.run_with_bazel(bin.path(), &["a"]).status.success());
        fs::write(
            root.join("MODULE.bazel"),
            format!("module(name = \"rules_dx\")\n{}", module(VERSION)),
        )
        .expect("override");
        assert!(fixture.run_with_bazel(bin.path(), &["b"]).status.success());
        let calls = fs::read_to_string(log).expect("log");
        assert_eq!(calls, "run @rules_dx//:dx -- a\nrun //cli/cli:dx -- b\n");
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[cfg(unix)]
    fn git(root: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args([
                "-c",
                "user.name=dx",
                "-c",
                "user.email=dx@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(root)
            .run_output()
            .expect("git");
        assert!(output.status.success(), "{}", stderr(&output));
    }

    #[cfg(unix)]
    #[test]
    fn worktree_in_the_main_checkout_runs_dx_built_from_head_elsewhere() {
        let fixture = Fixture::new();
        let root = fixture.workspace.path();
        let bin = dx_test_scratch::scratch("dx-shim-").expect("bin");
        let log = bin.path().join("calls");
        let script = format!(
            "#!/bin/sh\necho \"$(pwd) $*\" >> '{}'\nmkdir -p bazel-bin/cli/cli\nprintf '#!/bin/sh\\necho \"shim=$DX_SHIM cwd=$(pwd) $*\"\\n' > bazel-bin/cli/cli/dx\nchmod +x bazel-bin/cli/cli/dx\n",
            log.display()
        );
        dx_testing::executable_script(&bin.path().join("bazel"), &script);
        let mut path = bin.path().as_os_str().to_owned();
        path.push(":");
        path.push(env::var_os("PATH").unwrap_or_default());
        let run = |args: &[&str]| {
            let output = fixture
                .command(root, args)
                .env("PATH", &path)
                .run_output()
                .expect("run launcher");
            assert!(output.status.success(), "{}", stderr(&output));
            stdout(&output)
        };
        fs::write(root.join("MODULE.bazel"), "module(name = \"rules_dx\")\n").expect("module");
        fs::write(root.join("marker"), "one").expect("marker");
        git(root, &["init", "-q"]);
        git(root, &["add", "."]);
        git(root, &["commit", "-q", "-m", "one"]);
        fs::write(root.join("dirty"), "uncommitted").expect("dirty");

        let here = fs::canonicalize(root).expect("canonical");
        let expected = format!("shim=1 cwd={} worktree list\n", here.display());
        assert_eq!(run(&["worktree", "list"]), expected);
        assert_eq!(run(&["worktree", "list"]), expected);
        let sources = fs::read_dir(fixture.cache.path().join("source"))
            .expect("source")
            .map(|entry| entry.expect("entry").path().join("src"))
            .collect::<Vec<_>>();
        let [src] = sources.as_slice() else {
            panic!("one build dir: {sources:?}");
        };
        let src_dir = fs::canonicalize(src).expect("src");
        let built = format!(
            "{} --max_idle_secs=600 build //cli/cli:dx\n",
            src_dir.display()
        );
        assert_eq!(fs::read_to_string(&log).expect("log"), built);
        let checkout = src.parent().expect("build dir").join("checkout");
        assert_eq!(
            fs::read_to_string(checkout).expect("checkout"),
            here.to_string_lossy()
        );
        assert_eq!(
            fs::read_to_string(src.join("marker")).expect("marker"),
            "one"
        );
        assert!(!src.join("dirty").exists());

        git(root, &["rm", "-q", "marker"]);
        fs::write(root.join("other"), "two").expect("other");
        git(root, &["add", "other"]);
        git(root, &["commit", "-q", "-m", "two"]);
        assert_eq!(run(&["worktree", "list"]), expected);
        assert_eq!(fs::read_to_string(&log).expect("log"), built.repeat(2));
        assert!(!src.join("marker").exists());
        assert_eq!(fs::read_to_string(src.join("other")).expect("other"), "two");

        assert_eq!(run(&["check"]), "");
        let calls = fs::read_to_string(&log).expect("log");
        assert_eq!(
            calls,
            format!(
                "{built}{built}{} run //cli/cli:dx -- check\n",
                here.display()
            )
        );
    }

    #[cfg(unix)]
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
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(stderr(&output), "");
        assert_eq!(
            fs::read_to_string(log).expect("log"),
            "run @rules_dx//:dx -- m\n"
        );
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[cfg(unix)]
    #[test]
    fn dx_version_env_still_uses_the_sidecar() {
        let fixture = Fixture::new();
        fs::remove_file(fixture.workspace.path().join("MODULE.bazel")).expect("rm");
        let output = fixture
            .command(fixture.workspace.path(), &["x"])
            .env("DX_VERSION", VERSION)
            .run_output()
            .expect("run");
        assert!(output.status.success(), "{}", stderr(&output));
        assert!(fixture.server.hits() >= 2usize);
        let where_output = fixture
            .command(fixture.workspace.path(), &["shim", "where"])
            .env("DX_VERSION", VERSION)
            .run_output()
            .expect("run");
        assert!(stdout(&where_output).contains("source: DX_VERSION\n"));
    }

    #[test]
    fn bad_dx_version_is_a_usage_error() {
        let fixture = Fixture::new();
        let output = fixture
            .command(fixture.workspace.path(), &[])
            .env("DX_VERSION", "../../etc")
            .run_output()
            .expect("run");
        assert_eq!(output.status.code(), Some(2i32));
        assert!(stderr(&output).starts_with("dx: DX_VERSION must be a plain semver"));
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[test]
    fn plain_http_mirror_is_refused() {
        let fixture = Fixture::new();
        let output = fixture
            .command(fixture.workspace.path(), &[])
            .env("DX_RELEASE_BASE_URL", "http://example.com/r")
            .run_output()
            .expect("run");
        assert_eq!(output.status.code(), Some(2i32));
        assert!(stderr(&output).starts_with("dx: DX_RELEASE_BASE_URL must use https://"));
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
        assert_eq!(output.status.code(), Some(1i32));
        assert_eq!(stdout(&output), "");
        let prefix = format!("dx: SSL_CERT_FILE={}: ", missing.display());
        let message = stderr(&output);
        assert!(message.starts_with(&prefix), "{message}");
        assert!(message.contains("docs/proxy-and-ca.md"), "{message}");
        assert_eq!(fixture.server.hits(), 0usize);
    }

    #[test]
    fn checksum_mismatch_exits_1_and_runs_nothing() {
        let fixture = Fixture::new();
        let (asset, file) = release_server::host_asset().expect("supported host");
        fixture
            .server
            .release(VERSION, &asset, b"pwned", &fake_dx());
        let output = fixture.run(&[]);
        assert_eq!(output.status.code(), Some(1i32));
        assert_eq!(stdout(&output), "");
        assert!(stderr(&output).starts_with("dx: sha256 mismatch for "));
        let dir = fixture.cache.path().join("bin").join(VERSION);
        assert!(!dir.join(file).exists());
        assert_eq!(release_server::leftovers(&dir), Vec::<String>::new());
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
            assert_eq!(output.status.code(), Some(code), "{}", stderr(&output));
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
        assert_eq!(output.status.code(), Some(0i32));
        assert_eq!(
            stdout(&output),
            format!("dx-shim {}\n", protocol::SHIM_VERSION)
        );
        let located = fixture.run(&["shim", "where"]);
        assert_eq!(located.status.code(), Some(0i32), "{}", stderr(&located));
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
        assert_eq!(output.status.code(), Some(0i32), "{}", stderr(&output));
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
