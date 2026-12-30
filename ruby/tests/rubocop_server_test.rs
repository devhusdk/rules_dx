#[cfg(test)]
mod tests {
    use dx_test_scratch::{KillOnDrop, TempDir};
    use dx_testing::{command_for, env_rlocation, run_command, write};
    use serde_json::json;
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    use std::path::Path;
    use std::process::{ChildStdin, ChildStdout, Command, Stdio};

    const PLAIN: &str = "AllCops:\n  NewCops: enable\n";
    const PERFORMANCE: &str = "plugins:\n  - rubocop-performance\nAllCops:\n  NewCops: enable\n";
    const SOURCES: [(&str, &str); 3] = [
        (
            "detect.rb",
            "# frozen_string_literal: true\n\nx = [1, 2].select { |a| a > 1 }.first\nputs x\n",
        ),
        ("clean.rb", "# frozen_string_literal: true\n\nputs 1\n"),
        ("quotes.rb", "# frozen_string_literal: true\n\nputs \"1\"\n"),
    ];

    fn workspace() -> TempDir {
        let root = TempDir::new().expect("scratch");
        for (file, text) in SOURCES
            .into_iter()
            .chain([("plain.yml", PLAIN), ("performance.yml", PERFORMANCE)])
        {
            write(&root.path().join(file), text);
        }
        root
    }

    fn arguments<'a>(config: &'a str, source: &'a str) -> [&'a str; 7] {
        [
            "--cache", "false", "--format", "json", "--config", config, source,
        ]
    }

    fn rubocop(root: &Path) -> Command {
        let mut command = command_for(&env_rlocation("SERVER"), &[]).expect("rubocop command");
        let _command = command.current_dir(root);
        command
    }

    fn fresh(root: &Path, argv: &[&str]) -> (i32, String) {
        writeln!(std::io::stderr(), "client fresh start").expect("trace");
        let run = run_command(rubocop(root).args(argv)).expect("run rubocop");
        writeln!(std::io::stderr(), "client fresh done").expect("trace");
        (run.status.code().expect("exit code"), run.stdout)
    }

    struct Server {
        _child: KillOnDrop,
        requests: ChildStdin,
        answers: BufReader<ChildStdout>,
    }

    impl Server {
        fn start(root: &Path) -> Self {
            let mut child = rubocop(root)
                .arg("--dx-serve")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("start the server");
            let requests = child.stdin.take().expect("stdin");
            let answers = BufReader::new(child.stdout.take().expect("stdout"));
            Self {
                _child: KillOnDrop::new(child),
                requests,
                answers,
            }
        }

        fn ask(&mut self, root: &Path, argv: &[&str]) -> Option<(i32, String)> {
            let request = json!({ "argv": argv, "cwd": root });
            writeln!(self.requests, "{request}").expect("send");
            let mut header = String::new();
            let _read = self.answers.read_line(&mut header).expect("header");
            writeln!(std::io::stderr(), "client header {header:?}").expect("trace");
            let fields: Vec<&str> = header.split_whitespace().collect();
            let ["ran", code, out, err] = fields.as_slice() else {
                assert_eq!(fields, ["spawn"]);
                return None;
            };
            let stdout = self.read(out);
            let _stderr = self.read(err);
            writeln!(std::io::stderr(), "client body read").expect("trace");
            Some((code.parse().expect("code"), stdout))
        }

        fn read(&mut self, length: &str) -> String {
            let mut bytes = vec![0; length.parse().expect("length")];
            self.answers.read_exact(&mut bytes).expect("body");
            String::from_utf8(bytes).expect("utf-8")
        }
    }

    #[test]
    fn one_server_answers_as_fresh_runs_do() {
        let root = workspace();
        for config in ["plain.yml", "performance.yml"] {
            let mut server = Server::start(root.path());
            for (source, _) in SOURCES {
                let argv = arguments(config, source);
                assert_eq!(
                    server.ask(root.path(), &argv),
                    Some(fresh(root.path(), &argv)),
                    "{argv:?}"
                );
            }
        }
    }

    #[test]
    fn a_server_leaves_a_config_with_other_plugins_to_a_fresh_run() {
        let root = workspace();
        for [first, second] in [
            ["plain.yml", "performance.yml"],
            ["performance.yml", "plain.yml"],
        ] {
            let mut server = Server::start(root.path());
            assert!(
                server
                    .ask(root.path(), &arguments(first, "detect.rb"))
                    .is_some()
            );
            assert_eq!(
                server.ask(root.path(), &arguments(second, "detect.rb")),
                None,
                "{first} then {second}"
            );
        }
    }
}
