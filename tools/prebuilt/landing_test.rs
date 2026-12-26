#[cfg(test)]
mod tests {
    use dx_test_git::{commit_all, git_ok, init_bare, init_main, path_with_git};
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, Output};

    const BAZEL: &str = "mkdir -p bazel-bin/tools/prebuilt
cat patches/* | tr -d '\\n' > bazel-bin/tools/prebuilt/archive_inputs.json
";

    fn git(root: &Path, args: &[&str]) {
        drop(git_ok(root, root, args));
    }

    fn landing(on_main: (&str, &str), on_branch: (&str, &str)) -> (Output, String) {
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
        commit_all(&work, &work, "base");
        git(&work, &["checkout", "--quiet", "-b", "feature/x"]);
        for (branch, (file, text)) in [("feature/x", on_branch), ("main", on_main)] {
            git(&work, &["checkout", "--quiet", branch]);
            write_file(&work, file, text);
            commit_all(&work, &work, branch);
        }
        git(&work, &["push", "--quiet", "origin", "main", "feature/x"]);
        git(&work, &["checkout", "--quiet", "--detach", "main~1"]);
        dx_testing::shell_script(&dir.path().join("bin/bazel"), BAZEL);
        write_file(dir.path(), "output", "");
        let output = dir.path().join("output");
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_LANDING"))
            .arg(dir.path().join("merged"))
            .current_dir(&work)
            .env("PATH", path_with_git([dir.path().join("bin")]))
            .env("BRANCH", "feature/x")
            .env("GITHUB_OUTPUT", &output)
            .run_output()
            .expect("run landing.sh");
        (done, dx_testing::read(&output))
    }

    #[test]
    fn the_inputs_are_those_of_the_branch_merged_into_the_present_main() {
        for (on_main, on_branch, inputs) in [
            (("patches/a", "main"), ("other", "x"), "mainb"),
            (("other", "x"), ("patches/b", "branch"), "abranch"),
            (("patches/a", "main"), ("patches/b", "branch"), "mainbranch"),
        ] {
            let (done, output) = landing(on_main, on_branch);
            dx_testing::assert_success(&done);
            assert_eq!(output, format!("inputs={inputs}\n"));
        }
    }

    #[test]
    fn a_branch_that_conflicts_with_main_has_no_inputs() {
        let (done, output) = landing(("patches/a", "main"), ("patches/a", "branch"));
        dx_testing::assert_exit_code(&done, 1);
        let text = String::from_utf8_lossy(&done.stdout);
        assert!(text.contains("Merge main into feature/x"), "{text}");
        assert_eq!(output, "");
    }
}
