#[cfg(test)]
mod tests {
    use dx_plan::args::Command;
    use dx_plan::plan::quality::plan_build;
    use dx_plan::resolve::ResolvedScope;
    use dx_process::Scope;
    use dx_testing::read_runfiles;
    use std::path::Path;

    const QUALITY: [Command; 3] = [Command::Format, Command::Lint, Command::Typecheck];

    fn words(tail: &str) -> impl Iterator<Item = &str> {
        tail.split_whitespace()
            .take_while(|word| !matches!(*word, "&&" | "||" | "|" | ";" | "2>&1" | "<" | ">"))
    }

    fn literal_options(tail: &str) -> Vec<String> {
        words(tail)
            .map(|word| word.trim_matches('"').to_owned())
            .filter(|word| !word.is_empty() && !word.starts_with('$'))
            .collect()
    }

    fn is_dx(word: &str) -> bool {
        let word = word.trim_matches('"');
        word == "dx" || word == "${dx}" || word.ends_with("/dx") || word.ends_with(":dx")
    }

    fn arrays(code: &str) -> Vec<(String, Vec<String>)> {
        code.lines()
            .filter_map(|line| {
                let (name, value) = line.trim().strip_prefix("read -ra ")?.split_once(" <<< ")?;
                Some((name.to_owned(), literal_options(value)))
            })
            .collect()
    }

    fn check_options(code: &str) -> Vec<Vec<String>> {
        let arrays = arrays(code);
        let mut found = Vec::new();
        for line in code.lines() {
            let Some((head, tail)) = line.split_once(" -- ") else {
                continue;
            };
            let command: Vec<&str> = head.split_whitespace().collect();
            if !command
                .windows(2)
                .any(|pair| matches!(pair, [dx, "check"] if is_dx(dx)))
            {
                continue;
            }
            let mut options = Vec::new();
            for word in words(tail) {
                let expanded = arrays
                    .iter()
                    .find(|array| word.trim_matches('"') == format!("${{{}[@]}}", array.0));
                match expanded {
                    Some(array) => options.extend(array.1.iter().cloned()),
                    None => options.extend(literal_options(word)),
                }
            }
            found.push(options);
        }
        found
    }

    fn forwarded() -> Vec<(String, String, Vec<String>)> {
        let mut found = Vec::new();
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            for (job, body) in ci_workflow::jobs_of(&document) {
                for step in ci_workflow::steps_of(body) {
                    for code in ci_workflow::step_code(step) {
                        let mut sources = vec![(path.clone(), code.to_owned())];
                        for line in code.lines() {
                            if let Some(script) = line.split_whitespace().next().filter(|word| {
                                word.starts_with("tools/")
                                    && Path::new(word)
                                        .extension()
                                        .is_some_and(|ext| ext.eq_ignore_ascii_case("sh"))
                            }) {
                                sources.push((script.to_owned(), read_runfiles(script)));
                            }
                        }
                        for (source, text) in sources {
                            for options in check_options(&text) {
                                found.push((source.clone(), job.to_owned(), options));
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
        assert_eq!(
            check_options(
                "read -ra build <<< \"--keep_going ${BB_ARGS-}\"\nexec \"${dx}\" check -- \"${build[@]}\" --nobuild < /dev/null"
            ),
            [["--keep_going", "--nobuild"]]
        );
    }
}
