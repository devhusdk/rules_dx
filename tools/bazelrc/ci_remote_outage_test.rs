//! Crate root.

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use core::fmt::Write as _;
    use dx_nested as nested;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process;
    use std::thread;
    use std::time::SystemTime;
    use std::time::UNIX_EPOCH;

    const ACTIONS: usize = 32;

    const CHAIN: usize = 6;

    const CHAIN_BZL: &str = "def _impl(rctx):\n    previous = rctx.read(rctx.attr.previous) if rctx.attr.previous else \"\"\n    rctx.file(\"value.txt\", previous + rctx.attr.value + \"\\n\")\n    rctx.file(\"BUILD.bazel\", \"exports_files([\\\"value.txt\\\"])\\n\")\n    return rctx.repo_metadata(reproducible = True)\n\nchain = repository_rule(\n    implementation = _impl,\n    attrs = {\n        \"previous\": attr.label(),\n        \"value\": attr.string(),\n    },\n)\n";

    const STAMP_BZL: &str = "def _impl(ctx):\n    out = ctx.actions.declare_file(ctx.label.name + \".txt\")\n    ctx.actions.run(executable = ctx.executable.tool, arguments = [out.path, ctx.attr.nonce], outputs = [out])\n    return [DefaultInfo(files = depset([out]))]\n\nstamp = rule(\n    implementation = _impl,\n    attrs = {\n        \"nonce\": attr.string(),\n        \"tool\": attr.label(default = \":stamp.sh\", executable = True, cfg = \"exec\", allow_single_file = True),\n    },\n)\n";

    const STAMP_SH: &str = "#!/bin/sh\nprintf '%s\\n' \"$2\" > \"$1\"\n";

    fn refusing_endpoint() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("local addr").port();
        drop(thread::spawn(move || {
            for stream in listener.incoming() {
                drop(stream);
            }
        }));
        port
    }

    #[test]
    fn a_failing_remote_cache_falls_back_to_local_builds_without_a_circuit_breaker() {
        let case = nested::case("ci_remote_outage");
        let nonce = format!(
            "{}-{}",
            process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        );
        let mut module = String::from(
            "module(name = \"ci_remote_outage\")\n\nchain = use_repo_rule(\"//:chain.bzl\", \"chain\")\n",
        );
        // Each repository reads the previous one, so the remote cache lookups run one after another.
        for index in 0..CHAIN {
            let previous = if index == 0 {
                String::new()
            } else {
                format!(", previous = \"@c{}//:value.txt\"", index - 1)
            };
            writeln!(
                module,
                "chain(name = \"c{index}\", value = \"{nonce}-c{index}\"{previous})"
            )
            .expect("write module");
        }
        case.write("MODULE.bazel", &module);
        let preset: String = dx_preset::render("rules_dx")
            .lines()
            .filter(|line| !line.contains('@'))
            .fold(String::new(), |mut acc, line| {
                acc.push_str(line);
                acc.push('\n');
                acc
            });
        case.write("preset.bazelrc", &preset);
        case.write(
            ".bazelrc",
            "import %workspace%/preset.bazelrc\nstartup --experimental_remote_repo_contents_cache\n",
        );
        case.write("chain.bzl", CHAIN_BZL);
        case.write("stamp.bzl", STAMP_BZL);
        case.write("stamp.sh", STAMP_SH);
        let script = case.join("stamp.sh");
        let mut permissions = fs::metadata(&script).expect("stat stamp.sh").permissions();
        PermissionsExt::set_mode(&mut permissions, 0o755);
        fs::set_permissions(&script, permissions).expect("chmod stamp.sh");
        let mut build = format!(
            "load(\":stamp.bzl\", \"stamp\")\n\nexports_files([\"stamp.sh\"])\n\nfilegroup(name = \"chain\", srcs = [\"@c{}//:value.txt\"])\n",
            CHAIN - 1
        );
        for index in 0..ACTIONS {
            write!(
                build,
                "\nstamp(name = \"s{index}\", nonce = \"{nonce}-{index}\")\n"
            )
            .expect("write build");
        }
        case.write("BUILD.bazel", &build);

        let port = refusing_endpoint();
        let remote = format!("--remote_cache=grpcs://127.0.0.1:{port}");
        let run = case.bazel(&[
            "build",
            "--config=ci",
            "--lockfile_mode=update",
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
            .map(|index| dx_testing::read_text(&case.join(format!("bazel-bin/s{index}.txt"))))
            .collect();
        drop(case);
        for (index, stamp) in stamps.iter().enumerate() {
            assert_eq!(stamp.trim(), format!("{nonce}-{index}"));
        }
    }
}
