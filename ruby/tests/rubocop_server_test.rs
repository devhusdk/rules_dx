#[cfg(test)]
mod tests {
    use dx_test_scratch::TempDir;
    use dx_testing::serve::ToolServer;
    use dx_testing::{command_for, env_rlocation, run_command, write};
    use std::path::Path;
    use std::process::Command;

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
        let run = run_command(rubocop(root).args(argv)).expect("run rubocop");
        (run.status.code().expect("exit code"), run.stdout)
    }

    fn outcome(server: &mut ToolServer, root: &Path, argv: &[&str]) -> Option<(i32, String)> {
        server
            .ask(root, argv)
            .map(|answer| (answer.code, answer.stdout))
    }

    #[test]
    fn one_server_answers_as_fresh_runs_do() {
        let root = workspace();
        for config in ["plain.yml", "performance.yml"] {
            let mut server = ToolServer::start(&mut rubocop(root.path()));
            for (source, _) in SOURCES {
                let argv = arguments(config, source);
                assert_eq!(
                    outcome(&mut server, root.path(), &argv),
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
            let mut server = ToolServer::start(&mut rubocop(root.path()));
            assert!(
                server
                    .ask(root.path(), &arguments(first, "detect.rb"))
                    .is_some()
            );
            assert_eq!(
                outcome(&mut server, root.path(), &arguments(second, "detect.rb")),
                None,
                "{first} then {second}"
            );
        }
    }
}
