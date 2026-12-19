#[cfg(test)]
mod tests {
    use core::time::Duration;
    use dx_testing::{Run, env_file, env_files, path_text, read, run, run_command, write};
    use quality_adapter::parsers::buildifier::parse_buildifier;
    use quality_commands::commands::{Invocation, buildifier_check, buildifier_fix};
    use quality_finding::ColumnEncoding;
    use quality_finding::common::{FileFinding, unformatted_at};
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

    fn findings(run: &Run, path: &str) -> Vec<FileFinding> {
        parse_buildifier(run.stdout.as_bytes(), run.stderr.as_bytes(), &[path])
            .unwrap_or_else(|error| panic!("buildifier output does not parse: {error:?}\n{run:?}"))
    }

    #[test]
    fn format_fixes_what_check_flags() {
        let buildifier = env_file("BUILDIFIER");
        let config = env_files("CONFIGS").into_iter().next().expect("config");
        let scratch = dx_test_scratch::tempdir("dx-buildifier-parity-");
        let dir = scratch.path().to_path_buf();
        write(&dir.join(".buildifier.json"), read(&config));
        let build = dir.join("BUILD.bazel");
        write(&build, UNSORTED);
        let files = [build.as_path()];

        let path = path_text(&build);
        let flagged = run_invocation(&buildifier_check(&buildifier, &files, Some("")), &dir);
        let found = findings(&flagged, &path);
        assert!(
            found.contains(&unformatted_at(
                "buildifier",
                &path,
                1,
                1,
                ColumnEncoding::Scalars
            )),
            "check must report the unsorted list as unformatted: {found:?}"
        );
        assert!(
            found.iter().any(|found| found.finding.rule_id == "load"),
            "check must flag the unused load: {found:?}"
        );
        let fixed = run_invocation(&buildifier_fix(&buildifier, &files, Some("")), &dir);
        assert!(fixed.status.success(), "fix failed: {fixed:?}");
        let clean = run_invocation(&buildifier_check(&buildifier, &files, Some("")), &dir);
        assert_eq!(
            findings(&clean, &path),
            [],
            "check still flags what fix was run on"
        );
    }

    #[test]
    fn configs_have_no_unexpected_warning() {
        let buildifier = env_file("BUILDIFIER");
        let scratch = dx_test_scratch::tempdir("dx-buildifier-config-");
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
