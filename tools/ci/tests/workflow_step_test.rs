#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Output;

    fn script(workflow: &str, job: &str, name: &str) -> String {
        ci_workflow::steps(workflow, job)
            .expect("the job has steps")
            .iter()
            .find(|step| step["name"] == name)
            .and_then(|step| step["run"].as_str())
            .expect("the job has the step")
            .to_owned()
    }

    fn run_step(script: &str, scratch: &Path, bazel: &str, env: &[(&str, &str)]) -> Output {
        let bin = scratch.join("bin");
        let fake = bin.join("bazel");
        dx_testing::shell_script(&fake, &format!("{bazel}\n"));
        dx_testing::script_command(&bin)
            .args(["--noprofile", "--norc", "-eo", "pipefail", "-c"])
            .arg(script)
            .current_dir(scratch)
            .env("RULES_DX_REPO", "dx")
            .env("RUNNER_TEMP", scratch.join("runner_temp"))
            .envs(env.iter().copied())
            .output()
            .expect("bash runs")
    }

    #[test]
    fn a_site_target_without_one_site_directory_is_named_with_what_it_gave() {
        let scratch = dx_test_scratch::tempdir("docs_render_step");
        let env_file = scratch.path().join("github_env");
        let output = run_step(
            &script(
                ".github/workflows/reusable-docs.yml",
                "docs-check",
                "Render and validate the rendered site",
            ),
            scratch.path(),
            "case \"$1\" in cquery) printf 'bazel-bin/a\\nbazel-bin/b\\n' ;; esac",
            &[
                ("DX_DOCS_FORBID", ""),
                ("DX_DOCS_LANDING", "false"),
                ("DX_DOCS_SITE", "//docs:site"),
                ("GITHUB_ENV", env_file.to_str().expect("a UTF-8 path")),
            ],
        );

        let printed = String::from_utf8_lossy(&output.stdout);
        assert!(!output.status.success());
        assert!(
            printed.contains(
                "::error::dx-ci: //docs:site must give one directory with index.html at its \
                 root; it gave: bazel-bin/a bazel-bin/b"
            ),
            "{printed}"
        );
    }
}
