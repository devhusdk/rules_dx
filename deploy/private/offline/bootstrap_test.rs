//! Tests for the offline bootstrap installer.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
#[cfg(test)]
mod tests {
    use dx_testing::env_file;
    use std::fmt::Write as _;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const LAUNCHERS: [&str; 6] = [
        "bazelisk-darwin-amd64",
        "bazelisk-darwin-arm64",
        "bazelisk-linux-amd64",
        "bazelisk-linux-arm64",
        "bazelisk-windows-amd64.exe",
        "bazelisk-windows-arm64.exe",
    ];

    const DAY: &str = "2026-01-01";

    struct Run {
        code: i32,
        stderr: String,
        stdout: String,
    }

    impl Run {
        fn expect_ok(&self) {
            assert_eq!(
                self.code, 0_i32,
                "stdout {}\nstderr {}",
                self.stdout, self.stderr
            );
        }

        fn expect_refusal(&self, detail: &str) {
            assert_ne!(self.code, 0_i32, "expected a refusal naming {detail:?}");
            assert!(
                self.stderr.contains(detail),
                "stderr must name {detail:?}, got {}",
                self.stderr
            );
        }
    }

    struct Bundle {
        parent: dx_test_scratch::TempDir,
        path: PathBuf,
    }

    impl Bundle {
        fn launcher(&self, name: &str) -> PathBuf {
            self.path.join("bazelisk").join(name)
        }

        fn manifest(&self) -> PathBuf {
            self.path.join("bazelisk").join("SHA256SUMS")
        }

        fn parent(&self) -> &Path {
            self.parent.path()
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    fn scratch() -> dx_test_scratch::TempDir {
        dx_test_scratch::scratch("dx-bootstrap").unwrap()
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
    }

    fn write(path: &Path, text: &str) {
        let parent = path
            .parent()
            .unwrap_or_else(|| panic!("{} has a parent", path.display()));
        fs::create_dir_all(parent)
            .unwrap_or_else(|error| panic!("create {}: {error}", parent.display()));
        fs::write(path, text.as_bytes())
            .unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    }

    fn launcher_names() -> Vec<String> {
        LAUNCHERS.iter().map(|name| (*name).to_owned()).collect()
    }

    fn manifest(dir: &Path, names: &[String], trailing_newline: bool) {
        let mut text = String::new();
        for name in names {
            let digest = dx_digest::sha256_file_hex(&dir.join(name))
                .unwrap_or_else(|error| panic!("hash {name}: {error}"));
            writeln!(text, "{digest}  {name}").expect("write to string");
        }
        if !trailing_newline && text.ends_with('\n') {
            text.truncate(text.len().saturating_sub(1));
        }
        fs::write(dir.join("SHA256SUMS"), text.as_bytes()).expect("write manifest");
    }

    fn bundle(name: &str) -> Bundle {
        let parent = scratch();
        let staged = parent.path().join(name);
        for launcher in LAUNCHERS {
            write(
                &staged.join("bazelisk").join(launcher),
                &format!("launcher {launcher}\n"),
            );
        }
        manifest(&staged.join("bazelisk"), &launcher_names(), true);
        write(
            &parent.path().join("advisory").join(DAY).join("cargo.json"),
            "[]\n",
        );
        write(
            &parent
                .path()
                .join("advisory")
                .join(DAY)
                .join("trivy/db/metadata.json"),
            "{}\n",
        );
        let path = fs::canonicalize(&staged)
            .unwrap_or_else(|error| panic!("canonicalize {}: {error}", staged.display()));
        Bundle { parent, path }
    }

    fn bootstrap_offline(args: &[String], cwd: &Path) -> Run {
        let output = Command::new(env_file("DX_BOOTSTRAP"))
            .args(args)
            .current_dir(cwd)
            .output()
            .unwrap_or_else(|error| panic!("run bootstrap-offline: {error}"));
        Run {
            code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    fn bootstrap(bundle_arg: &str, extra: &[&str], cwd: &Path, home: &Path) -> Run {
        let mut args = vec![
            "--bundle".to_owned(),
            bundle_arg.to_owned(),
            "--install-dir".to_owned(),
            home.join("install").to_string_lossy().into_owned(),
            "--workspace".to_owned(),
            home.join("workspace").to_string_lossy().into_owned(),
        ];
        args.extend(extra.iter().map(|arg| (*arg).to_owned()));
        bootstrap_offline(&args, cwd)
    }

    fn run(bundle: &Bundle, home: &Path) -> Run {
        bootstrap(&bundle.path().to_string_lossy(), &[], bundle.path(), home)
    }

    fn installed(home: &Path) -> Vec<PathBuf> {
        ["bazel", "bazel.exe"]
            .iter()
            .map(|name| home.join("install").join(name))
            .filter(|path| path.is_file())
            .collect()
    }

    #[test]
    fn installs_the_host_launcher_from_the_bundle() {
        let bundle = bundle("bundle");
        let home_dir = scratch();
        let home = home_dir.path();
        let result = run(&bundle, home);
        result.expect_ok();

        let installed = installed(home);
        assert_eq!(installed.len(), 1, "exactly one launcher installs");
        let launcher = read(&installed[0]);
        assert!(
            LAUNCHERS
                .iter()
                .any(|name| launcher == format!("launcher {name}\n")),
            "installed bytes must come from the bundle: {launcher}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&installed[0])
                .expect("launcher metadata")
                .permissions()
                .mode();
            assert_ne!(mode & 0o111, 0_u32, "installed launcher stays executable");
        }
        assert!(!home.join("workspace/.dx").exists());
    }

    #[test]
    fn a_relative_advisory_day_is_copied_into_the_workspace() {
        let bundle = bundle("bundle");
        let home_dir = scratch();
        let home = home_dir.path();
        let result = bootstrap(
            "bundle",
            &["--advisory", &format!("advisory/{DAY}")],
            bundle.parent(),
            home,
        );
        result.expect_ok();
        let copied = home.join("workspace/.dx/local/advisory").join(DAY);
        assert_eq!(read(&copied.join("cargo.json")), "[]\n");
        assert_eq!(read(&copied.join("trivy/db/metadata.json")), "{}\n");
        assert!(
            result
                .stdout
                .contains(&format!("copied the {DAY} advisory data to")),
            "{}",
            result.stdout
        );
    }

    #[test]
    fn advisory_data_outside_a_day_dir_is_refused() {
        let bundle = bundle("bundle");
        let home_dir = scratch();
        let home = home_dir.path();
        bootstrap(
            &bundle.path().to_string_lossy(),
            &["--advisory", "advisory"],
            bundle.parent(),
            home,
        )
        .expect_refusal("advisory dir must be a .dx/local/advisory/YYYY-MM-DD day: advisory");
        assert!(installed(home).is_empty(), "a refusal installs nothing");
    }

    #[test]
    fn a_tampered_launcher_is_refused() {
        let bundle = bundle("bundle");
        for launcher in LAUNCHERS {
            write(&bundle.launcher(launcher), "tampered\n");
        }
        run(&bundle, scratch().path()).expect_refusal("checksum mismatch for bazelisk-");
    }

    #[test]
    fn a_manifest_that_pins_nothing_is_refused() {
        let bundle = bundle("bundle");
        write(&bundle.manifest(), "# nothing pinned\n");
        run(&bundle, scratch().path()).expect_refusal("manifest names no files");
    }

    #[test]
    fn the_last_manifest_line_is_verified_without_a_trailing_newline() {
        let bundle = bundle("bundle");
        let names = launcher_names();
        let last = names.last().expect("a launcher").clone();
        manifest(&bundle.path().join("bazelisk"), &names, false);
        assert!(
            !read(&bundle.manifest()).ends_with('\n'),
            "the fixture must drop the trailing newline"
        );
        write(&bundle.launcher(&last), "tampered\n");
        run(&bundle, scratch().path()).expect_refusal(&format!("checksum mismatch for {last}"));
    }

    #[test]
    fn a_flag_without_its_value_is_refused() {
        let bundle = bundle("bundle");
        bootstrap_offline(
            &[
                "--bundle".to_owned(),
                bundle.path().to_string_lossy().into_owned(),
                "--advisory".to_owned(),
            ],
            bundle.path(),
        )
        .expect_refusal("--advisory needs a DIR");
    }

    #[test]
    fn a_bad_argument_prints_usage_to_stderr_only() {
        let bundle = bundle("bundle");
        let result = bootstrap_offline(&["--nope".to_owned()], bundle.path());
        result.expect_refusal("unknown argument '--nope'");
        assert_eq!(result.stdout, "", "a refusal prints nothing on stdout");
        assert_eq!(
            result.stderr.matches("usage:").count(),
            1,
            "{}",
            result.stderr
        );
    }

    #[test]
    fn help_prints_usage_once_and_exits_zero() {
        let bundle = bundle("bundle");
        let result = bootstrap_offline(&["--help".to_owned()], bundle.path());
        result.expect_ok();
        assert_eq!(
            result.stdout.matches("usage:").count(),
            1,
            "{}",
            result.stdout
        );
        assert_eq!(result.stderr, "");
    }

    #[test]
    fn the_demo_offline_bundle_bootstraps() {
        let manifest = env_file("DX_OFFLINE_DEMO");
        let built = manifest
            .parent()
            .and_then(Path::parent)
            .expect("the demo manifest sits two levels under the bundle");
        let staged_root = scratch();
        let staged = staged_root.path().join("offline_demo");
        dx_testing::copy_tree(built, &staged);
        let home_dir = scratch();
        let home = home_dir.path();
        let bundle = fs::canonicalize(&staged).expect("canonical demo bundle");
        bootstrap(&bundle.to_string_lossy(), &[], home, home).expect_ok();
        assert_eq!(installed(home).len(), 1, "the demo launcher installs");
    }
}
