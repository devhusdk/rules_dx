//! The uv sets crate.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
#[cfg(test)]
mod tests {
    use dx_testing::env_file;
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use dx_test_scratch::{TempDir, scratch};
    use dx_testing::http::{Reply, RequestLog, requests, serve};
    use dx_testing::{Run, run};

    const MODULE: &str = r#"module(name = "consumer")

bazel_dep(name = "rules_py", version = "2.0.0-alpha.11")

uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "pypi", lock = "//apps/frontend:uv.lock", pyproject = "//apps/frontend:pyproject.toml")
uv.project(hub_name = "pypi", lock = "//services/worker:uv.lock", pyproject = "//services/worker:pyproject.toml")
"#;

    const HOSTILE_CONFIG: &str = "exclude-newer = \"2020-01-01T00:00:00Z\"\n";

    const FRONTEND: &str = "apps/frontend";

    const WORKER: &str = "services/worker";

    const WHEEL: &str = "dxprobe-1.0-py3-none-any.whl";

    const EXTRA_WHEEL: &str = "dxextra-1.0-py3-none-any.whl";

    const WHEEL_SCRIPT: &str = r#"
import sys, zipfile
path, name = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(path, "w") as z:
    z.writestr(name + "/__init__.py", "")
    z.writestr(name + "-1.0.dist-info/METADATA", "Metadata-Version: 2.1\nName: " + name + "\nVersion: 1.0\n")
    z.writestr(name + "-1.0.dist-info/WHEEL", "Wheel-Version: 1.0\nGenerator: t\nRoot-Is-Purelib: true\nTag: py3-none-any\n")
    z.writestr(name + "-1.0.dist-info/RECORD", "")
"#;

    struct Index {
        seen: RequestLog,
        url: String,
    }

    impl Index {
        fn requests(&self) -> Vec<String> {
            requests(&self.seen)
        }

        fn start(wheels: Vec<(String, Vec<u8>)>) -> Self {
            let (url, seen) = serve(move |path| {
                wheels
                    .iter()
                    .find(|entry| path.ends_with(entry.0.as_str()))
                    .map(|entry| Reply {
                        body: entry.1.clone(),
                        content_type: "application/octet-stream",
                    })
            })
            .unwrap_or_else(|error| panic!("serve: {error}"));
            Self { seen, url }
        }
    }

    struct Consumer {
        _guard: TempDir,
        ambient: PathBuf,
        index: Index,
        root: PathBuf,
    }

    impl Consumer {
        fn ambient_uv_ran(&self) -> bool {
            self.ambient.join("ambient-uv-ran").exists()
        }

        fn dx(&self, args: &[&str], uv: Option<&str>) -> Run {
            let workspace = self.root.to_string_lossy().into_owned();
            let mut full: Vec<&str> = args.to_vec();
            full.push("--workspace");
            full.push(workspace.as_str());
            let pinned_uv = runfile("UV_SETS_UV").to_string_lossy().into_owned();
            let python = runfile("UV_SETS_PYTHON").to_string_lossy().into_owned();
            let home = self.ambient.join("home").to_string_lossy().into_owned();
            let xdg = self.ambient.join("xdg").to_string_lossy().into_owned();
            let mut entries = vec![self.ambient.join("bin")];
            entries.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
            let path = env::join_paths(entries)
                .unwrap_or_else(|error| panic!("PATH: {error}"))
                .to_string_lossy()
                .into_owned();
            let envs = [
                ("DX_UV_BIN", uv.unwrap_or(pinned_uv.as_str())),
                ("DX_UV_PYTHON", python.as_str()),
                ("HOME", home.as_str()),
                ("USERPROFILE", home.as_str()),
                ("XDG_CONFIG_HOME", xdg.as_str()),
                ("UV_OFFLINE", "1"),
                ("PATH", path.as_str()),
            ];
            run(&env_file("DX_BIN"), &full, &envs).unwrap_or_else(|error| panic!("run dx: {error}"))
        }

        fn lock(&self, dir: &str) -> Option<Vec<u8>> {
            read(&self.root.join(dir).join("uv.lock"))
        }

        fn new(name: &str) -> Self {
            let guard = scratch(name).unwrap();
            let base = guard.path().to_path_buf();
            let root = base.join("ws");
            let ambient = base.join("ambient");
            let python = runfile("UV_SETS_PYTHON");
            let wheels = [WHEEL, EXTRA_WHEEL]
                .into_iter()
                .map(|file| {
                    let path = base.join(file);
                    let package = file.split('-').next().unwrap_or_default();
                    let built = Command::new(&python)
                        .arg("-c")
                        .arg(WHEEL_SCRIPT)
                        .arg(&path)
                        .arg(package)
                        .status()
                        .unwrap_or_else(|error| {
                            panic!("build wheel with {}: {error}", python.display())
                        });
                    assert!(built.success(), "wheel build failed");
                    let bytes = fs::read(&path)
                        .unwrap_or_else(|error| panic!("wheel {}: {error}", path.display()));
                    (file.to_owned(), bytes)
                })
                .collect();
            let index = Index::start(wheels);
            write(&root.join("MODULE.bazel"), MODULE);
            write(
                &root.join(FRONTEND).join("pyproject.toml"),
                &pyproject("frontend", ">=3.9", Some(&index.url)),
            );
            write(
                &root.join(WORKER).join("pyproject.toml"),
                &pyproject("worker", ">=3.9", None),
            );
            write(&ambient.join("home/.config/uv/uv.toml"), HOSTILE_CONFIG);
            write(&ambient.join("xdg/uv/uv.toml"), HOSTILE_CONFIG);
            #[cfg(unix)]
            {
                fs::create_dir_all(ambient.join("bin")).expect("bin dir");
                let fake = ambient.join("bin/uv");
                dx_testing::executable_script(
                    &fake,
                    &format!(
                        "#!/bin/sh\ntouch '{}'\nexit 0\n",
                        ambient.join("ambient-uv-ran").display()
                    ),
                );
                let bazel = ambient.join("bin/bazel");
                dx_testing::executable_script(
                    &bazel,
                    "#!/bin/sh\necho \"ERROR: no such repository '@dx_tools'\" >&2\nexit 2\n",
                );
            }
            Self {
                _guard: guard,
                ambient,
                index,
                root,
            }
        }
    }

    fn pyproject(name: &str, requires: &str, url: Option<&str>) -> String {
        pyproject_with(name, requires, url, &[WHEEL])
    }

    fn pyproject_with(name: &str, requires: &str, url: Option<&str>, wheels: &[&str]) -> String {
        let head = format!(
            "[project]\nname = \"{name}\"\nversion = \"0.1.0\"\nrequires-python = \"{requires}\"\n"
        );
        match url {
            None => format!("{head}dependencies = []\n"),
            Some(index_url) => {
                let names: Vec<&str> = wheels
                    .iter()
                    .filter_map(|wheel| wheel.split('-').next())
                    .collect();
                let deps: Vec<String> = names.iter().map(|entry| format!("\"{entry}\"")).collect();
                let sources: Vec<String> = wheels
                    .iter()
                    .zip(&names)
                    .map(|(wheel, package)| {
                        format!("{package} = {{ url = \"{index_url}/{wheel}\" }}")
                    })
                    .collect();
                format!(
                    "{head}dependencies = [{}]\n\n[tool.uv.sources]\n{}\n",
                    deps.join(", "),
                    sources.join("\n")
                )
            }
        }
    }

    fn runfile(var: &str) -> PathBuf {
        let path = env_file(var);
        fs::canonicalize(&path).unwrap_or_else(|error| panic!("{var} {}: {error}", path.display()))
    }

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|error| panic!("mkdir: {error}"));
        }
        fs::write(path, text).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    }

    fn read(path: &Path) -> Option<Vec<u8>> {
        fs::read(path).ok()
    }

    fn assert_code(run: &Run, code: i32) {
        assert_eq!(run.status.code(), Some(code), "{}", run.combined());
    }

    fn apply_frontend(consumer: &Consumer) -> Vec<u8> {
        let frontend_applied = consumer.dx(&["update", "--apply", "pypi-frontend"], None);
        assert_code(&frontend_applied, 0);
        assert!(
            frontend_applied
                .stdout
                .contains("updated pypi-frontend (apps/frontend/uv.lock)"),
            "{}",
            frontend_applied.combined()
        );
        let frontend = consumer.lock(FRONTEND).expect("frontend lock");
        assert_eq!(consumer.lock(WORKER), None, "worker was not selected");
        let text = String::from_utf8_lossy(&frontend).into_owned();
        assert!(text.contains("name = \"frontend\""), "{text}");
        assert!(
            text.contains(&format!("{}/{WHEEL}", consumer.index.url)),
            "{text}"
        );
        assert!(!text.contains("example.invalid"), "{text}");
        let seen = consumer.index.requests();
        assert!(seen.iter().any(|path| path.ends_with(WHEEL)), "{seen:?}");
        assert!(text.contains("requires-python = \">=3.9\""), "{text}");
        assert!(
            !text.contains("exclude-newer"),
            "ambient config leaked: {text}"
        );
        frontend
    }

    fn assert_checks_current(consumer: &Consumer, frontend: &[u8], worker: &[u8]) {
        for args in [&["update"][..], &["update", "--frozen"][..]] {
            let checked = consumer.dx(args, None);
            assert_code(&checked, 0);
            assert!(
                checked
                    .stdout
                    .contains("pypi-frontend lockfile current (apps/frontend/uv.lock)"),
                "{}",
                checked.combined()
            );
            assert!(
                checked
                    .stdout
                    .contains("pypi-worker lockfile current (services/worker/uv.lock)"),
                "{}",
                checked.combined()
            );
            assert_eq!(consumer.lock(FRONTEND), Some(frontend.to_vec()));
            assert_eq!(consumer.lock(WORKER), Some(worker.to_vec()));
        }
    }

    fn assert_stale_and_refused(consumer: &Consumer, frontend: &[u8]) {
        write(
            &consumer.root.join(FRONTEND).join("pyproject.toml"),
            &pyproject("frontend", ">=3.10", Some(&consumer.index.url)),
        );
        let stale = consumer.dx(&["update"], None);
        assert_code(&stale, 1);
        assert!(
            stale
                .stderr
                .contains("failed to check pypi-frontend: updater exited 1"),
            "{}",
            stale.combined()
        );
        assert!(
            stale
                .stdout
                .contains("pypi-worker lockfile current (services/worker/uv.lock)"),
            "{}",
            stale.combined()
        );
        assert_eq!(consumer.lock(FRONTEND), Some(frontend.to_vec()));

        for (args, reason) in [
            (
                &["update", "--apply", "--frozen", "pypi-frontend"][..],
                "frozen_locked",
            ),
            (
                &["update", "--apply", "--offline", "pypi-frontend"][..],
                "offline_required",
            ),
        ] {
            let refused = consumer.dx(args, None);
            assert_code(&refused, 1);
            assert!(refused.stderr.contains(reason), "{}", refused.combined());
            assert_eq!(consumer.lock(FRONTEND), Some(frontend.to_vec()));
        }
    }

    #[test]
    fn pinned_uv_checks_and_applies_only_the_selected_set() {
        let consumer = Consumer::new("uv-sets-flow-");

        let missing = consumer.dx(&["update"], None);
        assert_code(&missing, 1);
        assert!(
            missing.stderr.contains("is missing"),
            "{}",
            missing.combined()
        );
        assert_eq!(consumer.lock(FRONTEND), None);

        let frontend = apply_frontend(&consumer);

        let worker_applied = consumer.dx(&["update", "--apply", "pypi-worker"], None);
        assert_code(&worker_applied, 0);
        let worker = consumer.lock(WORKER).expect("worker lock");
        assert_eq!(consumer.lock(FRONTEND), Some(frontend.clone()));

        assert_checks_current(&consumer, &frontend, &worker);
        assert_stale_and_refused(&consumer, &frontend);

        let retry_applied = consumer.dx(&["update", "--apply", "pypi-frontend"], None);
        assert_code(&retry_applied, 0);
        let refreshed = consumer.lock(FRONTEND).expect("frontend lock");
        assert_ne!(refreshed, frontend);
        let refreshed_text = String::from_utf8_lossy(&refreshed);
        assert!(
            refreshed_text.contains("requires-python = \">=3.10\""),
            "{refreshed_text}"
        );
        assert_eq!(consumer.lock(WORKER), Some(worker));
        assert!(!consumer.ambient_uv_ran(), "ambient uv on PATH ran");
    }

    #[test]
    fn missing_or_relative_pinned_uv_is_never_clean() {
        let consumer = Consumer::new("uv-sets-unavailable-");
        let applied = consumer.dx(&["update", "--apply"], None);
        assert_code(&applied, 0);
        let before = consumer.lock(FRONTEND).expect("frontend lock");
        for uv in ["", "uv"] {
            let checked = consumer.dx(&["update"], Some(uv));
            assert_code(&checked, 1);
            assert!(
                checked.stderr.contains("backend_unavailable"),
                "{}",
                checked.combined()
            );
            assert!(
                checked.stderr.contains("DX_UV_BIN"),
                "{}",
                checked.combined()
            );
            assert!(
                !checked.stdout.contains("lockfile current"),
                "{}",
                checked.combined()
            );
        }
        assert_eq!(consumer.lock(FRONTEND), Some(before));
        assert!(!consumer.ambient_uv_ran(), "ambient uv on PATH ran");
    }

    #[test]
    fn uv_config_in_the_set_is_unsupported() {
        let consumer = Consumer::new("uv-sets-config-");
        let applied = consumer.dx(&["update", "--apply"], None);
        assert_code(&applied, 0);
        let before = consumer.lock(WORKER).expect("worker lock");
        write(&consumer.root.join(WORKER).join("uv.toml"), HOSTILE_CONFIG);
        let refused = consumer.dx(&["update", "--apply", "pypi-worker"], None);
        assert_code(&refused, 1);
        assert!(
            refused.stderr.contains("update_set_unsupported"),
            "{}",
            refused.combined()
        );
        assert!(
            refused.stderr.contains("services/worker/uv.toml exists"),
            "{}",
            refused.combined()
        );
        assert_eq!(consumer.lock(WORKER), Some(before));
    }

    #[test]
    fn offline_check_without_the_needed_inputs_is_never_clean() {
        let consumer = Consumer::new("uv-sets-offline-");
        let applied = consumer.dx(&["update", "--apply"], None);
        assert_code(&applied, 0);
        let before = consumer.lock(FRONTEND).expect("frontend lock");
        let online = consumer.dx(&["update"], None);
        assert_code(&online, 0);
        assert!(
            online
                .stdout
                .contains("pypi-frontend lockfile current (apps/frontend/uv.lock)"),
            "{}",
            online.combined()
        );
        write(
            &consumer.root.join(FRONTEND).join("pyproject.toml"),
            &pyproject_with(
                "frontend",
                ">=3.9",
                Some(&consumer.index.url),
                &[WHEEL, EXTRA_WHEEL],
            ),
        );
        let stale = consumer.dx(&["update"], None);
        assert_code(&stale, 1);
        assert!(
            !stale
                .combined()
                .contains("Network connectivity is disabled"),
            "{}",
            stale.combined()
        );
        let checked = consumer.dx(&["update", "--offline"], None);
        assert_code(&checked, 1);
        assert!(
            checked
                .combined()
                .contains("Network connectivity is disabled"),
            "{}",
            checked.combined()
        );
        assert!(
            !checked.stdout.contains("pypi-frontend lockfile current"),
            "{}",
            checked.combined()
        );
        assert!(
            checked
                .stdout
                .contains("pypi-worker lockfile current (services/worker/uv.lock)"),
            "{}",
            checked.combined()
        );
        assert_eq!(consumer.lock(FRONTEND), Some(before));
    }
}
