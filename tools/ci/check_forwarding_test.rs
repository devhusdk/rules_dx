//! Options that workflow steps forward to `dx check` must satisfy every quality plan.

#[cfg(test)]
mod tests {
    use dx_plan::args::Command;
    use dx_plan::plan::quality::plan_build;
    use dx_plan::resolve::ResolvedScope;
    use dx_process::Scope;

    const QUALITY: [Command; 3] = [Command::Format, Command::Lint, Command::Typecheck];

    fn literal_options(tail: &str) -> Vec<String> {
        tail.split_whitespace()
            .take_while(|word| !matches!(*word, "&&" | "||" | "|" | ";" | "2>&1"))
            .map(|word| word.trim_matches('"').to_owned())
            .filter(|word| !word.is_empty() && !word.starts_with('$'))
            .collect()
    }

    fn forwarded() -> Vec<(String, String, Vec<String>)> {
        let mut found = Vec::new();
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            for (job, body) in ci_workflow::jobs_of(&document) {
                for step in ci_workflow::steps_of(body) {
                    for code in ci_workflow::step_code(step) {
                        for line in code.lines() {
                            let Some((head, tail)) = line.split_once(" check -- ") else {
                                continue;
                            };
                            if head.split_whitespace().any(|word| {
                                word == "dx" || word.ends_with("/dx") || word.ends_with(":dx")
                            }) {
                                found.push((path.clone(), job.to_owned(), literal_options(tail)));
                            }
                        }
                    }
                }
            }
        }
        found
    }

    #[test]
    fn forwarded_check_options_pass_quality_policy() {
        let forwarded = forwarded();
        assert!(
            !forwarded.is_empty(),
            "no workflow step forwards options to dx check"
        );
        let resolved = ResolvedScope {
            excluded: Vec::new(),
            kept: Vec::new(),
            scope: Scope::Repository,
            targets: Vec::new(),
        };
        for (path, job, options) in forwarded {
            for command in QUALITY {
                let planned = plan_build(command, &resolved, &options, "/tmp/bep.json", &[]);
                assert!(
                    planned.is_ok(),
                    "{path} job {job} forwards {options:?} to dx check, which {command:?} rejects: {:?}",
                    planned.err()
                );
            }
        }
    }

    #[test]
    fn literal_options_stop_at_shell_operators() {
        assert_eq!(
            literal_options("\"${options[@]}\" --remote_download_outputs=minimal && echo done"),
            ["--remote_download_outputs=minimal"]
        );
    }
}
