#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::env_file;
    use dx_testing::write;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use dx_test_scratch::{TempDir, tempdir};
    use dx_testing::http::{Reply, RequestLog, requests, serve};
    use dx_testing::{Run, run};

    const MODULE: &str = r#"module(name = "consumer")

bazel_dep(name = "rules_py", version = "2.0.0-rc1")

uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "pypi", lock = "//apps/frontend:uv.lock", pyproject = "//apps/frontend:pyproject.toml")
uv.project(hub_name = "pypi", lock = "//services/worker:uv.lock", pyproject = "//services/worker:pyproject.toml")
"#;

    const HOSTILE_CONFIG: &str = "exclude-newer = \"2020-01-01T00:00:00Z\"\n";

    const FRONTEND: &str = "apps/frontend";

    const WORKER: &str = "services/worker";

    const WHEEL: &str = "dxprobe-1.0-py3-none-any.whl";

    const EXTRA_WHEEL: &str = "dxextra-1.0-py3-none-any.whl";

    const WHEELS: [&str; 5] = [
        WHEEL,
        "dxprobe-1.1-py3-none-any.whl",
        EXTRA_WHEEL,
        "dxextra-1.1-py3-none-any.whl",
        "dxadded-1.0-py3-none-any.whl",
    ];

    const WHEEL_SCRIPT: &str = r#"
import sys, zipfile
path, name, version = sys.argv[1:]
with zipfile.ZipFile(path, "w") as z:
    z.writestr(name + "/__init__.py", "")
    z.writestr(name + "-" + version + ".dist-info/METADATA", "Metadata-Version: 2.1\nName: " + name + "\nVersion: " + version + "\n")
    z.writestr(name + "-" + version + ".dist-info/WHEEL", "Wheel-Version: 1.0\nGenerator: t\nRoot-Is-Purelib: true\nTag: py3-none-any\n")
    z.writestr(name + "-" + version + ".dist-info/RECORD", "")
"#;

    type Outcome = (Option<i32>, String, String);

    const BOTH_APPLIED: &str = "Running update for pypi-frontend, pypi-worker\nupdated pypi-frontend (apps/frontend/uv.lock)\nupdated pypi-worker (services/worker/uv.lock)\ndx update: 2 updated\n";

    const BOTH_CURRENT: &str = "Running update --check for pypi-frontend, pypi-worker\npypi-frontend lockfile current (apps/frontend/uv.lock)\npypi-worker lockfile current (services/worker/uv.lock)\ndx update: 2 current\n";

    const FRONTEND_APPLIED: &str = "Running update for pypi-frontend\nupdated pypi-frontend (apps/frontend/uv.lock)\ndx update: 1 updated\n";

    const FRONTEND_STALE: &str = "Running update --check for pypi-frontend, pypi-worker\npypi-worker lockfile current (services/worker/uv.lock)\ndx update: 1 current, 1 failed\n";

    const FRONTEND_CHECK_FAILED: &str = "dx: update_failed: failed to check pypi-frontend: `uv lock` exited 1; if the lock is stale, refresh it with `dx update --apply pypi-frontend`\ndx: update_recovery: recovery: rerun `dx update pypi-frontend` for 1 not-updated set(s) (1 succeeded, 1 failed); retry is idempotent; nothing to roll back\n";

    const FRONTEND_OFFLINE_CHECK_FAILED: &str = "dx: update_failed: failed to check pypi-frontend: `uv lock` exited 1; if the lock is stale, refresh it with `dx update --apply pypi-frontend`; if --offline left its inputs uncached, rerun the check without --offline\ndx: update_recovery: recovery: rerun `dx update pypi-frontend` for 1 not-updated set(s) (1 succeeded, 1 failed); retry is idempotent; nothing to roll back\n";

    const UV_STALE: &str = "error: The lockfile at `uv.lock` needs to be updated, but `--check` was provided.\n\nhint: To update the lockfile, run `uv lock`.\n";

    fn outcome(code: i32, stdout: &str, stderr: &str) -> Outcome {
        (Some(code), stdout.to_owned(), stderr.to_owned())
    }

    fn frontend_lock(requires: &str) -> String {
        format!(
            "version = 1\nrevision = 5\nrequires-python = \"{requires}\"\n\n[[package]]\nname = \"dxprobe\"\nversion = \"1.0\"\nsource = {{ url = \"<index>/{WHEEL}\" }}\nwheels = [\n    {{ url = \"<index>/{WHEEL}\", hash = \"sha256:<sha256>\" }},\n]\n\n[[package]]\nname = \"frontend\"\nversion = \"0.1.0\"\nsource = {{ virtual = \".\" }}\ndependencies = [\n    {{ name = \"dxprobe\" }},\n]\n\n[package.metadata]\nrequires-dist = [{{ name = \"dxprobe\", url = \"<index>/{WHEEL}\" }}]\n"
        )
    }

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
                if let Some(project) = path.strip_prefix("/simple/") {
                    return Some(Reply {
                        body: project_page(&wheels, project.trim_end_matches('/')).into_bytes(),
                        content_type: "text/html",
                    });
                }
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
            self.ambient.join("bin/ambient-uv-ran").exists()
        }

        fn dx(&self, args: &[&str], uv: Option<&str>) -> Run {
            let workspace = self.root.to_string_lossy().into_owned();
            let mut full: Vec<&str> = args.to_vec();
            full.push("--workspace");
            full.push(workspace.as_str());
            let pinned_uv = runfile("UV_SETS_UV").to_string_lossy().into_owned();
            let python = runfile("UV_SETS_PYTHON").to_string_lossy().into_owned();
            let xdg = self.ambient.join("xdg").to_string_lossy().into_owned();
            let path = dx_testing::path_prepended([self.ambient.join("bin")])
                .to_string_lossy()
                .into_owned();
            let mut owned: Vec<(&str, String)> =
                dx_testing::hermetic_vars(&self.ambient.join("home"))
                    .into_iter()
                    .map(|(key, value)| (key, value.to_string_lossy().into_owned()))
                    .collect();
            owned.extend([
                ("DX_UV_BIN", uv.unwrap_or(pinned_uv.as_str()).to_owned()),
                ("DX_UV_PYTHON", python),
                ("XDG_CONFIG_HOME", xdg),
                ("UV_OFFLINE", "1".to_owned()),
                ("PATH", path),
            ]);
            let envs: Vec<(&str, &str)> = owned
                .iter()
                .map(|(key, value)| (*key, value.as_str()))
                .collect();
            run(&dx_testing::dx_binary(), &full, &envs)
                .unwrap_or_else(|error| panic!("run dx: {error}"))
        }

        fn lock(&self, dir: &str) -> Option<Vec<u8>> {
            read(&self.root.join(dir).join("uv.lock"))
        }

        fn lock_text(&self, dir: &str) -> String {
            let bytes = self
                .lock(dir)
                .unwrap_or_else(|| panic!("{dir}/uv.lock is missing"));
            let text = String::from_utf8(bytes).expect("uv.lock is UTF-8");
            let mut normal = String::new();
            let mut rest = text.as_str();
            // Why: the wheel's zip entries carry the build time, so its hash differs per run.
            while let Some((head, tail)) = rest.split_once("sha256:") {
                normal.push_str(head);
                normal.push_str("sha256:<sha256>");
                rest = tail.get(64..).expect("sha256 digest");
            }
            normal.push_str(rest);
            normal.replace(self.index.url.as_str(), "<index>")
        }

        fn outcome(&self, ran: &Run) -> Outcome {
            // Why: uv prints its interpreter path and resolve timing, which change per machine and run.
            let stderr: String = ran
                .stderr
                .split_inclusive('\n')
                .filter(|line| {
                    !line.starts_with("Using CPython ") && !line.starts_with("Resolved ")
                })
                .collect();
            (
                ran.status.code(),
                ran.stdout
                    .split_inclusive('\n')
                    .filter(|line| !line.contains(": MODULE.bazel.lock does not exist; "))
                    .collect(),
                stderr.replace(self.index.url.as_str(), "<index>"),
            )
        }

        fn new(name: &str) -> Self {
            let guard = tempdir(name);
            let base = guard.path().to_path_buf();
            let root = base.join("ws");
            let ambient = base.join("ambient");
            let python = runfile("UV_SETS_PYTHON");
            let wheels = WHEELS
                .into_iter()
                .map(|file| {
                    let path = base.join(file);
                    let mut parts = file.split('-');
                    let built = Command::new(&python)
                        .arg("-c")
                        .arg(WHEEL_SCRIPT)
                        .arg(&path)
                        .args(parts.by_ref().take(2))
                        .run_status()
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
                pyproject("frontend", ">=3.9", Some(&index.url)),
            );
            write(
                &root.join(WORKER).join("pyproject.toml"),
                pyproject("worker", ">=3.9", None),
            );
            write(&ambient.join("home/.config/uv/uv.toml"), HOSTILE_CONFIG);
            write(&ambient.join("xdg/uv/uv.toml"), HOSTILE_CONFIG);
            let bin = ambient.join("bin");
            fs::create_dir_all(&bin).expect("bin dir");
            for tool in ["uv", "bazel"] {
                drop(dx_testing::stub_tool(&bin, tool));
            }
            Self {
                _guard: guard,
                ambient,
                index,
                root,
            }
        }
    }

    fn project_page(wheels: &[(String, Vec<u8>)], project: &str) -> String {
        let links: Vec<String> = wheels
            .iter()
            .map(|entry| entry.0.as_str())
            .filter(|file| file.split('-').next() == Some(project))
            .map(|file| format!("<a href=\"/{file}\">{file}</a>"))
            .collect();
        links.join("\n")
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

    fn read(path: &Path) -> Option<Vec<u8>> {
        fs::read(path).ok()
    }

    fn apply_frontend(consumer: &Consumer) -> Vec<u8> {
        let frontend_applied = consumer.dx(&["update", "--apply", "pypi-frontend"], None);
        assert_eq!(
            consumer.outcome(&frontend_applied),
            outcome(0, FRONTEND_APPLIED, "")
        );
        assert_eq!(consumer.lock(WORKER), None, "worker was not selected");
        assert_eq!(consumer.lock_text(FRONTEND), frontend_lock(">=3.9"));
        let seen = consumer.index.requests();
        assert!(seen.iter().any(|path| path.ends_with(WHEEL)), "{seen:?}");
        consumer.lock(FRONTEND).expect("frontend lock")
    }

    fn assert_checks_current(consumer: &Consumer, frontend: &[u8], worker: &[u8]) {
        let checked = consumer.dx(&["update"], None);
        assert_eq!(consumer.outcome(&checked), outcome(0, BOTH_CURRENT, ""));
        assert_eq!(consumer.lock(FRONTEND), Some(frontend.to_vec()));
        assert_eq!(consumer.lock(WORKER), Some(worker.to_vec()));
    }

    fn assert_stale_and_refused(consumer: &Consumer, frontend: &[u8]) {
        write(
            &consumer.root.join(FRONTEND).join("pyproject.toml"),
            pyproject("frontend", ">=3.10", Some(&consumer.index.url)),
        );
        let stale = consumer.dx(&["update"], None);
        assert_eq!(
            consumer.outcome(&stale),
            outcome(
                1,
                FRONTEND_STALE,
                &format!("{UV_STALE}{FRONTEND_CHECK_FAILED}")
            )
        );
        assert_eq!(consumer.lock(FRONTEND), Some(frontend.to_vec()));

        let recovery = "dx: update_recovery: recovery: rerun `dx update --apply pypi-frontend` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back\n";
        let refused = consumer.dx(&["update", "--apply", "--offline", "pypi-frontend"], None);
        assert_eq!(
            consumer.outcome(&refused),
            outcome(
                1,
                "Running update for pypi-frontend (offline, cache-only)\ndx update: 1 failed\n",
                &format!(
                    "dx: offline_required: failed to update pypi-frontend: cannot update pypi-frontend without network (re-run without --offline once connected)\n{recovery}"
                ),
            )
        );
        assert_eq!(consumer.lock(FRONTEND), Some(frontend.to_vec()));
    }

    #[test]
    fn pinned_uv_checks_and_applies_only_the_selected_set() {
        let consumer = Consumer::new("uv-sets-flow-");

        let missing = consumer.dx(&["update"], None);
        assert_eq!(
            consumer.outcome(&missing),
            outcome(
                1,
                "Running update --check for pypi-frontend, pypi-worker\ndx update: 2 failed\n",
                "dx: update_failed: failed to check pypi-frontend: dependency set \"pypi-frontend\" is missing apps/frontend/uv.lock (declared in MODULE.bazel); create it with `dx update --apply pypi-frontend`\ndx: update_failed: failed to check pypi-worker: dependency set \"pypi-worker\" is missing services/worker/uv.lock (declared in MODULE.bazel); create it with `dx update --apply pypi-worker`\ndx: update_recovery: recovery: rerun `dx update pypi-frontend pypi-worker` for 2 not-updated set(s) (0 succeeded, 2 failed); retry is idempotent; nothing to roll back\n"
            )
        );
        assert_eq!(consumer.lock(FRONTEND), None);

        let frontend = apply_frontend(&consumer);

        let worker_applied = consumer.dx(&["update", "--apply", "pypi-worker"], None);
        assert_eq!(
            consumer.outcome(&worker_applied),
            outcome(
                0,
                "Running update for pypi-worker\nupdated pypi-worker (services/worker/uv.lock)\ndx update: 1 updated\n",
                ""
            )
        );
        let worker = consumer.lock(WORKER).expect("worker lock");
        assert_eq!(consumer.lock(FRONTEND), Some(frontend.clone()));

        assert_checks_current(&consumer, &frontend, &worker);
        assert_stale_and_refused(&consumer, &frontend);

        let retry_applied = consumer.dx(&["update", "--apply", "pypi-frontend"], None);
        assert_eq!(
            consumer.outcome(&retry_applied),
            outcome(0, FRONTEND_APPLIED, "")
        );
        assert_eq!(consumer.lock_text(FRONTEND), frontend_lock(">=3.10"));
        assert_eq!(consumer.lock(WORKER), Some(worker));
        assert!(!consumer.ambient_uv_ran(), "ambient uv on PATH ran");
    }

    #[test]
    fn missing_or_relative_pinned_uv_is_never_clean() {
        let consumer = Consumer::new("uv-sets-unavailable-");
        let applied = consumer.dx(&["update", "--apply"], None);
        assert_eq!(consumer.outcome(&applied), outcome(0, BOTH_APPLIED, ""));
        let before = consumer.lock(FRONTEND).expect("frontend lock");
        let checked = ["", "uv"].map(|uv| consumer.outcome(&consumer.dx(&["update"], Some(uv))));
        let refusal = |set: &str, resolution: &str| {
            format!(
                "dx: backend_unavailable: failed to check {set}: cannot run uv for {set}: set DX_UV_BIN to the absolute path of the pinned uv 0.13.7 of rules_dx; PATH is never searched{resolution}\n"
            )
        };
        let recovery = "dx: update_recovery: recovery: rerun `dx update pypi-frontend pypi-worker` for 2 not-updated set(s) (0 succeeded, 2 failed); retry is idempotent; nothing to roll back\n";
        let stdout = "Running update --check for pypi-frontend, pypi-worker\ndx update: 2 failed\n";
        let bazel = "; Bazel resolution failed: cquery for @rules_dx//core/quality/artifacts:uv failed: exit 2: ERROR: no such repository '@dx_tools'";
        assert_eq!(
            checked,
            [
                outcome(
                    1,
                    stdout,
                    &format!(
                        "{}{}{recovery}",
                        refusal("pypi-frontend", bazel),
                        refusal("pypi-worker", bazel)
                    )
                ),
                outcome(
                    1,
                    stdout,
                    &format!(
                        "{}{}{recovery}",
                        refusal("pypi-frontend", ""),
                        refusal("pypi-worker", "")
                    )
                ),
            ]
        );
        assert_eq!(consumer.lock(FRONTEND), Some(before));
        assert!(!consumer.ambient_uv_ran(), "ambient uv on PATH ran");
    }

    #[test]
    fn a_failed_add_or_update_names_a_requires_python_that_leaves_out_the_pinned_one() {
        let consumer = Consumer::new("uv-sets-python-");
        write(
            &consumer.root.join(FRONTEND).join("pyproject.toml"),
            pyproject("frontend", ">=3.13", Some(&consumer.index.url)),
        );
        for words in [
            &["update", "--apply", "pypi-frontend"][..],
            &["add", "--apply", "pypi-frontend:dxadded", "1.0"],
        ] {
            let ran = consumer.dx(words, None);
            assert!(!ran.status.success(), "{words:?}: {}", ran.stdout);
            assert!(
                ran.stderr.contains(
                    "apps/frontend/pyproject.toml has requires-python = \">=3.13\", but rules_dx runs Python 3.12"
                ),
                "{words:?}: {}",
                ran.stderr
            );
        }
    }

    #[test]
    fn uv_config_in_the_set_is_unsupported() {
        let consumer = Consumer::new("uv-sets-config-");
        let applied = consumer.dx(&["update", "--apply"], None);
        assert_eq!(consumer.outcome(&applied), outcome(0, BOTH_APPLIED, ""));
        let before = consumer.lock(WORKER).expect("worker lock");
        write(&consumer.root.join(WORKER).join("uv.toml"), HOSTILE_CONFIG);
        let refused = consumer.dx(&["update", "--apply", "pypi-worker"], None);
        assert_eq!(
            consumer.outcome(&refused),
            outcome(
                1,
                "Running update for pypi-worker\ndx update: 1 unsupported\n",
                "dx: update_set_unsupported: cannot update pypi-worker: dependency set \"pypi-worker\" relies on uv settings dx does not apply: services/worker/uv.toml exists; keep resolver settings out of uv.toml and [tool.uv]\ndx: update_recovery: recovery: rerun `dx update --apply pypi-worker` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back\n"
            )
        );
        assert_eq!(consumer.lock(WORKER), Some(before));
    }

    #[test]
    fn offline_check_without_the_needed_inputs_is_never_clean() {
        let consumer = Consumer::new("uv-sets-offline-");
        let applied = consumer.dx(&["update", "--apply"], None);
        assert_eq!(consumer.outcome(&applied), outcome(0, BOTH_APPLIED, ""));
        let before = consumer.lock(FRONTEND).expect("frontend lock");
        let online = consumer.dx(&["update"], None);
        assert_eq!(consumer.outcome(&online), outcome(0, BOTH_CURRENT, ""));
        write(
            &consumer.root.join(FRONTEND).join("pyproject.toml"),
            pyproject_with(
                "frontend",
                ">=3.9",
                Some(&consumer.index.url),
                &[EXTRA_WHEEL],
            ),
        );
        let stale = consumer.dx(&["update"], None);
        assert_eq!(
            consumer.outcome(&stale),
            outcome(
                1,
                FRONTEND_STALE,
                &format!("{UV_STALE}{FRONTEND_CHECK_FAILED}")
            )
        );
        let checked = consumer.dx(&["update", "--offline"], None);
        assert_eq!(
            consumer.outcome(&checked),
            outcome(
                1,
                &FRONTEND_STALE.replacen("pypi-worker\n", "pypi-worker (offline, cache-only)\n", 1),
                &format!(
                    "error: Failed to download `dxextra @ <index>/{EXTRA_WHEEL}`\n  cause: Network connectivity is disabled, but the requested data wasn't found in the cache: <index>/{EXTRA_WHEEL}\n{FRONTEND_OFFLINE_CHECK_FAILED}"
                )
            )
        );
        assert_eq!(consumer.lock(FRONTEND), Some(before));
    }

    #[cfg(unix)]
    mod versions {
        use super::{Consumer, FRONTEND, runfile, write};
        use dx_testing::executable_script;
        use std::path::PathBuf;

        fn uv_with_index(consumer: &Consumer) -> PathBuf {
            let uv = consumer.ambient.join("indexed/uv");
            executable_script(
                &uv,
                &format!(
                    "#!/bin/sh\nunset UV_OFFLINE\nUV_DEFAULT_INDEX='{}/simple' exec '{}' \"$@\"\n",
                    consumer.index.url,
                    runfile("UV_SETS_UV").display()
                ),
            );
            uv
        }

        fn locked(consumer: &Consumer) -> Vec<(String, String)> {
            let text = consumer.lock_text(FRONTEND);
            let value = |line: &str, key: &str| {
                line.strip_prefix(key)
                    .map(|rest| rest.trim_matches('"').to_owned())
            };
            text.split("[[package]]")
                .filter_map(|package| {
                    let name = package.lines().find_map(|line| value(line, "name = "))?;
                    let version = package.lines().find_map(|line| value(line, "version = "))?;
                    name.starts_with("dx").then_some((name, version))
                })
                .collect()
        }

        #[test]
        fn an_update_moves_packages_within_their_ranges_and_an_add_moves_none() {
            let consumer = Consumer::new("uv-sets-ranges-");
            let uv = uv_with_index(&consumer);
            let require = |spec: &str| {
                write(
                    &consumer.root.join(FRONTEND).join("pyproject.toml"),
                    format!(
                        "[project]\nname = \"frontend\"\nversion = \"0.1.0\"\nrequires-python = \">=3.9\"\ndependencies = [\"dxprobe{spec}\", \"dxextra{spec}\"]\n"
                    ),
                );
            };
            require("==1.0");
            for (words, want) in [
                (
                    &["update", "--apply", "pypi-frontend"][..],
                    &[("dxextra", "1.0"), ("dxprobe", "1.0")][..],
                ),
                (
                    &["add", "--apply", "pypi-frontend:dxadded", "1.0"],
                    &[("dxadded", "1.0"), ("dxextra", "1.0"), ("dxprobe", "1.0")],
                ),
                (
                    &["update", "--apply", "pypi-frontend:dxprobe"],
                    &[("dxextra", "1.0"), ("dxprobe", "1.1")],
                ),
                (
                    &["update", "--apply", "pypi-frontend"],
                    &[("dxextra", "1.1"), ("dxprobe", "1.1")],
                ),
            ] {
                let ran = consumer.dx(words, uv.to_str());
                assert!(
                    ran.status.success(),
                    "{words:?}: {}{}",
                    ran.stdout,
                    ran.stderr
                );
                let want: Vec<_> = want
                    .iter()
                    .map(|&(name, version)| (name.to_owned(), version.to_owned()))
                    .collect();
                assert_eq!(locked(&consumer), want, "{words:?}");
                require(">=1.0");
            }
        }
    }
}
