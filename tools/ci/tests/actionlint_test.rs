extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use core::slice;
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::io::Write as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};
    use std::thread;

    use dx_testing::runfiles_root;

    const CONFIG: &str = ".github/actionlint.yaml";

    const PROJECT_MARKER: &str = ".git";

    const WORKFLOWS: &str = ".github/workflows";

    const CALLERS: [&str; 2] = [
        "examples/consumer-ci/.github/workflows/ci.yml",
        "examples/docs-ci/.github/workflows/docs.yml",
    ];

    const PINNED_CALL: &str = "uses: devhusdk/rules_dx/.github/workflows/";

    const FIXTURE_DIR: &str = "tools/ci/actionlint_fixtures";

    const FIXTURE_WORKFLOWS: [&str; 2] = ["invalid.yml", "reusable.yml"];

    const ACTIONS: &str = ".github/actions";

    const ACTION_FILE: &str = "action.yml";

    const ACTION_SCHEMA: &str = "vendor.github-actions";

    const FIXTURE_ACTIONS: [&str; 1] = ["broken"];

    const SHELLCHECK_EXCLUDES: &str = "SC1091,SC2194,SC2050,SC2153,SC2154,SC2157,SC2043";

    const EXPECTED_ACTION_FINDINGS: [&str; 2] = [
        "$.runs.steps[0]: {'name': 'Missing shell', 'run': 'echo \"no shell\"'} is valid under each of",
        "$.runs.steps[1]: shellcheck reported issue in this script: SC2086:",
    ];

    const OVERSIZED_HEADER: &str =
        "on: push\njobs:\n  oversized:\n    runs-on: ubuntu-latest\n    steps:\n      - run: |\n";

    const OVERSIZED_SCRIPT_LINES: usize = 2048;

    const LARGEST_PIPE_BUFFER: usize = 64 * 1024;

    const EXPECTED_FIXTURE_FINDINGS: [&str; 5] = [
        "input \"runner\" is required by \"./.github/workflows/reusable.yml\" reusable workflow [workflow-call]",
        "input \"platform\" is not defined in \"./.github/workflows/reusable.yml\" reusable workflow",
        "could not read reusable workflow file for \"./.github/workflows/absent.yml\"",
        "got unexpected character",
        "shellcheck reported issue in this script: SC2086:",
    ];

    fn tool(variable: &str) -> PathBuf {
        let path = dx_testing::env_file(variable);
        assert!(
            path.is_file(),
            "{variable} names {} which is absent",
            path.display()
        );
        path
    }

    fn stage(files: &[(String, String)]) -> dx_test_scratch::TempDir {
        let staged = dx_test_scratch::tempdir("actionlint");
        let root = staged.path();
        fs::create_dir_all(root.join(PROJECT_MARKER)).expect("project marker");
        for entry in files {
            let (source, target) = (&entry.0, &entry.1);
            let path = root.join(target);
            fs::create_dir_all(path.parent().expect("staged parent")).expect("staged directory");
            let _unused = fs::copy(runfiles_root().join(source), &path).expect("staged workflow");
        }
        staged
    }

    fn lint(root: &Path, workflows: &[String]) -> Output {
        Command::new(tool("DX_ACTIONLINT"))
            .current_dir(root)
            .arg("-config-file")
            .arg(root.join(CONFIG))
            .arg("-shellcheck")
            .arg(tool("DX_SHELLCHECK"))
            .args(["-pyflakes=", "-no-color", "-oneline"])
            .args(workflows)
            .run_output()
            .expect("actionlint runs")
    }

    fn findings(run: &Output) -> Vec<String> {
        String::from_utf8_lossy(&run.stdout)
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn shipped() -> Vec<(String, String)> {
        let mut files = vec![(CONFIG.to_owned(), CONFIG.to_owned())];
        for workflow in dx_testing::workflow_files() {
            files.push((workflow.clone(), workflow));
        }
        for caller in CALLERS {
            files.push((caller.to_owned(), caller.to_owned()));
        }
        files
    }

    fn fixture() -> Vec<(String, String)> {
        let mut files = vec![(CONFIG.to_owned(), CONFIG.to_owned())];
        for name in FIXTURE_WORKFLOWS {
            files.push((
                format!("{FIXTURE_DIR}/{WORKFLOWS}/{name}"),
                format!("{WORKFLOWS}/{name}"),
            ));
        }
        files
    }

    fn workflows(files: &[(String, String)]) -> Vec<String> {
        files
            .iter()
            .map(|entry| {
                let target = &entry.1;
                target.clone()
            })
            .skip(1)
            .collect()
    }

    #[test]
    fn every_shipped_workflow_passes_actionlint() {
        let files = shipped();
        let targets = workflows(&files);
        let exported = dx_testing::workflow_files().len();
        assert_eq!(
            targets.len(),
            exported + CALLERS.len(),
            "the sweep must cover every exported workflow plus both consumer starters"
        );
        let staged = stage(&files);
        let root = staged.path();
        let run = lint(root, &targets);
        assert!(
            run.status.success(),
            "actionlint rejected {} workflows:\n{}",
            targets.len(),
            String::from_utf8_lossy(&run.stdout)
        );
    }

    fn starters() -> Vec<(String, String)> {
        let written = dx_adopt::plan_init_files("demo")
            .expect("dx init plans its files")
            .into_iter()
            .filter(|file| matches!(file.kind, dx_adopt::FileKind::CiPin(_)))
            .map(|file| (file.path, file.content));
        CALLERS
            .iter()
            .map(|caller| ((*caller).to_owned(), dx_testing::read_runfiles(caller)))
            .chain(written)
            .collect()
    }

    fn call_the_checkout(starter: &str) -> String {
        let (before, call) = starter
            .split_once(PINNED_CALL)
            .unwrap_or_else(|| panic!("no pinned call in:\n{starter}"));
        let (workflow, pinned) = call.split_once('@').expect("pinned workflow");
        let (_, after) = pinned.split_once('\n').expect("line after the call");
        format!("{before}uses: ./{WORKFLOWS}/{workflow}\n{after}")
    }

    #[test]
    fn every_starter_fits_the_reusable_workflow_it_calls() {
        let staged = stage(&shipped());
        let root = staged.path();
        let targets: Vec<String> = starters()
            .into_iter()
            .map(|(path, text)| {
                let target = format!("{WORKFLOWS}/starter-{}", path.replace('/', "-"));
                fs::write(root.join(&target), call_the_checkout(&text)).expect("staged starter");
                target
            })
            .collect();
        let run = lint(root, &targets);
        assert!(
            run.status.success(),
            "a starter does not fit the reusable workflow it calls:\n{}",
            String::from_utf8_lossy(&run.stdout)
        );
    }

    fn stage_written_workflows() -> (dx_test_scratch::TempDir, Vec<String>) {
        let staged = stage(&[]);
        let root = staged.path();
        fs::create_dir_all(root.join(WORKFLOWS)).expect("workflow directory");
        let written = dx_adopt::plan_init_files("demo")
            .expect("dx init plans its files")
            .into_iter()
            .filter(|file| Path::new(&file.path).starts_with(WORKFLOWS))
            .map(|file| (file.path, file.content));
        let examples = CALLERS.iter().map(|caller| {
            let name = caller.replace('/', "-");
            (
                format!("{WORKFLOWS}/{name}"),
                dx_testing::read_runfiles(caller),
            )
        });
        let targets = written
            .chain(examples)
            .map(|(path, text)| {
                fs::write(root.join(&path), text).expect("staged workflow");
                path
            })
            .collect();
        (staged, targets)
    }

    #[test]
    fn zizmor_reports_nothing_in_the_workflows_dx_writes() {
        let (staged, targets) = stage_written_workflows();
        let run = Command::new(tool("DX_ZIZMOR"))
            .current_dir(staged.path())
            .args(["--format", "json", "--offline", "--no-progress"])
            .args(["--no-config", "--persona", "pedantic", "--"])
            .args(&targets)
            .run_output()
            .expect("zizmor runs");
        let report: serde_json::Value =
            serde_json::from_slice(&run.stdout).unwrap_or_else(|error| {
                panic!(
                    "zizmor printed no JSON report ({error}):\n{}",
                    String::from_utf8_lossy(&run.stderr)
                )
            });
        let reported: Vec<(&str, &str)> = report
            .as_array()
            .expect("a list of findings")
            .iter()
            .map(|finding| {
                (
                    finding["ident"].as_str().expect("a rule"),
                    finding["locations"][0]["symbolic"]["key"]["Local"]["verbatim_path"]
                        .as_str()
                        .expect("a path"),
                )
            })
            .collect();
        assert_eq!(reported, []);
    }

    #[test]
    fn the_release_workflow_dx_writes_passes_every_secret_the_reusable_one_takes() {
        let (_, caller) = starters()
            .into_iter()
            .find(|(path, _)| path == ".github/workflows/release.yml")
            .expect("a release starter");
        let caller = ci_workflow::parse("release.yml", &caller).expect("the starter parses");
        let reusable = ci_workflow::document(".github/workflows/reusable-release.yml")
            .expect("the reusable workflow parses");
        let names = |secrets: &serde_json::Value| -> Vec<String> {
            let mut names: Vec<String> = secrets
                .as_object()
                .expect("secrets by name")
                .keys()
                .cloned()
                .collect();
            names.sort();
            names
        };
        assert_eq!(
            names(&caller["jobs"]["release"]["secrets"]),
            names(&reusable["on"]["workflow_call"]["secrets"])
        );
    }

    #[test]
    fn yamlfmt_leaves_the_yaml_files_dx_writes_as_they_are() {
        let (staged, mut targets) = stage_written_workflows();
        let gitlab = dx_adopt::plan_init_files_at(
            staged.path(),
            "demo",
            Some(dx_adopt::CiProvider::Gitlab),
            dx_adopt::scaffold::Deployments::Absent,
        )
        .expect("dx init plans its files")
        .into_iter()
        .find(|file| file.path == ".gitlab-ci.yml")
        .expect("dx init plans the GitLab pipeline");
        fs::write(staged.path().join(&gitlab.path), gitlab.content).expect("staged pipeline");
        targets.push(gitlab.path);
        let settings = dx_adopt::dependency_sets::PNPM_WORKSPACE;
        fs::write(staged.path().join(settings), dx_adopt::PNPM_SETTINGS).expect("staged settings");
        targets.push(settings.to_owned());
        let files: Vec<&Path> = targets.iter().map(Path::new).collect();
        let config = tool("DX_YAMLFMT_CONFIG");
        let check = quality_commands::commands::yamlfmt_check(
            &tool("DX_YAMLFMT"),
            &files,
            Some(&config),
            true,
        );
        let (program, args) = check.argv.split_first().expect("yamlfmt command");
        let run = Command::new(program)
            .current_dir(staged.path())
            .args(args)
            .run_output()
            .expect("yamlfmt runs");
        assert!(
            run.status.success(),
            "{}{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
    }

    #[test]
    fn the_invalid_fixture_reports_every_semantic_failure() {
        let files = fixture();
        let targets = workflows(&files);
        let staged = stage(&files);
        let root = staged.path();
        let run = lint(root, &targets);
        let reported = findings(&run);
        assert!(
            !run.status.success(),
            "actionlint passed the invalid fixture:\n{}",
            String::from_utf8_lossy(&run.stdout)
        );
        assert_eq!(
            reported.len(),
            EXPECTED_FIXTURE_FINDINGS.len(),
            "the invalid fixture must report exactly its own failures:\n{}",
            reported.join("\n")
        );
        for expected in EXPECTED_FIXTURE_FINDINGS {
            assert!(
                reported.iter().any(|line| line.contains(expected)),
                "the invalid fixture never reported {expected:?}:\n{}",
                reported.join("\n")
            );
        }
    }

    fn oversized_script() -> String {
        let mut lines: Vec<String> = (0..OVERSIZED_SCRIPT_LINES)
            .map(|line| {
                format!("          echo \"line {line} pads the script past every pipe buffer\"")
            })
            .collect();
        lines.push("          echo $HOME".to_owned());
        lines.join("\n")
    }

    #[test]
    fn a_run_script_larger_than_a_pipe_buffer_reaches_shellcheck() {
        let script = oversized_script();
        assert!(
            script.len() > LARGEST_PIPE_BUFFER,
            "the script must overrun the pipe buffer on every platform"
        );
        let staged = stage(&[(CONFIG.to_owned(), CONFIG.to_owned())]);
        let root = staged.path();
        let target = format!("{WORKFLOWS}/oversized.yml");
        fs::create_dir_all(root.join(WORKFLOWS)).expect("workflow directory");
        fs::write(root.join(&target), format!("{OVERSIZED_HEADER}{script}\n"))
            .expect("oversized workflow");
        let run = lint(root, &[target]);
        let reported = findings(&run);
        assert!(
            reported.len() == 1
                && reported
                    .iter()
                    .all(|only| only.contains("shellcheck reported issue in this script: SC2086:")),
            "shellcheck must report only the unquoted expansion at the end of the oversized script:\n{}",
            reported.join("\n")
        );
    }

    fn shipped_actions() -> Vec<(String, PathBuf)> {
        let actions: Vec<(String, PathBuf)> = dx_testing::env_rootpaths("DX_ACTIONS")
            .into_iter()
            .map(|rel| (rel.to_string(), rel.resolve()))
            .collect();
        assert!(!actions.is_empty(), "DX_ACTIONS names no action");
        for entry in &actions {
            let (name, path) = (&entry.0, &entry.1);
            let directory = name
                .strip_prefix(ACTIONS)
                .and_then(|rest| rest.strip_suffix(ACTION_FILE))
                .and_then(|rest| rest.strip_prefix('/'))
                .and_then(|rest| rest.strip_suffix('/'));
            assert!(
                directory.is_some_and(|dir| !dir.is_empty() && !dir.contains('/')),
                "{name} is not {ACTIONS}/<name>/{ACTION_FILE}"
            );
            assert!(
                path.is_file(),
                "{name} resolves to {} which is absent",
                path.display()
            );
        }
        actions
    }

    fn fixture_actions() -> Vec<(String, PathBuf)> {
        FIXTURE_ACTIONS
            .iter()
            .map(|name| {
                let relative = format!("{ACTIONS}/{name}/{ACTION_FILE}");
                let path = runfiles_root().join(FIXTURE_DIR).join(&relative);
                (relative, path)
            })
            .collect()
    }

    fn schema_path_depth(path: &serde_json::Value) -> usize {
        path.as_str()
            .unwrap_or_default()
            .matches(['.', '['])
            .count()
    }

    fn schema_findings(actions: &[(String, PathBuf)]) -> Vec<String> {
        let names: BTreeMap<String, &str> = actions
            .iter()
            .map(|entry| {
                let (name, path) = (&entry.0, &entry.1);
                (dx_testing::path_text(path), name.as_str())
            })
            .collect();
        let run = Command::new(tool("DX_CHECK_JSONSCHEMA"))
            .args(["--builtin-schema", ACTION_SCHEMA])
            .args(["--output-format", "json", "--verbose", "--color", "never"])
            .args(actions.iter().map(|entry| &entry.1))
            .run_output()
            .expect("check-jsonschema runs");
        let report: serde_json::Value =
            serde_json::from_slice(&run.stdout).unwrap_or_else(|error| {
                panic!(
                    "check-jsonschema printed no JSON report ({error}):\n{}{}",
                    String::from_utf8_lossy(&run.stdout),
                    String::from_utf8_lossy(&run.stderr)
                )
            });
        let name_of = |error: &serde_json::Value| {
            let filename = error["filename"].as_str().unwrap_or_default();
            names.get(filename).copied().unwrap_or(filename).to_owned()
        };
        let mut found = Vec::new();
        for error in report["parse_errors"].as_array().into_iter().flatten() {
            found.push(format!(
                "{}: {}",
                name_of(error),
                error["message"].as_str().unwrap_or_default()
            ));
        }
        for error in report["errors"].as_array().into_iter().flatten() {
            let candidates = error["sub_errors"]
                .as_array()
                .map_or_else(|| slice::from_ref(error), Vec::as_slice);
            let deepest = candidates
                .iter()
                .map(|cause| schema_path_depth(&cause["path"]))
                .max()
                .unwrap_or_default();
            let causes: Vec<String> = candidates
                .iter()
                .filter(|cause| schema_path_depth(&cause["path"]) == deepest)
                .map(|cause| {
                    format!(
                        "{}: {}",
                        cause["path"].as_str().unwrap_or_default(),
                        cause["message"].as_str().unwrap_or_default()
                    )
                })
                .collect();
            found.push(format!("{}: {}", name_of(error), causes.join("; ")));
        }
        assert_eq!(
            run.status.success(),
            found.is_empty(),
            "check-jsonschema exit status disagrees with its report:\n{}{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        found
    }

    fn without_expressions(script: &str) -> String {
        let mut sanitized = String::with_capacity(script.len());
        let mut rest = script;
        while let Some((before, after)) = rest.split_once("${{") {
            let Some((inside, tail)) = after.split_once("}}") else {
                break;
            };
            sanitized.push_str(before);
            sanitized.push_str(
                &"_".repeat(
                    "${{"
                        .len()
                        .saturating_add(inside.len())
                        .saturating_add("}}".len()),
                ),
            );
            rest = tail;
        }
        sanitized.push_str(rest);
        sanitized
    }

    fn shellcheck_dialect(shell: &str) -> Option<&'static str> {
        match shell.split_once(' ').map_or(shell, |(program, _)| program) {
            "bash" => Some("bash"),
            "sh" => Some("sh"),
            _ => None,
        }
    }

    fn shellcheck(dialect: &str, script: &str) -> Vec<serde_json::Value> {
        let setup = if dialect == "bash" {
            "set -eo pipefail"
        } else {
            "set -e"
        };
        let input = format!("{setup}\n{}\n", without_expressions(script));
        let mut child = Command::new(tool("DX_SHELLCHECK"))
            .args(["--norc", "-f", "json", "-x", "--shell", dialect])
            .args(["-e", SHELLCHECK_EXCLUDES, "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("shellcheck starts");
        let mut stdin = child.stdin.take().expect("shellcheck stdin");
        let writer = thread::spawn(move || stdin.write_all(input.as_bytes()));
        let run = child.wait_with_output().expect("shellcheck runs");
        writer
            .join()
            .expect("stdin writer finishes")
            .expect("script reaches shellcheck");
        serde_json::from_slice(&run.stdout).unwrap_or_else(|error| {
            panic!(
                "shellcheck printed no JSON report ({error}):\n{}{}",
                String::from_utf8_lossy(&run.stdout),
                String::from_utf8_lossy(&run.stderr)
            )
        })
    }

    fn script_findings(actions: &[(String, PathBuf)]) -> Vec<String> {
        let mut found = Vec::new();
        for entry in actions {
            let (name, path) = (&entry.0, &entry.1);
            let text = fs::read_to_string(path).expect("action metadata reads");
            let Ok(action) = ci_workflow::parse(name, &text) else {
                continue;
            };
            if action["runs"]["using"].as_str() != Some("composite") {
                continue;
            }
            let steps = action["runs"]["steps"].as_array().into_iter().flatten();
            for (index, step) in steps.enumerate() {
                let Some(script) = step["run"].as_str() else {
                    continue;
                };
                let shell = step["shell"].as_str().unwrap_or("bash");
                let Some(dialect) = shellcheck_dialect(shell) else {
                    continue;
                };
                for issue in shellcheck(dialect, script) {
                    found.push(format!(
                    "{name}: $.runs.steps[{index}]: shellcheck reported issue in this script: SC{}:{}:{}:{}: {}",
                    issue["code"],
                    issue["level"].as_str().unwrap_or_default(),
                    issue["line"].as_u64().unwrap_or_default().saturating_sub(1),
                    issue["column"],
                    issue["message"].as_str().unwrap_or_default().trim_end_matches('.')
                ));
                }
            }
        }
        found
    }

    fn action_findings(actions: &[(String, PathBuf)]) -> Vec<String> {
        let mut found = schema_findings(actions);
        found.extend(script_findings(actions));
        found
    }

    #[test]
    fn every_shipped_action_passes_the_schema_and_shellcheck() {
        let actions = shipped_actions();
        let found = action_findings(&actions);
        assert!(
            found.is_empty(),
            "{} of {} actions have findings:\n{}",
            found.len(),
            actions.len(),
            found.join("\n")
        );
    }

    #[test]
    fn the_broken_action_fixture_reports_every_failure() {
        let found = action_findings(&fixture_actions());
        assert_eq!(
            found.len(),
            EXPECTED_ACTION_FINDINGS.len(),
            "the broken action must report exactly its own failures:\n{}",
            found.join("\n")
        );
        for expected in EXPECTED_ACTION_FINDINGS {
            assert!(
                found.iter().any(|line| line.contains(expected)),
                "the broken action never reported {expected:?}:\n{}",
                found.join("\n")
            );
        }
    }
}
