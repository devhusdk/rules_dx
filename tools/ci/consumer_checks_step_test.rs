#[cfg(test)]
mod tests {
    use dx_nested_core as nested;
    use dx_testing::CommandExt as _;
    use serde_json::Value;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const WORKFLOW: &str = ".github/workflows/reusable-consumer.yml";

    const STEP: &str = "Run the checks";

    const LAUNCHER: &str = r##"def _impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.write(out, "#!/bin/sh\necho \"launched dx $*\"\n", is_executable = True)
    return [DefaultInfo(executable = out)]

launcher = rule(implementation = _impl, executable = True)
"##;

    const LAUNCHER_BUILD: &str = r#"load(":launcher.bzl", "launcher")

launcher(
    name = "dx",
    visibility = ["//visibility:public"],
)
"#;

    const MODULE: &str = r#"module(name = "consumer")

bazel_dep(name = "rules_dx", dev_dependency = True, repo_name = "dx")
local_path_override(
    module_name = "rules_dx",
    path = "rules_dx",
)
"#;

    fn checks_steps() -> Vec<Value> {
        ci_workflow::steps(WORKFLOW, "checks").expect("the checks job has steps")
    }

    fn setup_bazelrc(steps: &[Value]) -> String {
        let text = steps
            .iter()
            .find_map(|step| step.pointer("/with/bazelrc").and_then(Value::as_str))
            .expect("the checks job writes a bazelrc");
        text.split_inclusive('\n')
            .filter(|line| !line.contains("${{"))
            .collect()
    }

    fn checks_script(steps: &[Value]) -> &str {
        steps
            .iter()
            .find(|step| step["name"] == STEP)
            .and_then(|step| step["run"].as_str())
            .expect("the checks job runs the checks")
    }

    fn consumer() -> nested::Case {
        let case = nested::case("consumer_checks_step");
        case.write("MODULE.bazel", MODULE);
        case.write("BUILD.bazel", "");
        case.write("REPO.bazel", "ignore_directories([\"rules_dx\"])\n");
        case.write("rules_dx/MODULE.bazel", "module(name = \"rules_dx\")\n");
        case.write("rules_dx/dx/launch/BUILD.bazel", LAUNCHER_BUILD);
        case.write("rules_dx/dx/launch/launcher.bzl", LAUNCHER);
        let locked = case.bazel(&["mod", "deps", "--lockfile_mode=update"]);
        assert!(locked.status.success(), "{}", locked.combined());
        case
    }

    #[test]
    fn the_checks_step_builds_and_starts_dx_under_the_bazelrc_of_its_job() {
        let steps = checks_steps();
        let case = consumer();
        let temp = case.join("runner_temp");
        let summary = case.join("summary.md");
        let mut command = case.command(Path::new("/bin/bash"), &[("PATH", "/usr/bin:/bin")]);
        let home = command
            .get_envs()
            .find_map(|(key, value)| (key == "HOME").then_some(value).flatten())
            .map(PathBuf::from)
            .expect("the harness sets HOME");
        dx_testing::write(&home.join(".bazelrc"), setup_bazelrc(&steps));
        let _configured = command
            .current_dir(case.root())
            .args(["--noprofile", "--norc", "-eo", "pipefail", "-c"])
            .arg(checks_script(&steps))
            .env("BAZEL_CONFIG", "")
            .env("BB_ARGS", "")
            .env("DX_BUF_BREAKING", "false")
            .env("DX_CHECK_LINES", "check|check||true")
            .env("DX_LINK_CHECK_ONLINE", "false")
            .env("GITHUB_STEP_SUMMARY", &summary)
            .env("RULES_DX_REPO", "dx")
            .env("RUNNER_TEMP", temp);
        let run = case.capture(command, "checks step");
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        assert!(output.contains("launched dx check "), "{output}");
        let summary = dx_testing::read(&summary);
        assert!(summary.starts_with("check: passed "), "{summary}");
    }

    #[test]
    fn comments_that_cannot_be_listed_are_not_taken_as_no_comment() {
        let steps = checks_steps();
        let script = steps
            .iter()
            .find(|step| step["name"] == "Publish PR summary comment (dedup marker, fork-safe)")
            .and_then(|step| step["run"].as_str())
            .expect("the checks job comments on the pull request");
        let dir = dx_test_scratch::tempdir("consumer-comment");
        let calls = dir.path().join("calls");
        dx_testing::shell_script(
            &dir.path().join("bin/gh"),
            "echo \"$*\" >> \"$DX_CALLS\"\ncase \"$*\" in\n--version) echo 'gh version 2.0.0' ;;\napi*) exit 1 ;;\nesac\n",
        );
        dx_testing::shell_script(&dir.path().join("bin/jq"), "echo jq-1.7\n");
        dx_testing::write(&dir.path().join("coverage_comment.md"), "covered");
        let done = Command::new("/bin/bash")
            .arg("-c")
            .arg(script)
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", dir.path().join("bin").display()),
            )
            .env("DX_CALLS", &calls)
            .env("DX_INVOCATION_ID", "")
            .env("GITHUB_REPOSITORY", "o/r")
            .env("GITHUB_STEP_SUMMARY", dir.path().join("summary"))
            .env("HEAD_REPO", "o/r")
            .env("PLATFORM", "linux_x86_64")
            .env("PR_NUMBER", "1")
            .env("RUNNER_TEMP", dir.path())
            .run_output()
            .expect("run the comment step");
        assert!(!done.status.success(), "{done:?}");
        let calls = dx_testing::read(&calls);
        assert!(!calls.contains("pr comment"), "{calls}");
    }
}
