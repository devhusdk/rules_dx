#[cfg(test)]
mod tests {
    use dx_test_git::{commit_all, git_ok, init_bare, init_main, path_with_git};
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    const DX: &str = "printf '%s\\n' \"$@\" >> \"$CALLS/dx\"
shift 2
for file; do
if grep -q unowned \"$file\"; then echo 'dx: no_owner: no Bazel target owns it'; exit 2; fi
done
for file; do
if grep -q unformatted \"$file\"; then exit 1; fi
done
";

    const GH: &str = "case \"$*\" in
*merge_method*) printf '%s\\n' \"$@\" > \"$CALLS/gh\" ;;
*) git rev-parse HEAD ;;
esac
";

    struct Pull {
        dir: TempDir,
        work: PathBuf,
    }

    fn git(work: &Path, args: &[&str]) -> String {
        git_ok(work, work, args).trim().to_owned()
    }

    fn run(work: &Path, args: &[&str]) {
        drop(git(work, args));
    }

    fn pull(on_branch: &[(&str, &str)]) -> Pull {
        let dir = tempdir("merge");
        let origin = dir.path().join("origin.git");
        let work = dir.path().join("work");
        std::fs::create_dir_all(&work).expect("create");
        init_bare(&origin, dir.path());
        init_main(&work, &work);
        run(
            &work,
            &["remote", "add", "origin", &origin.display().to_string()],
        );
        run(&work, &["config", "user.name", "dx"]);
        run(&work, &["config", "user.email", "dx@localhost"]);
        write_file(&work, "base", "base");
        commit_all(&work, &work, "base");
        run(&work, &["checkout", "--quiet", "-b", "feature"]);
        for &(file, text) in on_branch {
            write_file(&work, file, text);
            commit_all(&work, &work, file);
        }
        run(&work, &["checkout", "--quiet", "main"]);
        write_file(&work, "landed", "by another pull request");
        commit_all(&work, &work, "landed");
        run(&work, &["push", "--quiet", "origin", "main", "feature"]);
        run(&work, &["checkout", "--quiet", "feature"]);
        for (tool, body) in [("dx", DX), ("gh", GH)] {
            dx_testing::shell_script(&dir.path().join("bin").join(tool), body);
        }
        std::fs::create_dir_all(dir.path().join("calls")).expect("create");
        Pull { dir, work }
    }

    impl Pull {
        fn merge(&self) -> Output {
            Command::new("bash")
                .arg(dx_testing::env_file("DX_MERGE"))
                .arg("7")
                .current_dir(&self.work)
                .env("PATH", path_with_git([self.dir.path().join("bin")]))
                .env("CALLS", self.dir.path().join("calls"))
                .run_output()
                .expect("run merge.sh")
        }

        fn called(&self, tool: &str) -> Option<String> {
            std::fs::read_to_string(self.dir.path().join("calls").join(tool)).ok()
        }

        fn pushed(&self) -> String {
            git(&self.work, &["ls-remote", "origin", "refs/heads/feature"])
        }
    }

    #[test]
    fn only_the_changed_files_are_formatted_and_the_merged_head_holds_main() {
        let pull = pull(&[("a b", "fine"), ("c", "fine")]);
        dx_testing::assert_success(&pull.merge());
        assert_eq!(
            pull.called("dx").as_deref(),
            Some("format\n--output=text\na b\nc\n")
        );
        assert!(pull.work.join("landed").is_file());
        let head = git(&pull.work, &["rev-parse", "HEAD"]);
        assert!(pull.pushed().starts_with(&head));
        let merge = pull.called("gh").expect("merged");
        assert!(merge.contains("/pulls/7/merge\n"), "{merge}");
        assert!(merge.contains(&format!("sha={head}\n")), "{merge}");
    }

    #[test]
    fn a_file_no_target_owns_is_named_and_the_others_still_merge() {
        let pull = pull(&[("a", "fine"), ("ignored", "unowned")]);
        let output = pull.merge();
        dx_testing::assert_success(&output);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("format not checked, no Bazel target owns ignored\n"),
            "{stderr}"
        );
        assert!(pull.called("gh").is_some());
    }

    #[test]
    fn nothing_is_pushed_or_merged_without_formatted_committed_changes() {
        for (on_branch, uncommitted, formats) in [
            (&[("a", "unformatted")][..], false, true),
            (&[("a", "unformatted"), ("b", "unowned")], false, true),
            (&[("a", "unowned"), ("b", "unformatted")], false, true),
            (&[("a", "fine")], true, false),
            (&[], false, false),
        ] {
            let pull = pull(on_branch);
            if uncommitted {
                write_file(&pull.work, "base", "edited");
            }
            let before = pull.pushed();
            dx_testing::assert_exit_code(&pull.merge(), 1);
            assert_eq!(pull.called("dx").is_some(), formats);
            assert_eq!(pull.called("gh"), None);
            assert_eq!(pull.pushed(), before);
        }
    }
}
