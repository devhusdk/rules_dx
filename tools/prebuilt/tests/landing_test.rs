#[cfg(test)]
mod tests {
    use dx_test_git::{commit_all, git_ok, init_bare, init_main};
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::path::Path;
    use std::process::Output;

    const BAZEL: &str = "mkdir -p bazel-bin/tools/prebuilt
cat patches/* | tr -d '\\n' > bazel-bin/tools/prebuilt/archive_inputs.json
";

    const PINS: &str = "cli/prebuilt/prebuilt.json";

    fn git(root: &Path, args: &[&str]) {
        drop(git_ok(root, root, args));
    }

    fn landing(on_main: &[(&str, &str)], on_branch: &[(&str, &str)]) -> (Output, String) {
        landing_after(on_main, on_branch, |_| {})
    }

    fn landing_after(
        on_main: &[(&str, &str)],
        on_branch: &[(&str, &str)],
        builds_done: impl FnOnce(&Path),
    ) -> (Output, String) {
        let dir = tempdir("prebuilt-landing");
        let origin = dir.path().join("origin.git");
        let work = dir.path().join("work");
        std::fs::create_dir_all(&work).expect("create");
        init_bare(&origin, dir.path());
        init_main(&work, &work);
        git(
            &work,
            &["remote", "add", "origin", &origin.display().to_string()],
        );
        write_file(&work, "patches/a", "a");
        write_file(&work, "patches/b", "b");
        write_file(&work, PINS, "base");
        commit_all(&work, &work, "base");
        git(&work, &["checkout", "--quiet", "-b", "feature/x"]);
        for (branch, files) in [("feature/x", on_branch), ("main", on_main)] {
            git(&work, &["checkout", "--quiet", branch]);
            for &(file, text) in files {
                write_file(&work, file, text);
                commit_all(&work, &work, file);
            }
        }
        git(&work, &["push", "--quiet", "origin", "main", "feature/x"]);
        let built = format!("feature/x~{}", on_branch.len() - 1);
        let commit = git_ok(&work, &work, &["rev-parse", &built]);
        builds_done(&work);
        let checkout = dir.path().join("checkout");
        git(
            dir.path(),
            &[
                "clone",
                "--quiet",
                "--no-local",
                "--branch",
                "main",
                &origin.display().to_string(),
                &checkout.display().to_string(),
            ],
        );
        dx_testing::shell_script(&dir.path().join("bin/bazel"), BAZEL);
        write_file(dir.path(), "output", "");
        let output = dir.path().join("output");
        let bin = dir.path().join("bin");
        dx_testing::shim_script(&bin.join("git"), dx_test_git::git_program(), "");
        let done = dx_testing::script_command(&bin)
            .arg(dx_testing::env_file("DX_LANDING"))
            .arg(dir.path().join("merged"))
            .current_dir(&checkout)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("BRANCH", "feature/x")
            .env("COMMIT", commit)
            .env("GITHUB_OUTPUT", &output)
            .run_output()
            .expect("run landing.sh");
        (done, dx_testing::read(&output))
    }

    #[test]
    fn the_inputs_are_those_of_the_branch_and_of_it_merged_into_the_present_main() {
        for (on_main, on_branch, branch, merged) in [
            (("patches/a", "main"), ("other", "x"), "ab", "mainb"),
            (
                ("other", "x"),
                ("patches/b", "branch"),
                "abranch",
                "abranch",
            ),
            (
                ("patches/a", "main"),
                ("patches/b", "branch"),
                "abranch",
                "mainbranch",
            ),
        ] {
            let (done, output) = landing(&[on_main], &[on_branch]);
            dx_testing::assert_success(&done);
            assert_eq!(output, format!("branch_inputs={branch}\ninputs={merged}\n"));
        }
    }

    #[test]
    fn a_branch_squashed_into_main_and_started_again_still_lands() {
        let (done, output) = landing_after(&[("other", "x")], &[("patches/b", "branch")], |work| {
            git(work, &["checkout", "--quiet", "main"]);
            git(work, &["merge", "--quiet", "--squash", "feature/x"]);
            commit_all(work, work, "squashed");
            git(work, &["push", "--quiet", "origin", "main"]);
            git(
                work,
                &["push", "--quiet", "--force", "origin", "main:feature/x"],
            );
        });
        dx_testing::assert_success(&done);
        assert_eq!(output, "branch_inputs=abranch\ninputs=abranch\n");
    }

    #[test]
    fn a_conflict_names_a_re_run_only_while_the_built_pins_still_apply() {
        let on_main = ("patches/a", "main");
        let on_branch = ("patches/a", "branch");
        for (main, branch, next) in [
            (&[on_main][..], &[on_branch][..], "re-run the failed jobs"),
            (&[on_main, (PINS, "main")], &[on_branch], "dispatch again"),
            (&[on_main], &[on_branch, (PINS, "branch")], "dispatch again"),
        ] {
            let (done, output) = landing(main, branch);
            dx_testing::assert_exit_code(&done, 1);
            let text = String::from_utf8_lossy(&done.stdout);
            let advice = format!("Merge main into feature/x, then {next}");
            assert!(text.contains(&advice), "{text}");
            assert_eq!(output, "");
        }
    }
}
