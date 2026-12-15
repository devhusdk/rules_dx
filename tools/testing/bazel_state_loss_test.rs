#[cfg(test)]
mod tests {
    use dx_nested as nested;
    use serde_json::Value;

    const RULE: &str = "bazel_server_restarted";

    const STARTUP: &str = "--host_jvm_args=-Ddx.state_loss=1";

    const IDLE: &str = "--max_idle_secs=60";

    /// Shuts down the Bazel server at the case's output base when the test ends, panics included.
    struct Shutdown<'a>(&'a nested::Case);

    impl Drop for Shutdown<'_> {
        fn drop(&mut self) {
            let mut command = self.0.command(&self.0.wrapper(), &[]);
            let _configured = command.current_dir(self.0.root()).arg("shutdown");
            drop(dx_testing::CommandExt::run_output(&mut command));
        }
    }

    fn build(case: &nested::Case, envs: &[(&str, &str)]) -> (i32, Vec<Value>, String) {
        let mut command = case.command(&case.wrapper(), &[]);
        let _configured = command
            .current_dir(case.root())
            .args([STARTUP, IDLE, "info", "release"]);
        let plain = nested::capture(command, "nested bazel");
        assert!(plain.status.success(), "{}", plain.combined());
        let root = case.root().display().to_string();
        let run = case.run(
            &dx_testing::dx_binary(),
            &["build", "--workspace", &root, "--output=json", "//:a"],
            envs,
        );
        let events = run
            .stdout
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        (run.status.code().unwrap_or(-1), events, run.combined())
    }

    fn restart(events: &[Value]) -> Option<&Value> {
        events
            .iter()
            .find(|event| event["event"] == "diagnostic" && event["rule"] == RULE)
    }

    fn finished(events: &[Value]) -> &Value {
        events
            .iter()
            .rev()
            .find(|event| {
                event["event"] == "command_finished" && event.get("correlation").is_none()
            })
            .expect("command_finished")
    }

    #[test]
    fn dx_reports_a_server_restart_and_fails_it_when_dx_caused_it() {
        let case = nested::case("state_loss");
        let _shutdown = Shutdown(&case);
        case.write("MODULE.bazel", "module(name = \"state_loss\")\n");
        case.write(
            "BUILD.bazel",
            "filegroup(name = \"a\", srcs = [\"a.txt\"])\n",
        );
        case.write("a.txt", "a\n");
        case.write(
            ".bazelrc",
            "build:dx_build_dev --compilation_mode=fastbuild\n",
        );
        let root = case.root().display().to_string();

        let (code, events, output) = build(&case, &[]);
        assert_eq!(code, 0, "{output}");
        let finding = restart(&events).unwrap_or_else(|| panic!("no {RULE} finding:\n{output}"));
        assert_eq!(finding["severity"], "error", "{output}");
        let message = finding["message"].as_str().expect("message");
        assert!(message.starts_with("`bazel "), "{message}");
        assert!(message.contains("only in old server: "), "{message}");
        assert!(message.contains("-Ddx.state_loss=1"), "{message}");
        assert!(output.contains(&format!("dx: error: {RULE}: ")), "{output}");
        assert_eq!(finished(&events)["exit_code"], 0, "{output}");

        let shim = [
            ("DX_SHIM", "1"),
            ("BUILD_WORKSPACE_DIRECTORY", root.as_str()),
        ];
        let (shim_code, shim_events, shim_output) = build(&case, &shim);
        assert_eq!(shim_code, 1, "{shim_output}");
        assert!(restart(&shim_events).is_some(), "{shim_output}");
        assert_eq!(finished(&shim_events)["exit_code"], 1, "{shim_output}");
        assert_eq!(finished(&shim_events)["status"], "failed", "{shim_output}");
    }
}
