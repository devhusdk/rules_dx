#[cfg(test)]
mod tests {
    use core::fmt::Write as _;
    use dx_nested_core as nested;
    use dx_testing::env_file;
    use dx_testing::http::FakeCache;

    const ACTIONS: usize = 32;

    const REMOTE_CACHE_RC: &str = "try-import %workspace%/.cache/dx/remote_cache.bazelrc";

    const CREDENTIAL_HELPER: &str = "--credential_helper=remote.buildbuddy.io=";

    const HELPER: &str = if cfg!(windows) {
        "tools/buildbuddy-credential-helper.bat"
    } else {
        "tools/buildbuddy-credential-helper.sh"
    };

    const STAMP: (&str, &str) = if cfg!(windows) {
        (
            "stamp.bat",
            "@echo off\r\nset \"out=%~1\"\r\n>\"%out:/=\\%\" echo %~2\r\n",
        )
    } else {
        ("stamp.sh", "#!/bin/sh\nprintf '%s\\n' \"$2\" > \"$1\"\n")
    };

    fn stamp_bzl(tool: &str) -> String {
        format!(
            "def _impl(ctx):\n    out = ctx.actions.declare_file(ctx.label.name + \".txt\")\n    ctx.actions.run(executable = ctx.executable.tool, arguments = [out.path, ctx.attr.nonce], outputs = [out])\n    return [DefaultInfo(files = depset([out]))]\n\nstamp = rule(\n    implementation = _impl,\n    attrs = {{\n        \"nonce\": attr.string(),\n        \"tool\": attr.label(default = \":{tool}\", executable = True, cfg = \"exec\", allow_single_file = True),\n    }},\n)\n"
        )
    }

    fn contributor_rc() -> String {
        let root = dx_testing::read(&env_file("DX_ROOT_BAZELRC"));
        let lines: Vec<&str> = root
            .lines()
            .filter(|line| {
                line.starts_with("common:bb ")
                    || line.starts_with("common:bb-ro ")
                    || line
                        .split_once(' ')
                        .is_some_and(|(_, flag)| flag.starts_with(CREDENTIAL_HELPER))
                    || *line == REMOTE_CACHE_RC
            })
            .collect();
        lines.iter().fold(
            String::from("common --enable_platform_specific_config\n"),
            |mut acc, line| {
                acc.push_str(line);
                acc.push('\n');
                acc
            },
        )
    }

    fn contributor_case(name: &str, actions: usize) -> nested::Case {
        let case = nested::case(name);
        case.write("MODULE.bazel", &format!("module(name = \"{name}\")\n"));
        case.write(".bazelrc", &contributor_rc());
        case.write(".cache/dx/remote_cache.bazelrc", "common --config=bb-ro\n");
        case.write(HELPER, &dx_testing::read_runfiles(HELPER));
        dx_os_sys_core::fs::set_executable(&case.join(HELPER)).expect("chmod");
        let (stamp_tool, stamp_script) = STAMP;
        case.write("stamp.bzl", &stamp_bzl(stamp_tool));
        case.write(stamp_tool, stamp_script);
        dx_os_sys_core::fs::set_executable(&case.join(stamp_tool)).expect("chmod");
        let mut build =
            format!("load(\":stamp.bzl\", \"stamp\")\n\nexports_files([\"{stamp_tool}\"])\n");
        for index in 0..actions {
            write!(
                build,
                "\nstamp(name = \"s{index}\", nonce = \"{name}-{index}\")\n"
            )
            .expect("write build");
        }
        case.write("BUILD.bazel", &build);
        case
    }

    #[test]
    fn a_contributor_build_reads_the_cache_and_does_not_write_it() {
        let cache = FakeCache::start().expect("start the cache");
        let case = contributor_case("contributor_read_only", 1);
        let remote = format!("--remote_cache={}", cache.url());
        let build = |flags: [&str; 2]| {
            let clean = case.bazel(&["clean"]);
            assert!(clean.status.success(), "{}", clean.combined());
            let args = [
                &["build"],
                flags.as_slice(),
                &[&remote, "--disk_cache=", "--remote_downloader=", "//:s0"],
            ]
            .concat();
            let run = case.bazel(&args);
            let output = run.combined();
            assert!(run.status.success(), "{output}");
            let requests = cache.take_requests();
            assert!(!requests.is_empty(), "{output}");
            let writes = requests.iter().any(|request| request.method == "PUT");
            (output.contains("1 remote cache hit"), writes)
        };
        let read_only = ["--remote_upload_local_results", "--config=bb-ro"];
        let seeding = ["--config=bb-ro", "--remote_upload_local_results"];
        assert_eq!(build(read_only), (false, false), "an empty cache");
        assert_eq!(build(seeding), (false, true), "the seeding build");
        assert_eq!(build(read_only), (true, false), "a filled cache");
    }

    #[test]
    fn a_contributor_build_falls_back_when_the_cache_refuses_connections() {
        let name = "contributor_remote_cache";
        let case = contributor_case(name, ACTIONS);
        let closed = dx_testing::closed_port_url();
        let authority = closed.trim_start_matches("http://");
        let remote = format!("--remote_cache=grpcs://{authority}");
        let run = case.bazel(&[
            "build",
            &remote,
            "--disk_cache=",
            "--remote_downloader=",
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
            assert_eq!(stamp.trim(), format!("{name}-{index}"));
        }
    }
}
