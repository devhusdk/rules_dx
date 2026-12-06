#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! Checks that the clippy shards lint every lint test exactly once.

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use std::process::{Command, Output};

    const FAKE_BUILD_TOOL: &str = "#!/bin/sh\ncase \"$*\" in\n  *lint_scope_bin*) echo QUERY ;;\n  *lint_shard_bin*) while [ \"$1\" != -- ]; do shift; done; shift; exec \"$SHARD_BIN\" \"$@\" ;;\n  query*) cat \"$LABELS\" ;;\nesac\n";

    const FAKE_DX: &str = "#!/bin/sh\nfor arg in \"$@\"; do\n  if [ \"$arg\" = -- ]; then break; fi\n  printf '%s\\n' \"$arg\"\ndone > \"$DX_RECORD\"\n";

    fn labels(size: u16) -> String {
        let lines: Vec<String> = (0..size)
            .map(|number| format!("//pkg{number}:lib_lint_test"))
            .collect();
        lines.join("\n")
    }

    fn executable(path: &Path, text: &str) {
        dx_testing::write(path, text);
        fs::set_permissions(path, Permissions::from_mode(0o755)).expect("make it executable");
    }

    fn run_shard(listing: &str, index: u16, count: u16) -> (Output, Vec<String>) {
        let dir = dx_test_scratch::scratch("clippy-shard").unwrap();
        let build_tool = dir.path().join("build_tool");
        let dx = dir.path().join("dx");
        let record = dir.path().join("record");
        let list = dir.path().join("labels");
        executable(&build_tool, FAKE_BUILD_TOOL);
        executable(&dx, FAKE_DX);
        dx_testing::write(&list, listing);
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_CLIPPY_SHARD_SCRIPT"))
            .arg(index.to_string())
            .arg(count.to_string())
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("RUNNER_TEMP", dir.path())
            .env("BAZEL_BIN", &build_tool)
            .env("DX_BIN", &dx)
            .env("LABELS", &list)
            .env("DX_RECORD", &record)
            .env("SHARD_BIN", dx_testing::env_file("DX_LINT_SHARD_BIN"))
            .output()
            .expect("run clippy_shard.sh");
        let targets = if record.exists() {
            dx_testing::read(&record)
                .lines()
                .skip(1)
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        };
        (done, targets)
    }

    #[test]
    fn the_shards_lint_every_lint_test_exactly_once() {
        let listing = labels(300);
        let mut linted = Vec::new();
        for index in 0..3 {
            let (done, targets) = run_shard(&listing, index, 3);
            assert!(
                done.status.success(),
                "{}",
                String::from_utf8_lossy(&done.stderr)
            );
            assert_ne!(targets, Vec::<String>::new(), "shard {index} lints nothing");
            linted.extend(targets);
        }
        linted.sort_unstable();
        let mut expected: Vec<String> = listing.lines().map(str::to_owned).collect();
        expected.sort_unstable();
        assert_eq!(linted, expected);
    }

    #[test]
    fn a_shard_without_lint_tests_succeeds_and_says_so() {
        let (done, targets) = run_shard("", 1, 3);
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        assert_eq!(targets, Vec::<String>::new());
        assert!(
            String::from_utf8_lossy(&done.stdout).contains("shard 1 of 3: 0 lint tests"),
            "{}",
            String::from_utf8_lossy(&done.stdout)
        );
    }
}
