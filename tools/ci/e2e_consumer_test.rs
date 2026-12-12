#[cfg(test)]
mod tests {
    use dx_nested::{Case, bazel_in, capture, case, compose};
    use dx_testing::Run;
    use std::collections::{BTreeMap, BTreeSet};
    use std::env;
    use std::env::consts::{ARCH, OS};
    #[cfg(unix)]
    use std::fs;
    use std::iter;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use std::path::Path;
    use std::process;
    use std::process::Stdio;

    const NOT_VISIBLE: &str = "is not visible for loading";

    const ROOT_ONLY_WARNING: &str = "module 'mid' sets python.toolchain(...), which is ignored";

    const SPAWN_STRATEGY: &str = if cfg!(windows) {
        "--spawn_strategy=local"
    } else {
        "--spawn_strategy=processwrapper-sandbox"
    };

    const MINIMAL: &str = "--remote_download_outputs=minimal";

    const PREBUILT: [&str; 2] = ["internal_bzl", "root_only_tag"];

    const AFFECTED_EDIT: &str = "\n\ndef unrelated_edit() -> int:\n    return 0\n";

    #[cfg(unix)]
    const UNRELATED_DX_EDIT: &str = "\n\ndef unrelated_dx_edit():\n    return None\n";

    #[cfg(unix)]
    const UPGRADED_FILE: &str = "core/platform_key.bzl";

    #[cfg(unix)]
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
            let rules = dx_testing::rules_dx_source().expect("rules_dx source");
            let key = dx_testing::env_text("DX_E2E_JSON");
            let snapshot = dx_testing::rlocation(key.trim()).expect("DX_E2E_JSON");
            let files: BTreeMap<String, String> =
                serde_json::from_str(&dx_testing::read(&snapshot)).expect("e2e.json");
            let case = case("e2e");
            let mut kept = BTreeMap::new();
            for (rel, text) in files {
                let mut text = with_local_rules_dx(&rel, &text, &rules);
                if prebuilt
                    .iter()
                    .any(|workspace| rel == format!("{workspace}/MODULE.bazel"))
                {
                    text.push_str(&prebuilt_assets());
                }
                case.write(&rel, &text);
                drop(kept.insert(rel, text));
            }
            let flags = iter::once(SPAWN_STRATEGY.to_owned())
                .chain(
                    env::var("DX_E2E_BAZEL_FLAGS")
                        .unwrap_or_default()
                        .split_whitespace()
                        .map(str::to_owned),
                )
                .collect();
            Self { case, flags, kept }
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
            let launcher = self.flags.join(" ");
            let host = host_path();
            let mut command = self.case.command(
                &dx_testing::dx_binary(),
                &[("DX_LAUNCHER_BAZEL_FLAGS", &launcher), ("PATH", &host)],
            );
            let _configured = command.current_dir(&dir).args(&args).stdin(Stdio::null());
            capture(command, "dx")
        }

        fn bazel(&self, workspace: &str, verb: &str, rest: &[&str]) -> Run {
            let mut args = vec![verb];
            let builds = verb != "query";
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

    #[cfg(unix)]
    fn shadow(from: &Path, to: &Path, rel: &Path, text: &str) {
        let mut components = rel.components();
        let first = dx_testing::must(components.next().ok_or(rel), "a path component");
        let rest = components.as_path();
        let () = dx_testing::must(fs::create_dir_all(to), "create the shadow directory");
        for entry in dx_testing::must(fs::read_dir(from), "list the checkout") {
            let name = dx_testing::must(entry, "read an entry").file_name();
            let skipped = name.to_string_lossy().starts_with("bazel-") || name == ".git";
            if name != first.as_os_str() && !skipped {
                let () =
                    dx_testing::must(symlink(from.join(&name), to.join(&name)), "link an entry");
            }
        }
        if rest.as_os_str().is_empty() {
            dx_testing::write(&to.join(first), text);
        } else {
            shadow(&from.join(first), &to.join(first), rest, text);
        }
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
        let url = file_url(path);
        format!(
            "{extension}.asset(name = \"{name}\", os = \"{OS}\", cpu = \"{ARCH}\", url = \"{url}\", sha256 = \"{sha256}\")\n"
        )
    }

    fn prebuilt_assets() -> String {
        let gazelle = dx_testing::env_text("DX_E2E_GAZELLE");
        let gazelle = dx_testing::rlocation(gazelle.trim()).expect("DX_E2E_GAZELLE");
        format!(
            "dx_prebuilt = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_prebuilt\")\ndx_gazelle = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_gazelle\")\n{}{}",
            asset_tag("dx_prebuilt", "dx", &dx_testing::dx_binary()),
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
        consumer.generate("");
        assert_eq!(
            consumer.changed_kept_files(),
            Vec::<String>::new(),
            "dx generate changed files git keeps"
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
        consumer.generate("internal_bzl");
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
        consumer.generate("root_only_tag");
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
    }

    #[test]
    fn dx_check_passes_with_the_prebuilt_dx() {
        let consumer = Consumer::new(&["root_only_tag"]);
        consumer.generate("root_only_tag");
        let mut check = vec!["@rules_dx//dx/launch:dx", "--", "check", "--"];
        check.extend(consumer.flags.iter().map(String::as_str));
        let checked = consumer.bazel("root_only_tag", "run", &check);
        assert!(
            checked.status.success(),
            "dx check:\n{}",
            checked.combined()
        );
    }

    #[cfg(unix)]
    #[test]
    fn upgrading_rules_dx_by_an_unrelated_edit_reruns_no_action() {
        let before = dx_testing::must(dx_testing::rules_dx_source(), "find the rules_dx source");
        let file = before.join(UPGRADED_FILE);
        let edited = format!("{}{UNRELATED_DX_EDIT}", dx_testing::read(&file));
        let scratch = dx_test_scratch::tempdir("rules_dx_upgrade");
        let after = scratch.path();
        shadow(&before, after, Path::new(UPGRADED_FILE), &edited);
        let case = Case::consumer_at("upgrade_consumer", &before, "");
        case.write(
            "BUILD.bazel",
            &STAMP_BUILD.replace("{run}", &process::id().to_string()),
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
        consumer.generate("");
        let root = consumer.case.root();
        let sandbox = dx_test_scratch::tempdir("e2e_affected_git");
        dx_test_git::init_main(root, sandbox.path());
        dx_test_git::commit_all(root, sandbox.path(), "baseline");
        let path = root.join("pytools/rectangles.py");
        let text = dx_testing::read(&path);
        dx_testing::write(&path, format!("{text}{AFFECTED_EDIT}"));
        let tested = consumer.dx("", &["test", "--affected"], &[]);
        let output = tested.combined();
        assert!(tested.status.success(), "dx test --affected:\n{output}");
        let labels: BTreeSet<&str> = output
            .split_whitespace()
            .filter(|word| word.starts_with("//") && word.contains(':'))
            .collect();
        assert_eq!(
            labels,
            BTreeSet::from(["//pytools:rectangles_test"]),
            "{output}"
        );
    }
}
