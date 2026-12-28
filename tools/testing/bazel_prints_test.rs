#[cfg(test)]
mod tests {
    use dx_nested_core as nested;
    use dx_testing::cli::{events_of_kind, json_events};
    use std::time::{SystemTime, UNIX_EPOCH};

    const WARNING: &str = "WARNING: dx_prints: module 'dep' sets dx_prints.tag(...), which only the root module may set";

    const TRACE: &str = "dx_prints trace";

    const COMPILER_WARNING: &str = "a.c:1:1: warning: unused variable";

    const ACTION_STDOUT: &str = "what the action wrote to stdout";

    const PROGRAM_STDOUT: &str = "what the program wrote";

    fn case_with_noisy_action(name: &str) -> nested::Case {
        let (tool, program) = if cfg!(windows) {
            ("tool.bat", format!("@echo {PROGRAM_STDOUT} %*\r\n"))
        } else {
            (
                "tool.sh",
                format!("#!/bin/sh\necho '{PROGRAM_STDOUT}' \"$@\"\n"),
            )
        };
        let run = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock after 1970")
            .as_nanos();
        let case = nested::case(name);
        case.write("MODULE.bazel", &format!("module(name = \"{name}\")\n"));
        case.write("program.txt", &program);
        case.write(
            "BUILD.bazel",
            &format!(
                "genrule(\n    name = \"tool\",\n    srcs = [\"program.txt\"],\n    outs = [\"{tool}\"],\n    cmd = \": {run}; echo '{ACTION_STDOUT}'; echo '{COMPILER_WARNING}' >&2; cp $< $@\",\n    executable = True,\n)\n"
            ),
        );
        case.write(
            ".bazelrc",
            "build:dx_build_dev --compilation_mode=fastbuild\n",
        );
        case
    }

    fn dx(case: &nested::Case, args: &[&str]) -> dx_testing::Run {
        let root = case.root().display().to_string();
        let (command, rest) = args.split_first().expect("a dx command");
        let mut words = vec![*command, "--workspace", &root];
        words.extend(rest);
        case.run(&dx_testing::dx_binary(), &words, &[])
    }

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
    fn a_piped_dx_build_shows_what_a_successful_action_wrote() {
        let case = case_with_noisy_action("action_output");
        let run = dx(&case, &["build", "--output=json", "//:tool"]);
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        assert!(run.stderr.contains(COMPILER_WARNING), "{output}");
        assert!(run.stderr.contains(ACTION_STDOUT), "{output}");
        assert!(!run.stderr.contains("INFO: Analyzed"), "{output}");
    }

    #[test]
    fn a_piped_dx_build_says_when_bazel_left_out_an_actions_output() {
        let case = case_with_noisy_action("action_output_limit");
        let run = dx(
            &case,
            &[
                "build",
                "--output=json",
                "//:tool",
                "--",
                "--experimental_ui_max_stdouterr_bytes=1",
            ],
        );
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        assert!(!run.stderr.contains(COMPILER_WARNING), "{output}");
        assert!(
            run.stderr
                .contains("exceeds maximum size of --experimental_ui_max_stdouterr_bytes=1 bytes"),
            "{output}"
        );
    }

    #[test]
    fn dx_run_keeps_what_its_build_wrote_off_the_programs_stdout() {
        let case = case_with_noisy_action("run_output");
        let run = dx(&case, &["run", "//:tool"]);
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        assert_eq!(run.stdout.trim_end(), PROGRAM_STDOUT, "{output}");
        assert!(run.stderr.contains(ACTION_STDOUT), "{output}");
        assert!(run.stderr.contains(COMPILER_WARNING), "{output}");
    }

    #[test]
    fn dx_run_in_ci_without_a_terminal_starts_the_program_with_its_arguments() {
        let case = case_with_noisy_action("run_in_ci");
        let root = case.root().display().to_string();
        let run = case.run(
            &dx_testing::dx_binary(),
            &[
                "run",
                "--workspace",
                &root,
                "--bazel-option=--lockfile_mode=off",
                "//:tool",
                "--",
                "--version",
            ],
            &[("CI", "true")],
        );
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        assert_eq!(
            run.stdout.trim_end(),
            format!("{PROGRAM_STDOUT} --version"),
            "{output}"
        );
    }

    #[test]
    fn a_piped_dx_generate_shows_a_module_extension_warning_once() {
        let case = nested::case("extension_prints");
        case.write(
            "MODULE.bazel",
            "module(name = \"rules_dx\")\n\ndx_prints = use_extension(\"//dx:extensions.bzl\", \"dx_prints\")\nuse_repo(dx_prints, \"dx_prints_hub\")\n",
        );
        case.write("BUILD.bazel", "");
        case.write(
            ".bazelrc",
            "build:dx_build_dev --compilation_mode=fastbuild\n",
        );
        case.write(
            "dx/extensions.bzl",
            &format!(
                "def _hub(rctx):\n    rctx.file(\"BUILD.bazel\")\n    rctx.file(\"defs.bzl\", \"NAME = 'generate'\\n\")\n\nhub = repository_rule(implementation = _hub)\n\ndef _dx_prints(mctx):\n    print(\"{WARNING}\")\n    print(\"{TRACE}\")\n    hub(name = \"dx_prints_hub\")\n\ndx_prints = module_extension(implementation = _dx_prints)\n"
            ),
        );
        let (script, text) = if cfg!(windows) {
            (
                "generate.bat",
                r#"@echo {"mode":"default","result":"clean","scopes":[{"value":"//...","results_complete":true}]}>"%DX_GENERATE_INTENDED%"\r\n"#,
            )
        } else {
            (
                "generate.sh",
                r#"#!/bin/sh\necho '{"mode":"default","result":"clean","scopes":[{"value":"//...","results_complete":true}]}' >"$DX_GENERATE_INTENDED"\n"#,
            )
        };
        case.write(
            "dx/defs.bzl",
            &format!(
                "def _generate(ctx):\n    out = ctx.actions.declare_file(ctx.label.name + \"/{script}\")\n    ctx.actions.write(out, '''{text}''', is_executable = True)\n    return [DefaultInfo(executable = out)]\n\ngenerate = rule(implementation = _generate, executable = True)\n"
            ),
        );
        case.write(
            "dx/BUILD.bazel",
            "load(\"@dx_prints_hub//:defs.bzl\", \"NAME\")\nload(\":defs.bzl\", \"generate\")\n\ngenerate(name = NAME, visibility = [\"//visibility:public\"])\n",
        );
        let root = case.root().display().to_string();

        let run = case.run(
            &dx_testing::dx_binary(),
            &["generate", "--apply", "--workspace", &root, "--output=json"],
            &[],
        );
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        let shown = prints(&run.stderr);
        let warnings = shown.iter().filter(|message| **message == WARNING);
        assert_eq!(warnings.count(), 1, "{output}");
        assert!(!output.contains(TRACE), "{output}");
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
