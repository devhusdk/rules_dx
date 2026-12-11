#[cfg(test)]
mod tests {
    use dx_nested::{Case, bazel_in, capture, case, compose};
    use dx_testing::Run;
    use std::collections::BTreeMap;
    use std::env;
    use std::iter;
    use std::path::Path;
    use std::process::Stdio;

    const NOT_VISIBLE: &str = "is not visible for loading";

    const ROOT_ONLY_WARNING: &str = "module 'mid' sets python.toolchain(...), which is ignored";

    const SPAWN_STRATEGY: &str = if cfg!(windows) {
        "--spawn_strategy=local"
    } else {
        "--spawn_strategy=processwrapper-sandbox"
    };

    const MINIMAL: &str = "--remote_download_outputs=minimal";

    const GENERATED: [&str; 2] = [".dx/", "third_party/rules_dx/"];

    struct Consumer {
        case: Case,
        flags: Vec<String>,
        kept: BTreeMap<String, String>,
    }

    impl Consumer {
        fn new() -> Self {
            let rules = dx_testing::rules_dx_source().expect("rules_dx source");
            let key = dx_testing::env_text("DX_E2E_JSON");
            let snapshot = dx_testing::rlocation(key.trim()).expect("DX_E2E_JSON");
            let files: BTreeMap<String, String> =
                serde_json::from_str(&dx_testing::read(&snapshot)).expect("e2e.json");
            let case = case("e2e");
            let mut kept = BTreeMap::new();
            for (rel, text) in files {
                let text = with_local_rules_dx(&rel, &text, &rules);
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
            let dir = self.case.join(workspace);
            let mut args = vec!["generate".to_owned(), "--apply".to_owned(), "--".to_owned()];
            args.extend(self.flags.iter().cloned());
            args.push(MINIMAL.to_owned());
            let launcher = self.flags.join(" ");
            let host = host_path();
            let mut command = self.case.command(
                &dx_testing::env_file("DX_BIN"),
                &[("DX_LAUNCHER_BAZEL_FLAGS", &launcher), ("PATH", &host)],
            );
            let _configured = command.current_dir(&dir).args(&args).stdin(Stdio::null());
            let done = capture(command, "dx generate");
            assert!(
                done.status.success(),
                "dx generate in {workspace}:\n{}",
                done.combined()
            );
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
            let host = host_path();
            let path =
                env::join_paths(iter::once(bin.to_path_buf()).chain(env::split_paths(&host)))
                    .expect("join PATH");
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
                let rel = dx_testing::posix(&path);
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

    fn host_path() -> String {
        env::var("PATH").expect("the test env sets PATH")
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
    fn generate_keeps_the_committed_files() {
        let consumer = Consumer::new();
        consumer.generate("");
        assert_eq!(
            consumer.changed_kept_files(),
            Vec::<String>::new(),
            "dx generate changed files git keeps"
        );
    }

    fn dx_phase_passes_on_the_generated_consumer(phase: &str) {
        let consumer = Consumer::new();
        consumer.generate("");
        let mut args = vec!["@rules_dx//dx/launch:dx", "--", phase, "--"];
        args.extend(consumer.flags.iter().map(String::as_str));
        let checked = consumer.bazel("", "run", &args);
        assert!(
            checked.status.success(),
            "dx {phase}:\n{}",
            checked.combined()
        );
    }

    #[test]
    fn dx_generate_passes_on_the_generated_consumer() {
        dx_phase_passes_on_the_generated_consumer("generate");
    }

    #[test]
    fn dx_format_passes_on_the_generated_consumer() {
        dx_phase_passes_on_the_generated_consumer("format");
    }

    #[test]
    fn dx_lint_passes_on_the_generated_consumer() {
        dx_phase_passes_on_the_generated_consumer("lint");
    }

    #[test]
    fn dx_typecheck_passes_on_the_generated_consumer() {
        dx_phase_passes_on_the_generated_consumer("typecheck");
    }

    #[test]
    fn loading_an_internal_bzl_fails_as_not_visible() {
        let consumer = Consumer::new();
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
        let consumer = Consumer::new();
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
}
