#[cfg(test)]
mod tests {
    use core::fmt::Write as _;
    use dx_nested as nested;
    use dx_testing::env_file;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    const ACTIONS: usize = 32;

    const NONCE: &str = "contributor_remote_cache";

    const REMOTE_CACHE_RC: &str = "try-import %workspace%/.dx/local/remote_cache.bazelrc";

    const STAMP_BZL: &str = "def _impl(ctx):\n    out = ctx.actions.declare_file(ctx.label.name + \".txt\")\n    ctx.actions.run(executable = ctx.executable.tool, arguments = [out.path, ctx.attr.nonce], outputs = [out])\n    return [DefaultInfo(files = depset([out]))]\n\nstamp = rule(\n    implementation = _impl,\n    attrs = {\n        \"nonce\": attr.string(),\n        \"tool\": attr.label(default = \":stamp.sh\", executable = True, cfg = \"exec\", allow_single_file = True),\n    },\n)\n";

    const STAMP_SH: &str = "#!/bin/sh\nprintf '%s\\n' \"$2\" > \"$1\"\n";

    fn executable(path: &Path) {
        let mut permissions = fs::metadata(path).expect("stat").permissions();
        PermissionsExt::set_mode(&mut permissions, 0o755);
        fs::set_permissions(path, permissions).expect("chmod");
    }

    fn contributor_rc() -> String {
        let root = dx_testing::read(&env_file("DX_ROOT_BAZELRC"));
        let lines: Vec<&str> = root
            .lines()
            .filter(|line| {
                line.starts_with("common:bb ")
                    || line.starts_with("common:bb-ro ")
                    || *line == REMOTE_CACHE_RC
            })
            .collect();
        lines.iter().fold(String::new(), |mut acc, line| {
            acc.push_str(line);
            acc.push('\n');
            acc
        })
    }

    #[test]
    fn a_contributor_build_falls_back_when_the_cache_refuses_connections() {
        let case = nested::case("contributor_remote_cache");
        let nonce = NONCE;
        case.write(
            "MODULE.bazel",
            "module(name = \"contributor_remote_cache\")\n",
        );
        case.write(".bazelrc", &contributor_rc());
        case.write(".dx/local/remote_cache.bazelrc", "common --config=bb-ro\n");
        case.write(
            "tools/buildbuddy-credential-helper.sh",
            &dx_testing::read(&env_file("DX_BUILDBUDDY_HELPER_SH")),
        );
        executable(&case.join("tools/buildbuddy-credential-helper.sh"));
        case.write("stamp.bzl", STAMP_BZL);
        case.write("stamp.sh", STAMP_SH);
        executable(&case.join("stamp.sh"));
        let mut build =
            String::from("load(\":stamp.bzl\", \"stamp\")\n\nexports_files([\"stamp.sh\"])\n");
        for index in 0..ACTIONS {
            write!(
                build,
                "\nstamp(name = \"s{index}\", nonce = \"{nonce}-{index}\")\n"
            )
            .expect("write build");
        }
        case.write("BUILD.bazel", &build);

        let closed = dx_testing::closed_port_url();
        let authority = closed.trim_start_matches("http://");
        let remote = format!("--remote_cache=grpcs://{authority}");
        let run = case.bazel(&[
            "build",
            &remote,
            "--disk_cache=",
            "--color=no",
            "--curses=no",
            "//:all",
        ]);
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        assert!(
            !output.contains("Call not executed due to a high failure rate."),
            "a circuit breaker opened:\n{output}"
        );
        let stamps: Vec<String> = (0..ACTIONS)
            .map(|index| dx_testing::read(&case.join(format!("bazel-bin/s{index}.txt"))))
            .collect();
        drop(case);
        for (index, stamp) in stamps.iter().enumerate() {
            assert_eq!(stamp.trim(), format!("{nonce}-{index}"));
        }
    }
}
