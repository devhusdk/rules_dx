#[cfg(test)]
mod tests {
    use core::time::Duration;
    use dx_testing::{Run, env_file, env_files, path_text, read, run, run_command, write};
    use quality_commands::commands::{Invocation, buildifier_check, buildifier_fix};
    use std::path::Path;
    use std::process::Command;

    const UNSORTED: &str = "load(\":a.bzl\", \"x\")\n\ntest_suite(\n    name = \"suite\",\n    tests = [\n        \":b_test\",\n        \":a_test\",\n    ],\n)\n";

    fn run_invocation(invocation: &Invocation, dir: &Path) -> Run {
        let (program, args) = invocation.argv.split_first().expect("program");
        run_command(
            Command::new(program)
                .args(args)
                .current_dir(dir.join(&invocation.cwd_rel)),
            Duration::from_secs(60),
        )
        .expect("run buildifier")
    }

    #[test]
    fn format_fixes_what_check_flags() {
        let buildifier = env_file("BUILDIFIER");
        let config = env_files("CONFIGS").into_iter().next().expect("config");
        let scratch = dx_test_scratch::scratch("dx-buildifier-parity-").expect("scratch");
        let dir = scratch.path().to_path_buf();
        write(&dir.join(".buildifier.json"), &read(&config));
        let build = dir.join("BUILD.bazel");
        write(&build, UNSORTED);
        let files = [build.as_path()];

        let flagged = run_invocation(&buildifier_check(&buildifier, &files, Some("")), &dir);
        assert!(
            flagged.stdout.contains("\"success\":false")
                && flagged.stdout.contains("\"formatted\":false"),
            "check must flag the unsorted list: {flagged:?}"
        );
        assert!(
            flagged.stdout.contains("\"category\":\"load\""),
            "check must flag the unused load: {flagged:?}"
        );
        let fixed = run_invocation(&buildifier_fix(&buildifier, &files, Some("")), &dir);
        assert!(fixed.status.success(), "fix failed: {fixed:?}");
        let clean = run_invocation(&buildifier_check(&buildifier, &files, Some("")), &dir);
        assert!(
            clean.stdout.contains("\"success\":true"),
            "check after fix: {clean:?}"
        );
        assert!(
            !read(&build).contains("load("),
            "fix must remove the unused load"
        );
        assert!(
            read(&build).find(":a_test") < read(&build).find(":b_test"),
            "entries were not sorted"
        );
    }

    #[test]
    fn configs_have_no_unexpected_warning() {
        let buildifier = env_file("BUILDIFIER");
        let scratch = dx_test_scratch::scratch("dx-buildifier-config-").expect("scratch");
        let build_path = scratch.path().join("BUILD.bazel");
        write(&build_path, "load(\"//a:b.bzl\", \"c\")\n");
        let build = path_text(&build_path);
        let configs = env_files("CONFIGS");
        assert!(!configs.is_empty(), "want configs");
        for config in configs {
            let flag = format!("-config={}", path_text(&config));
            let out = run(
                &buildifier,
                &[&flag, "-mode=check", "-lint=warn", &build],
                &[],
            )
            .expect("run buildifier");
            let text = out.combined();
            assert!(
                out.status.success() || !text.contains("unexpected warning"),
                "{}: {}",
                config.display(),
                text.chars().take(400).collect::<String>()
            );
        }
    }
}
