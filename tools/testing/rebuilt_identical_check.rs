use dx_testing_action_replay::{
    Outputs, Surroundings, different, keep_pair, list, replay, run_each, same_output, short_base,
    staged_outputs, text,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const MANIFEST_ENV: &str = "DX_REBUILT_IDENTICAL_MANIFEST";

const OUTPUTS_ENV: &str = "TEST_UNDECLARED_OUTPUTS_DIR";

fn without_configuration(path: &str) -> &str {
    path.strip_prefix("bazel-out/")
        .and_then(|rest| rest.splitn(3, '/').nth(2))
        .unwrap_or(path)
}

fn named(outputs: Outputs) -> Outputs {
    outputs
        .into_iter()
        .map(|(path, bytes)| (without_configuration(&path).to_owned(), bytes))
        .collect::<BTreeMap<_, _>>()
}

struct Comparison<'run> {
    writer: &'run str,
    sides: [&'run str; 2],
    kept: Option<&'run Path>,
}

impl Comparison<'_> {
    fn problem(&self, path: &str, outputs: &[Outputs; 2]) -> String {
        let [first, second] = self.sides;
        let writer = self.writer;
        match outputs.each_ref().map(|files| files.get(path)) {
            [Some(left), Some(right)] => {
                let offset = left.iter().zip(right).take_while(|(a, b)| a == b).count();
                let sizes = format!("{} and {} bytes", left.len(), right.len());
                format!(
                    "differs from byte {offset}: {path} ({sizes}) in the {first} and the {second} of {writer}"
                )
            }
            [Some(_), None] => format!("only in the {first} of {writer}: {path}"),
            _ => format!("only in the {second} of {writer}: {path}"),
        }
    }

    fn problems(
        &self,
        outputs: &[Outputs; 2],
        same: fn(&[u8], &[u8]) -> bool,
    ) -> Result<Vec<String>, String> {
        different(outputs, same)
            .into_iter()
            .map(|path| {
                if let Some(dir) = self.kept {
                    keep_pair(&dir.join(path), path, self.sides, outputs)?;
                }
                Ok(self.problem(path, outputs))
            })
            .collect()
    }
}

fn check(
    build: &Value,
    manifest: &Value,
    root: &Path,
    kept: Option<&Path>,
) -> Result<Vec<String>, String> {
    let writer = format!("{} {}", text(&build["label"]), text(&build["mnemonic"]));
    let failed = |err: String| format!("{writer}: {err}");
    let outputs_of = |side: &str| {
        staged_outputs(&build[side], manifest)
            .map(named)
            .map_err(failed)
    };
    let builds = [outputs_of("first")?, outputs_of("second")?];
    let comparison = |sides| Comparison {
        writer: &writer,
        sides,
        kept,
    };
    let mut problems = comparison(["first build", "second build"])
        .problems(&builds, |left, right| left == right)?;
    let action = &build["action"];
    if !action.is_null() {
        let replayed = replay(action, manifest, root, &Surroundings::OtherHost).map_err(failed)?;
        let [first, _] = builds;
        problems.extend(
            comparison(["build", "replay"]).problems(&[first, named(replayed)], same_output)?,
        );
    }
    Ok(problems)
}

fn check_all(manifest: &Value, scratch: &Path, kept: Option<&Path>) -> Result<Vec<String>, String> {
    let builds = list(&manifest["builds"]);
    let mut problems: Vec<String> = list(&manifest["problems"]).iter().map(text).collect();
    if builds.is_empty() && problems.is_empty() {
        return Err("the manifest compares nothing".to_owned());
    }
    let base = short_base(scratch, 0)?;
    let checked = run_each(builds.len(), |job| {
        builds.get(job).map_or_else(
            || Ok(Vec::new()),
            |build| check(build, manifest, &base.path().join(job.to_string()), kept),
        )
    });
    for found in checked {
        match found {
            Ok(found) => problems.extend(found),
            Err(error) => problems.push(error),
        }
    }
    Ok(problems)
}

fn verdict(pending: &str, problems: Vec<String>) -> Result<Vec<String>, Vec<String>> {
    match (pending.is_empty(), problems.is_empty()) {
        (true, false) => Err(problems),
        (false, true) => Err(vec![format!(
            "both builds are identical: remove the pending line that names {pending}"
        )]),
        _ => Ok(problems),
    }
}

fn run() -> Result<Vec<String>, Vec<String>> {
    let (pending, problems) = checked().map_err(|error| vec![error])?;
    verdict(&pending, problems)
}

fn checked() -> Result<(String, Vec<String>), String> {
    let key = env::var(MANIFEST_ENV).map_err(|err| format!("{MANIFEST_ENV}: {err}"))?;
    let path = dx_testing::rlocation(&key).map_err(|err| err.to_string())?;
    let failed = |err: &dyn std::fmt::Display| format!("{}: {err}", path.display());
    let bytes = fs::read(&path).map_err(|err| failed(&err))?;
    let manifest: Value = serde_json::from_slice(&bytes).map_err(|err| failed(&err))?;
    let kept = env::var_os(OUTPUTS_ENV).map(PathBuf::from);
    let scratch = dx_test_scratch::tempdir("rebuilt");
    let problems = check_all(&manifest, scratch.path(), kept.as_deref())?;
    Ok((text(&manifest["pending"]), problems))
}

fn main() -> ExitCode {
    let (code, lines) = match run() {
        Ok(expected) => (ExitCode::SUCCESS, expected),
        Err(problems) => (ExitCode::FAILURE, problems),
    };
    for line in lines {
        drop(writeln!(io::stderr(), "rebuilt_identical_check: {line}"));
    }
    code
}

#[cfg(test)]
mod tests {
    use super::{check_all, named, verdict};
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing_action_replay::Outputs;
    use serde_json::{Value, json};

    const FIRST: &str = "bazel-out/k8-fastbuild/bin/pkg/out";
    const SECOND: &str = "bazel-out/k8-fastbuild-ST-1/bin/pkg/out";

    fn problems(scratch: &TempDir, manifest: &mut Value) -> Result<Vec<String>, String> {
        manifest["staged"] = json!(scratch.path());
        let kept = scratch.path().join("kept");
        check_all(manifest, &scratch.path().join("runs"), Some(&kept))
    }

    fn two_builds(first: &[(&str, &str)], second: &[(&str, &str)]) -> (TempDir, Vec<String>) {
        let scratch = tempdir("rebuilt-check");
        for (root, files) in [(FIRST, first), (SECOND, second)] {
            for (name, bytes) in files {
                write_file(scratch.path(), &format!("{root}/{name}"), bytes);
            }
        }
        let build = json!({
            "label": "//pkg:it",
            "mnemonic": "Make",
            "first": {"outputs": [[FIRST, true]]},
            "second": {"outputs": [[SECOND, true]]},
        });
        let found = problems(&scratch, &mut json!({"builds": [build]})).unwrap();
        (scratch, found)
    }

    #[test]
    fn equal_builds_have_no_problems() {
        let files = [("a.txt", "a"), ("sub/b.txt", "b")];
        assert_eq!(two_builds(&files, &files).1, Vec::<String>::new());
    }

    #[test]
    fn every_problem_names_its_file_and_action_and_keeps_both_files() {
        let (scratch, found) = two_builds(
            &[("a.txt", "same"), ("sub/b.txt", "one 1"), ("old", "")],
            &[("a.txt", "same"), ("sub/b.txt", "one 2"), ("new", "")],
        );
        assert_eq!(
            found,
            [
                "only in the second build of //pkg:it Make: pkg/out/new",
                "only in the first build of //pkg:it Make: pkg/out/old",
                "differs from byte 4: pkg/out/sub/b.txt (5 and 5 bytes) in the first build and the second build of //pkg:it Make",
            ]
        );
        let kept = scratch.path().join("kept/pkg/out/sub/b.txt");
        assert_eq!(
            ["first build/b.txt", "second build/b.txt"]
                .map(|name| dx_testing::read(&kept.join(name))),
            ["one 1", "one 2"]
        );
        assert!(!scratch.path().join("kept/pkg/out/a.txt").exists());
    }

    #[test]
    fn a_problem_found_at_analysis_is_reported() {
        let scratch = tempdir("rebuilt-problem");
        assert_eq!(
            problems(&scratch, &mut json!({"problems": ["no action"]})),
            Ok(vec!["no action".to_owned()])
        );
    }

    #[test]
    fn a_manifest_without_builds_is_an_error() {
        let scratch = tempdir("rebuilt-empty");
        let _empty = problems(&scratch, &mut json!({"builds": []})).unwrap_err();
    }

    #[test]
    fn a_pending_test_passes_only_while_it_finds_a_problem() {
        let found = || vec!["differs".to_owned()];
        assert_eq!(verdict("", Vec::new()), Ok(Vec::new()));
        assert_eq!(verdict("", found()), Err(found()));
        assert_eq!(verdict("#1", found()), Ok(found()));
        assert_eq!(
            verdict("#1", Vec::new()),
            Err(vec![
                "both builds are identical: remove the pending line that names #1".to_owned()
            ])
        );
    }

    #[test]
    fn an_output_is_named_without_its_configuration() {
        let paths = |names: [&str; 2]| -> Outputs {
            names
                .map(|name| (name.to_owned(), Vec::new()))
                .into_iter()
                .collect()
        };
        assert_eq!(
            named(paths([FIRST, "source"])),
            paths(["pkg/out", "source"])
        );
    }
}
