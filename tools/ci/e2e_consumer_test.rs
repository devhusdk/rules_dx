#[cfg(test)]
mod tests {
    use consumer_network::prebuilt_guard_test::placeholder_inputs;
    use dx_nested::{Case, bazel_in, capture, compose, shared_case};
    use dx_testing::Run;
    use std::collections::{BTreeMap, BTreeSet};
    use std::env;
    use std::env::consts::{ARCH, OS};
    use std::fs;
    use std::iter;
    use std::path::Path;
    use std::process::Stdio;
    use std::time::{SystemTime, UNIX_EPOCH};

    const NOT_VISIBLE: &str = "is not visible for loading";

    const ROOT_ONLY_WARNING: &str = "module 'mid' sets python.toolchain(...), which is ignored";

    const SPAWN_STRATEGY: &str = if cfg!(windows) {
        "--spawn_strategy=local"
    } else {
        "--spawn_strategy=processwrapper-sandbox,local"
    };

    const UPLOAD: &str = "--remote_upload_local_results";

    const MINIMAL: &str = "--remote_download_outputs=minimal";

    const SOURCE_DX: &str = "@rules_dx//cli/cli:dx";

    const PREBUILT: [&str; 2] = ["internal_bzl", "root_only_tag"];

    const AFFECTED_EDIT: &str = "\n\ndef unrelated_edit() -> int:\n    return 0\n";

    const UNRELATED_DX_EDIT: &str = "\n\ndef unrelated_dx_edit():\n    return None\n";

    const UPGRADED_FILE: &str = "core/platform_key.bzl";

    const STAMP_BUILD: &str = r#"load("@rules_dx//core:platform_key.bzl", "platform_key")

genrule(
    name = "stamp",
    outs = ["stamp.txt"],
    cmd = "echo stamp-{run} > $@",
    tags = [platform_key("linux_x86_64")[0]],
)
"#;

    const GENERATED: [&str; 2] = [".dx/", "third_party/rules_dx/"];

    struct Consumer {
        case: Case,
        flags: Vec<String>,
        kept: BTreeMap<String, String>,
    }

    impl Consumer {
        fn new(prebuilt: &[&str]) -> Self {
            let rules = if prebuilt.is_empty() {
                dx_testing::rules_dx_source().expect("rules_dx source")
            } else {
                dx_testing::rules_dx_runfiles().expect("rules_dx runfiles")
            };
            let key = dx_testing::env_text("DX_E2E_JSON");
            let snapshot = dx_testing::rlocation(key.trim()).expect("DX_E2E_JSON");
            let files: BTreeMap<String, String> =
                serde_json::from_str(&dx_testing::read(&snapshot)).expect("e2e.json");
            let name = if prebuilt.is_empty() {
                "e2e_source"
            } else {
                "e2e"
            };
            let (case, fresh) = shared_case(name);
            let restore = !fresh && prebuilt.is_empty();
            let mut kept = BTreeMap::new();
            for (rel, text) in files {
                let mut text = with_local_rules_dx(&rel, &text, &rules);
                if prebuilt.is_empty() && rel == "MODULE.bazel" {
                    text.push_str(&dx_asset());
                } else if prebuilt
                    .iter()
                    .any(|workspace| rel == format!("{workspace}/MODULE.bazel"))
                {
                    text.push_str(&prebuilt_assets());
                }
                if fresh
                    || (restore
                        && fs::read(case.join(&rel)).ok().as_deref() != Some(text.as_bytes()))
                {
                    case.write(&rel, &text);
                }
                drop(kept.insert(rel, text));
            }
            let remote: Vec<String> = env::var("DX_NESTED_BAZEL_FLAGS")
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            let uploads = (!remote.is_empty()).then(|| UPLOAD.to_owned());
            let flags = iter::once(SPAWN_STRATEGY.to_owned())
                .chain(remote)
                .chain(uploads)
                .collect();
            let consumer = Self { case, flags, kept };
            if fresh {
                if prebuilt.is_empty() {
                    consumer.generate("");
                    assert_eq!(
                        consumer.changed_kept_files(),
                        Vec::<String>::new(),
                        "dx generate changed files git keeps"
                    );
                }
                for workspace in prebuilt {
                    consumer.generate(workspace);
                }
                consumer.case.keep(name);
            }
            consumer
        }

        fn generate(&self, workspace: &str) {
            let done = self.dx(workspace, &["generate", "--apply"], &[MINIMAL]);
            assert!(
                done.status.success(),
                "dx generate in {workspace}:\n{}",
                done.combined()
            );
        }

        fn dx(&self, workspace: &str, verb: &[&str], rest: &[&str]) -> Run {
            let dir = self.case.join(workspace);
            let mut args: Vec<String> = verb.iter().map(|&arg| arg.to_owned()).collect();
            args.push("--".to_owned());
            args.extend(self.flags.iter().cloned());
            args.extend(rest.iter().map(|&arg| arg.to_owned()));
            let host = host_path();
            let mut command = self
                .case
                .command(&dx_testing::dx_binary(), &[("PATH", &host)]);
            let _configured = command.current_dir(&dir).args(&args).stdin(Stdio::null());
            capture(command, "dx")
        }

        fn bazel(&self, workspace: &str, verb: &str, rest: &[&str]) -> Run {
            let mut args = vec![verb];
            let builds = !matches!(verb, "query" | "info");
            args.extend(
                self.flags
                    .iter()
                    .map(String::as_str)
                    .filter(|&flag| builds || flag != SPAWN_STRATEGY),
            );
            if builds {
                args.push(MINIMAL);
            }
            args.extend(rest);
            let wrapper = self.case.wrapper();
            let bin = wrapper.parent().expect("the wrapper sits in a bin dir");
            let path = dx_testing::path_prepended([bin]);
            let mut command = self.case.bazel_command(&args);
            let _configured = command
                .current_dir(self.case.join(workspace))
                .env("PATH", path)
                .stdin(Stdio::null());
            capture(command, "nested bazel")
        }

        fn assert_reads_only_analysis_inputs(&self, workspace: &str) {
            let base = self.bazel(workspace, "info", &["output_base"]);
            assert!(base.status.success(), "bazel info:\n{}", base.combined());
            let external = Path::new(base.stdout.trim()).join("external");
            let lock = self.case.join(workspace).join("MODULE.bazel.lock");
            let rules = dx_testing::rules_dx_runfiles().expect("rules_dx runfiles");
            assert_eq!(
                placeholder_inputs(&lock, &external, &rules),
                Vec::<String>::new(),
                "{workspace} reads a rules_dx file that analysis_srcs drops"
            );
        }

        fn changed_kept_files(&self) -> Vec<String> {
            let mut changed = Vec::new();
            for (path, bytes) in self.case.files() {
                let rel = dx_path::posix(&path);
                if GENERATED.iter().any(|dir| rel.starts_with(dir)) {
                    continue;
                }
                match self.kept.get(&rel) {
                    Some(text) if text.as_bytes() == bytes => {}
                    Some(_) => changed.push(format!("changed {rel}")),
                    None => changed.push(format!("added {rel}")),
                }
            }
            for rel in self.kept.keys() {
                if !self.case.join(rel).is_file() {
                    changed.push(format!("removed {rel}"));
                }
            }
            changed
        }
    }

    fn nonce() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_nanos()
    }

    fn host_path() -> String {
        env::var("PATH").expect("the test env sets PATH")
    }

    fn file_url(path: &Path) -> String {
        let text = path.to_string_lossy().replace('\\', "/");
        if text.starts_with('/') {
            format!("file://{text}")
        } else {
            format!("file:///{text}")
        }
    }

    fn asset_tag(extension: &str, name: &str, path: &Path) -> String {
        let sha256 = dx_testing::sha256_file(path).expect("hash the prebuilt tool");
        let real = fs::canonicalize(path).expect("resolve the prebuilt tool");
        let url = file_url(&dx_path::without_verbatim(&real));
        format!(
            "{extension}.asset(name = \"{name}\", os = \"{OS}\", cpu = \"{ARCH}\", url = \"{url}\", sha256 = \"{sha256}\")\n"
        )
    }

    fn dx_asset() -> String {
        format!(
            "dx_prebuilt = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_prebuilt\")\n{}",
            asset_tag("dx_prebuilt", "dx", &dx_testing::dx_binary()),
        )
    }

    fn prebuilt_assets() -> String {
        let gazelle = dx_testing::env_text("DX_E2E_GAZELLE");
        let gazelle = dx_testing::rlocation(gazelle.trim()).expect("DX_E2E_GAZELLE");
        format!(
            "{}dx_gazelle = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_gazelle\")\n{}",
            dx_asset(),
            asset_tag("dx_gazelle", "gazelle", &gazelle),
        )
    }

    fn with_local_rules_dx(rel: &str, text: &str, rules: &Path) -> String {
        let up = vec![".."; rel.matches('/').count() + 1].join("/");
        let relative = format!(
            "local_path_override(\n    module_name = \"rules_dx\",\n    path = \"{up}\",\n)\n"
        );
        let local = text.replace(&relative, &compose::local_rules_dx(rules));
        assert!(
            local != text || !text.contains("module_name = \"rules_dx\""),
            "{rel} overrides rules_dx with a path other than {up}"
        );
        local
    }

    #[test]
    fn dx_check_passes_on_the_generated_consumer() {
        let consumer = Consumer::new(&[]);
        let analyzed = consumer.bazel("", "build", &["--nobuild", SOURCE_DX]);
        assert!(
            analyzed.status.success(),
            "bazel build --nobuild {SOURCE_DX}:\n{}",
            analyzed.combined()
        );
        let mut check = vec!["@rules_dx//dx/launch:dx", "--", "check", "--"];
        check.extend(consumer.flags.iter().map(String::as_str));
        let checked = consumer.bazel("", "run", &check);
        assert!(
            checked.status.success(),
            "dx check:\n{}",
            checked.combined()
        );
    }

    #[test]
    fn loading_an_internal_bzl_fails_as_not_visible() {
        let consumer = Consumer::new(&PREBUILT);
        let built = consumer.bazel("internal_bzl", "build", &["//:all"]);
        let output = built.combined();
        assert!(!built.status.success(), "the build must fail:\n{output}");
        assert!(
            output.contains(NOT_VISIBLE),
            "no `{NOT_VISIBLE}`:\n{output}"
        );
    }

    #[test]
    fn a_dependency_that_sets_a_root_only_tag_warns_once() {
        let consumer = Consumer::new(&PREBUILT);
        let stopped = bazel_in(&consumer.case.join("root_only_tag"), &["shutdown"]);
        assert!(stopped.status.success(), "{}", stopped.combined());
        let queried = consumer.bazel(
            "root_only_tag",
            "query",
            &[
                "--color=no",
                "--curses=no",
                "@@rules_dx++python+dx_python_toolchains//:all",
            ],
        );
        let output = queried.combined();
        assert!(queried.status.success(), "the query must pass:\n{output}");
        assert_eq!(
            output.matches(ROOT_ONLY_WARNING).count(),
            1,
            "`{ROOT_ONLY_WARNING}` must appear once:\n{output}"
        );
        consumer.assert_reads_only_analysis_inputs("root_only_tag");
    }

    #[test]
    fn dx_check_passes_with_the_prebuilt_dx() {
        let consumer = Consumer::new(&PREBUILT);
        let mut check = vec!["@rules_dx//dx/launch:dx", "--", "check", "--"];
        check.extend(consumer.flags.iter().map(String::as_str));
        let checked = consumer.bazel("root_only_tag", "run", &check);
        assert!(
            checked.status.success(),
            "dx check:\n{}",
            checked.combined()
        );
        consumer.assert_reads_only_analysis_inputs("root_only_tag");
    }

    #[test]
    fn upgrading_rules_dx_by_an_unrelated_edit_reruns_no_action() {
        let before = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let file = before.join(UPGRADED_FILE);
        let edited = format!("{}{UNRELATED_DX_EDIT}", dx_testing::read(&file));
        let scratch = dx_test_scratch::tempdir("rules_dx_upgrade");
        let after = scratch.path();
        dx_testing::shadow_tree(&before, after, Path::new(UPGRADED_FILE), &edited);
        let case = Case::consumer_at("upgrade_consumer", &before, "");
        case.write(
            "BUILD.bazel",
            &STAMP_BUILD.replace("{run}", &nonce().to_string()),
        );
        let build = ["build", "--color=no", "--curses=no", "//:stamp"];
        let first = case.bazel(&build);
        assert!(first.status.success(), "first build:\n{}", first.combined());
        let module = dx_testing::read(&case.join("MODULE.bazel"));
        let upgraded = module.replace(
            &compose::local_rules_dx(&before),
            &compose::local_rules_dx(after),
        );
        assert_ne!(upgraded, module, "MODULE.bazel names no local rules_dx");
        case.write("MODULE.bazel", &upgraded);
        let second = case.bazel(&build);
        let output = second.combined();
        assert!(second.status.success(), "second build:\n{output}");
        assert!(
            first.combined().contains(", 1 local"),
            "the first build ran no action:\n{}",
            first.combined()
        );
        assert!(
            !output.contains(" local"),
            "the upgrade reran an action:\n{output}"
        );
    }

    #[test]
    fn dx_test_affected_selects_only_the_edited_target() {
        let consumer = Consumer::new(&[]);
        let seeded = consumer.dx("", &["test", "--affected"], &[]);
        assert!(
            seeded.status.success(),
            "dx test --affected (seed):\n{}",
            seeded.combined()
        );
        let path = consumer.case.root().join("pytools/rectangles.py");
        let text = dx_testing::read(&path);
        dx_testing::write(&path, format!("{text}{AFFECTED_EDIT}"));
        let tested = consumer.dx("", &["test", "--affected"], &[]);
        let output = tested.combined();
        assert!(tested.status.success(), "dx test --affected:\n{output}");
        let labels: BTreeSet<&str> = output
            .lines()
            .filter_map(|line| line.strip_prefix("Running test for "))
            .flat_map(str::split_whitespace)
            .collect();
        assert_eq!(
            labels,
            BTreeSet::from(["//pytools:rectangles_test"]),
            "{output}"
        );
    }
}
