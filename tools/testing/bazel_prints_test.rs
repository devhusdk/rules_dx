#[cfg(test)]
mod tests {
    use dx_nested_core as nested;
    use dx_testing::cli::{events_of_kind, json_events};

    const WARNING: &str = "WARNING: dx_prints: module 'dep' sets dx_prints.tag(...), which only the root module may set";

    const TRACE: &str = "dx_prints trace";

    fn prints(stderr: &str) -> Vec<&str> {
        stderr
            .lines()
            .filter_map(|line| line.strip_prefix("DEBUG: ")?.split_once(": "))
            .map(|(_, message)| message)
            .collect()
    }

    #[test]
    fn a_piped_dx_build_shows_print_warnings_once_and_drops_other_prints() {
        let case = nested::case("prints");
        case.write("MODULE.bazel", "module(name = \"prints\")\n");
        case.write(
            "defs.bzl",
            &format!("print(\"{WARNING}\")\nprint(\"{TRACE}\")\nNAME = \"a\"\n"),
        );
        case.write(
            "BUILD.bazel",
            "load(\":defs.bzl\", \"NAME\")\n\nfilegroup(name = NAME, srcs = [\"a.txt\"])\n",
        );
        case.write("a.txt", "a\n");
        case.write(
            ".bazelrc",
            "build:dx_build_dev --compilation_mode=fastbuild\n",
        );
        let root = case.root().display().to_string();

        let run = case.run(
            &dx_testing::dx_binary(),
            &["build", "--workspace", &root, "--output=json", "//:a"],
            &[],
        );
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        assert_eq!(prints(&run.stderr), [WARNING], "{output}");
        assert!(!run.stdout.contains(TRACE), "{output}");
    }

    #[test]
    fn a_fail_call_in_a_rule_or_macro_gives_its_code_and_the_place_to_fix() {
        let case = nested::case("fails");
        case.write("MODULE.bazel", "module(name = \"fails\")\n");
        case.write(
            "defs.bzl",
            r#"def _stops_impl(ctx):
    fail("{}: set `main`".format(ctx.label))

stops = rule(implementation = _stops_impl)

def stopping_macro(name):
    fail("{}: set `main`".format(name))
"#,
        );
        case.write("BUILD.bazel", "");
        case.write(
            "rule/BUILD.bazel",
            "load(\"//:defs.bzl\", \"stops\")\n\nstops(name = \"a\")\n",
        );
        case.write(
            "macro/BUILD.bazel",
            "load(\"//:defs.bzl\", \"stopping_macro\")\n\nstopping_macro(name = \"a\")\n",
        );
        case.write(
            ".bazelrc",
            "build:dx_build_dev --compilation_mode=fastbuild\n",
        );
        let root = case.root().display().to_string();
        for package in ["rule", "macro"] {
            let run = case.run(
                &dx_testing::dx_binary(),
                &[
                    "build",
                    "--workspace",
                    &root,
                    "--output=json",
                    &format!("//{package}:a"),
                ],
                &[],
            );
            let output = run.combined();
            assert!(!run.status.success(), "{output}");
            let events = json_events(&run.stdout);
            let error = events_of_kind(&events, "error")
                .into_iter()
                .find(|event| event["code"] == "starlark_fail")
                .unwrap_or_else(|| panic!("{output}"));
            let next = error["next"].as_str().unwrap_or_default();
            assert!(
                next.contains(&format!("{package}/BUILD.bazel:3:")),
                "{output}"
            );
        }
    }
}
