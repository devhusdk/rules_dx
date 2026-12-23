#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::process::Command;

    const UNDECLARED: &str = "//rust/tests/conformance:lint_undeclared_cross_lint_test";

    fn run(accepted: &[&str], tests: &str) -> (Option<i32>, String) {
        let dir = dx_test_scratch::tempdir("cross-lints");
        dx_test_scratch::write_file(dir.path(), "accepted", &accepted.join("\n"));
        dx_test_scratch::write_file(dir.path(), "tests", tests);
        dx_testing::executable_script(
            &dir.path().join("bazel"),
            "#!/usr/bin/env bash\nhere=\"$(dirname \"$0\")\"\nif [[ $1 == query ]]; then cat \"$here/tests\"; exit; fi\nskip=1\nfor arg in \"$@\"; do\n  case \"$arg\" in\n    --noskip_incompatible_explicit_targets) skip= ;;\n    --target_pattern_file=*) labels=\"${arg#*=}\" ;;\n  esac\ndone\nif [[ -n $skip ]]; then exit 0; fi\nstatus=0\nwhile read -r label; do\n  if ! grep -qxF \"$label\" \"$here/accepted\"; then\n    echo \"ERROR: Target $label is incompatible and cannot be built, but was explicitly requested.\" >&2\n    status=1\n  fi\ndone < \"$labels\"\nexit $status\n",
        );
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_CROSS_LINTS_SH"))
            .env_clear()
            .env("PATH", dx_testing::path_with_system_tools(dir.path()))
            .run_output()
            .expect("run cross_lints.sh");
        let stderr = String::from_utf8(done.stderr).expect("utf-8 stderr");
        (done.status.code(), stderr)
    }

    #[test]
    fn passes_when_only_the_undeclared_fixture_is_refused() {
        let (code, stderr) = run(&["//a:a", "//b:b"], "//a:a\n//b:b\n");
        assert_eq!(code, Some(0), "{stderr}");
    }

    #[test]
    fn a_skipped_cross_lint_test_fails_and_is_named() {
        let (code, stderr) = run(&["//a:a"], "//a:a\n//b:b\n");
        assert_eq!(code, Some(1), "{stderr}");
        assert!(stderr.contains("//b:b is incompatible"), "{stderr}");
    }

    #[test]
    fn fails_when_the_undeclared_fixture_is_accepted() {
        let (code, stderr) = run(&[UNDECLARED, "//a:a"], "//a:a\n");
        assert_eq!(code, Some(1), "{stderr}");
    }

    #[test]
    fn fails_when_there_is_nothing_to_check() {
        let (code, stderr) = run(&[], "");
        assert_eq!(code, Some(1), "{stderr}");
    }
}
