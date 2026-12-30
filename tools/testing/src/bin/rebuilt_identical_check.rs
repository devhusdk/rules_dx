use dx_testing_action_replay::{
    Clock, Outputs, Sandboxes, Surroundings, different, keep_pair, list, replay, run_each,
    same_output, short_base, staged_outputs, strings, text,
};
use object::read::archive::ArchiveFile;
use serde_json::Value;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::iter;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const MANIFEST_ENV: &str = "DX_REBUILT_IDENTICAL_MANIFEST";

const OUTPUTS_ENV: &str = "TEST_UNDECLARED_OUTPUTS_DIR";

const SHOWN_RANGES: usize = 8;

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

#[derive(Debug, Clone, PartialEq, Eq)]
struct Problem {
    kind: String,
    file: String,
    text: String,
}

impl Problem {
    fn error(text: String) -> Self {
        Self {
            kind: String::new(),
            file: String::new(),
            text,
        }
    }

    fn all(value: &Value) -> Vec<Self> {
        let problem = |file| Self {
            kind: text(&value["kind"]),
            file,
            text: text(&value["text"]),
        };
        match list(&value["files"]) {
            [] => vec![Self::error(text(&value["text"]))],
            files => files.iter().map(text).map(problem).collect(),
        }
    }

    fn is_expected<'a>(&self, expected: impl Iterator<Item = &'a String>) -> bool {
        expected
            .filter_map(|difference| difference.split_once(':'))
            .any(|(kind, file)| {
                !self.kind.is_empty() && self.kind == kind && self.file.ends_with(file)
            })
    }
}

#[derive(Debug, Default)]
struct Difference {
    bytes: usize,
    ranges: usize,
    shown: Vec<Range<usize>>,
}

impl Difference {
    fn between(left: &[u8], right: &[u8]) -> Self {
        let changed = left
            .iter()
            .zip(right)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(at, _)| at);
        let added = left.len().min(right.len())..left.len().max(right.len());
        let mut found = Self::default();
        let mut end = None;
        for at in changed.chain(added) {
            found.bytes += 1;
            if end != Some(at) {
                found.ranges += 1;
                if found.ranges <= SHOWN_RANGES {
                    found.shown.push(at..at);
                }
            }
            if found.ranges <= SHOWN_RANGES
                && let Some(range) = found.shown.last_mut()
            {
                range.end = at + 1;
            }
            end = Some(at + 1);
        }
        found
    }
}

struct Member {
    name: String,
    data: Range<usize>,
}

fn archive_members(bytes: &[u8]) -> Result<Vec<Member>, String> {
    if !bytes.starts_with(&object::archive::MAGIC) {
        return Ok(Vec::new());
    }
    let failed = |error: object::read::Error| error.to_string();
    let offset = |value: u64| usize::try_from(value).map_err(|error| error.to_string());
    ArchiveFile::parse(bytes)
        .map_err(failed)?
        .members()
        .map(|member| {
            let member = member.map_err(failed)?;
            let (start, size) = member.file_range();
            Ok(Member {
                name: String::from_utf8_lossy(member.name()).into_owned(),
                data: offset(start)?..offset(start + size)?,
            })
        })
        .collect()
}

fn place(range: &Range<usize>, members: &[Member]) -> String {
    let last = range.end - 1;
    let bytes = if range.start == last {
        last.to_string()
    } else {
        format!("{}-{last}", range.start)
    };
    match members.iter().find(|member| range.start < member.data.end) {
        Some(Member { name, data }) if range.start < data.start => {
            format!("{bytes} (before the data of {name})")
        }
        Some(Member { name, data }) => {
            format!("{bytes} (from byte {} of {name})", range.start - data.start)
        }
        None => bytes,
    }
}

fn places(left: &[u8], right: &[u8]) -> String {
    let found = Difference::between(left, right);
    let longer = if left.len() < right.len() {
        right
    } else {
        left
    };
    let (members, unread) = match archive_members(longer) {
        Ok(members) => (members, String::new()),
        Err(error) => (
            Vec::new(),
            format!(", in an archive with no readable members: {error}"),
        ),
    };
    let shown: Vec<String> = found
        .shown
        .iter()
        .map(|range| place(range, &members))
        .collect();
    let hidden = found.ranges - shown.len();
    let more = if hidden == 0 {
        String::new()
    } else {
        format!(" and {hidden} more ranges")
    };
    format!(
        "differs in {} bytes, at {}{more}{unread}",
        found.bytes,
        shown.join(", ")
    )
}

struct Comparison<'run> {
    writer: &'run str,
    mnemonic: &'run str,
    sides: [&'run str; 2],
    kept: Option<&'run Path>,
}

impl Comparison<'_> {
    fn problem(&self, path: &str, outputs: &[Outputs; 2]) -> String {
        let [first, second] = self.sides;
        let writer = self.writer;
        match outputs.each_ref().map(|files| files.get(path)) {
            [Some(left), Some(right)] => {
                let places = places(left, right);
                let sizes = format!("{} and {} bytes", left.len(), right.len());
                format!("{places}: {path} ({sizes}) in the {first} and the {second} of {writer}")
            }
            [Some(_), None] => format!("only in the {first} of {writer}: {path}"),
            _ => format!("only in the {second} of {writer}: {path}"),
        }
    }

    fn problems(
        &self,
        outputs: &[Outputs; 2],
        same: fn(&[u8], &[u8]) -> bool,
    ) -> Result<Vec<Problem>, String> {
        different(outputs, same)
            .into_iter()
            .map(|path| {
                if let Some(dir) = self.kept {
                    keep_pair(&dir.join(path), path, self.sides, outputs)?;
                }
                Ok(Problem {
                    kind: self.mnemonic.to_owned(),
                    file: path.clone(),
                    text: self.problem(path, outputs),
                })
            })
            .collect()
    }
}

fn check(
    build: &Value,
    manifest: &Value,
    sandboxes: &Sandboxes<'_>,
    kept: Option<&Path>,
) -> Result<Vec<Problem>, String> {
    let mnemonic = text(&build["mnemonic"]);
    let writer = format!("{} {mnemonic}", text(&build["label"]));
    let failed = |err: String| format!("{writer}: {err}");
    let clock = Clock::start(&serde_json::json!({
        "label": build["label"],
        "mnemonic": build["mnemonic"],
        "outputs": build["first"]["outputs"],
        "replayed": !build["action"].is_null(),
    }));
    let outputs_of = |side: &str| {
        staged_outputs(&build[side], manifest)
            .map(named)
            .map_err(failed)
    };
    let builds = [outputs_of("first")?, outputs_of("second")?];
    clock.mark(&format!(
        "read-builds replayed={} decides={} bytes={}",
        !build["action"].is_null(),
        build["replay_decides"] == true,
        builds[0].values().map(Vec::len).sum::<usize>()
    ));
    let comparison = |sides| Comparison {
        writer: &writer,
        mnemonic: &mnemonic,
        sides,
        kept,
    };
    let mut problems = comparison(["first build", "second build"])
        .problems(&builds, |left, right| left == right)?;
    clock.mark(&format!("compared problems={}", problems.len()));
    let action = &build["action"];
    let decides = build["replay_decides"] == true;
    if action.is_null() {
        return Ok(problems);
    }
    let [first, _] = builds;
    let replayed =
        replay(action, manifest, sandboxes, &Surroundings::OtherHost).and_then(|replayed| {
            let replayed = named(replayed);
            if mnemonic == "CppCompile" {
                for (path, bytes) in &first {
                    let Some(again) = replayed.get(path) else {
                        continue;
                    };
                    let [mine, theirs] = [bytes, again].map(|bytes| strings(bytes));
                    clock.mark(&format!(
                        "evidence {path} equal={} {} and {} bytes only-build={:?} only-replay={:?}",
                        same_output(bytes, again),
                        bytes.len(),
                        again.len(),
                        mine.difference(&theirs).take(12).collect::<Vec<_>>(),
                        theirs.difference(&mine).take(12).collect::<Vec<_>>()
                    ));
                }
            }
            comparison(["build", "replay"]).problems(&[first, replayed], same_output)
        });
    clock.mark("replay-compared");
    match replayed {
        Ok(found) if decides => Ok(found),
        Ok(found) => {
            problems.extend(found);
            Ok(problems)
        }
        Err(_) if decides && problems.is_empty() => Ok(problems),
        Err(err) => Err(failed(err)),
    }
}

fn check_all(
    manifest: &Value,
    scratch: &Path,
    kept: Option<&Path>,
) -> Result<Vec<Problem>, String> {
    let builds = list(&manifest["builds"]);
    let mut problems: Vec<Problem> = list(&manifest["problems"])
        .iter()
        .flat_map(Problem::all)
        .collect();
    if builds.is_empty() && problems.is_empty() {
        return Err("the manifest compares nothing".to_owned());
    }
    let clock = Clock::start(&serde_json::json!({"label": "all"}));
    let base = short_base(scratch)?;
    let sandboxes = Sandboxes::new(base.path());
    let workers = manifest["cpus"]
        .as_u64()
        .and_then(|cpus| usize::try_from(cpus).ok())
        .ok_or("the manifest does not say how many CPUs the test reserves")?;
    let checked = run_each(workers, builds.len(), |job| {
        builds.get(job).map_or_else(
            || Ok(Vec::new()),
            |build| check(build, manifest, &sandboxes, kept),
        )
    });
    clock.mark("workers-done");
    drop(base);
    clock.mark("cleaned");
    for found in checked {
        match found {
            Ok(found) => problems.extend(found),
            Err(error) => problems.push(Problem::error(error)),
        }
    }
    Ok(problems)
}

fn texts(problems: Vec<Problem>) -> Vec<String> {
    let mut texts: Vec<String> = problems.into_iter().map(|problem| problem.text).collect();
    texts.dedup();
    texts
}

fn verdict(
    pending: &str,
    expected: &[String],
    intermittent: &BTreeMap<String, String>,
    problems: Vec<Problem>,
) -> Result<Vec<String>, Vec<String>> {
    let (known, unknown): (Vec<_>, Vec<_>) = problems.into_iter().partition(|problem| {
        !pending.is_empty() && problem.is_expected(expected.iter().chain(intermittent.keys()))
    });
    let absent = |difference: &String| {
        !known
            .iter()
            .any(|problem| problem.is_expected(iter::once(difference)))
    };
    let vanished: Vec<String> = expected
        .iter()
        .filter(|difference| !pending.is_empty() && absent(difference))
        .map(|difference| {
            format!(
                "no difference {difference}: remove it from the pending line that names {pending}"
            )
        })
        .collect();
    let tolerated: Vec<String> = intermittent
        .iter()
        .filter(|(difference, _)| absent(difference))
        .map(|(difference, reason)| format!("no difference {difference} this time: {reason}"))
        .collect();
    if unknown.is_empty() && vanished.is_empty() {
        Ok([texts(known), tolerated].concat())
    } else {
        Err([texts(unknown), vanished].concat())
    }
}

fn run() -> Result<Vec<String>, Vec<String>> {
    let failed = |error: String| vec![error];
    let manifest = manifest().map_err(failed)?;
    let kept = env::var_os(OUTPUTS_ENV).map(PathBuf::from);
    let clock = Clock::start(&serde_json::json!({"label": "main"}));
    let scratch = dx_test_scratch::tempdir("rebuilt");
    let problems = check_all(&manifest, scratch.path(), kept.as_deref()).map_err(failed)?;
    clock.mark("checked");
    drop(scratch);
    clock.mark("scratch-dropped");
    let expected: Vec<String> = list(&manifest["expected"]).iter().map(text).collect();
    let intermittent: BTreeMap<String, String> = manifest["intermittent"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(difference, reason)| (difference.clone(), text(reason)))
        .collect();
    verdict(
        &text(&manifest["pending"]),
        &expected,
        &intermittent,
        problems,
    )
}

fn manifest() -> Result<Value, String> {
    let key = env::var(MANIFEST_ENV).map_err(|err| format!("{MANIFEST_ENV}: {err}"))?;
    let path = dx_testing_base::rlocation(&key).map_err(|err| err.to_string())?;
    let failed = |err: &dyn std::fmt::Display| format!("{}: {err}", path.display());
    let bytes = fs::read(&path).map_err(|err| failed(&err))?;
    serde_json::from_slice(&bytes).map_err(|err| failed(&err))
}

fn main() -> ExitCode {
    let (code, lines) = match run() {
        Ok(expected) => (ExitCode::FAILURE, expected),
        Err(problems) => (ExitCode::FAILURE, problems),
    };
    for line in lines {
        drop(writeln!(io::stderr(), "rebuilt_identical_check: {line}"));
    }
    code
}

#[cfg(test)]
mod tests {
    use super::{Problem, check_all, named, places, texts, verdict};
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing_action_replay::Outputs;
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    const FIRST: &str = "bazel-out/k8-fastbuild/bin/pkg/out";
    const SECOND: &str = "bazel-out/k8-fastbuild-ST-1/bin/pkg/out";

    fn problems(scratch: &TempDir, manifest: &mut Value) -> Result<Vec<String>, String> {
        manifest["staged"] = json!(scratch.path());
        manifest["cpus"] = json!(2);
        let kept = scratch.path().join("kept");
        check_all(manifest, &scratch.path().join("runs"), Some(&kept)).map(texts)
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
                "differs in 1 bytes, at 4: pkg/out/sub/b.txt (5 and 5 bytes) in the first build and the second build of //pkg:it Make",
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

    fn archive(members: &[(&str, &str)]) -> Vec<u8> {
        let mut bytes = b"!<arch>\n".to_vec();
        for (name, data) in members {
            let header = format!("{name:<16}{:<32}{:<10}`\n{data}", 0i32, data.len());
            bytes.extend(header.as_bytes());
        }
        bytes
    }

    #[test]
    fn a_difference_names_its_size_and_ranges() {
        for (left, right, wanted) in [
            ("abcdef", "abXYeZ", "differs in 3 bytes, at 2-3, 5"),
            ("abc", "abcde", "differs in 2 bytes, at 3-4"),
            ("Xbc", "a", "differs in 3 bytes, at 0-2"),
        ] {
            assert_eq!(places(left.as_bytes(), right.as_bytes()), wanted);
        }
    }

    #[test]
    fn a_file_with_many_differences_shows_the_first_ranges() {
        assert_eq!(
            places("a.".repeat(500).as_bytes(), "b.".repeat(500).as_bytes()),
            "differs in 500 bytes, at 0, 2, 4, 6, 8, 10, 12, 14 and 492 more ranges"
        );
    }

    #[test]
    fn a_difference_in_an_archive_names_the_member() {
        let left = archive(&[("a.o/", "same"), ("b.o/", "one 11")]);
        let mut right = archive(&[("a.o/", "same"), ("b.o/", "one 22")]);
        right[72 + 20] = b'7';
        assert_eq!(
            places(&left, &right),
            "differs in 3 bytes, at 92 (before the data of b.o), 136-137 (from byte 4 of b.o)"
        );
    }

    #[test]
    fn a_damaged_archive_still_shows_the_difference() {
        let said = places(b"!<arch>\nshort 1", b"!<arch>\nshort 2");
        let ranges = "differs in 1 bytes, at 14, in an archive with no readable members: ";
        assert!(
            said.len() > ranges.len() && said.starts_with(ranges),
            "{said}"
        );
    }

    #[test]
    fn a_problem_found_at_analysis_is_reported() {
        let scratch = tempdir("rebuilt-problem");
        assert_eq!(
            problems(&scratch, &mut json!({"problems": [{"text": "no action"}]})),
            Ok(vec!["no action".to_owned()])
        );
    }

    #[test]
    fn a_manifest_without_builds_is_an_error() {
        let scratch = tempdir("rebuilt-empty");
        let _empty = problems(&scratch, &mut json!({"builds": []})).unwrap_err();
    }

    fn difference(kind: &str, file: &str) -> Problem {
        Problem {
            kind: kind.to_owned(),
            file: file.to_owned(),
            text: format!("{file} differs"),
        }
    }

    #[test]
    fn a_test_without_a_pending_line_fails_on_every_problem() {
        let found = || vec![difference("Make", "pkg/a.o")];
        assert_eq!(
            verdict("", &[], &BTreeMap::new(), Vec::new()),
            Ok(Vec::new())
        );
        assert_eq!(
            verdict("", &["Make:a.o".to_owned()], &BTreeMap::new(), found()),
            Err(texts(found()))
        );
    }

    #[test]
    fn a_pending_test_passes_only_with_exactly_the_differences_its_line_names() {
        let expected = ["Make:a.o".to_owned(), "Link:.exe".to_owned()];
        let never = BTreeMap::new();
        let known = || {
            vec![
                difference("Make", "pkg/a.o"),
                difference("Link", "pkg/a.exe"),
            ]
        };
        assert_eq!(
            verdict("#1", &expected, &never, known()),
            Ok(texts(known()))
        );
        for other in [
            difference("Make", "pkg/b.o"),
            difference("Link", "pkg/a.o"),
            Problem::error("Make: replay failed: pkg/a.o".to_owned()),
        ] {
            let mut found = known();
            found.push(other.clone());
            assert_eq!(
                verdict("#1", &expected, &never, found),
                Err(vec![other.text])
            );
        }
        let vanished = ["Make:a.o", "Link:.exe"].map(|difference| {
            format!("no difference {difference}: remove it from the pending line that names #1")
        });
        assert_eq!(
            verdict("#1", &expected, &never, vec![difference("Make", "pkg/a.o")]),
            Err(vec![vanished[1].clone()])
        );
        assert_eq!(
            verdict("#1", &expected, &never, Vec::new()),
            Err(vanished.to_vec())
        );
    }

    #[test]
    fn only_an_intermittent_difference_may_be_absent() {
        let expected = ["Make:a.o".to_owned()];
        let intermittent = BTreeMap::from([("Pack:.zip".to_owned(), "file times".to_owned())]);
        let made = difference("Make", "a.o");
        let packed = difference("Pack", "a.zip");
        assert_eq!(
            verdict("#1", &expected, &intermittent, vec![made.clone()]),
            Ok(vec![
                "a.o differs".to_owned(),
                "no difference Pack:.zip this time: file times".to_owned(),
            ])
        );
        assert_eq!(
            verdict("#1", &expected, &intermittent, vec![made, packed.clone()]),
            Ok(vec!["a.o differs".to_owned(), "a.zip differs".to_owned()])
        );
        assert_eq!(
            verdict("#1", &expected, &intermittent, vec![packed]),
            Err(vec![
                "no difference Make:a.o: remove it from the pending line that names #1".to_owned()
            ])
        );
    }

    #[test]
    fn a_failed_replay_is_no_difference() {
        let scratch = tempdir("rebuilt-replay");
        write_file(scratch.path(), FIRST, "a");
        write_file(scratch.path(), SECOND, "a");
        let build = json!({
            "label": "//pkg:it",
            "mnemonic": "Make",
            "first": {"outputs": [[FIRST, false]]},
            "second": {"outputs": [[SECOND, false]]},
            "action": {"argv": ["missing-tool"], "env": {}, "inputs": [], "maps_paths": false, "outputs": [[FIRST, false]]},
        });
        let mut manifest = json!({"builds": [build]});
        manifest["staged"] = json!(scratch.path());
        manifest["cpus"] = json!(1);
        let found = check_all(&manifest, &scratch.path().join("runs"), None).unwrap();
        assert_eq!(found.len(), 1);
        let _unexpected =
            verdict("#1", &["Make:out".to_owned()], &BTreeMap::new(), found).unwrap_err();
    }

    #[test]
    fn a_replay_that_cannot_run_matters_only_when_the_builds_differ() {
        for (second, passes) in [("a", true), ("b", false)] {
            let scratch = tempdir("rebuilt-decides");
            write_file(scratch.path(), FIRST, "a");
            write_file(scratch.path(), SECOND, second);
            let build = json!({
                "label": "//pkg:it",
                "mnemonic": "Make",
                "first": {"outputs": [[FIRST, false]]},
                "second": {"outputs": [[SECOND, false]]},
                "replay_decides": true,
                "action": {"argv": ["missing-tool"], "env": {}, "inputs": [], "maps_paths": false, "outputs": [[FIRST, false]]},
            });
            let manifest = json!({"builds": [build], "staged": scratch.path(), "cpus": 1});
            let found = check_all(&manifest, &scratch.path().join("runs"), None).unwrap();
            let maybe = BTreeMap::from([("Make:out".to_owned(), "a difference".to_owned())]);
            assert_eq!(
                verdict("#1", &[], &maybe, found).is_ok(),
                passes,
                "{second}"
            );
        }
    }

    #[test]
    fn a_problem_with_files_is_one_problem_per_file() {
        let unseen = json!({"kind": "unseen", "files": ["a.h", "b.h"], "text": "no writer"});
        let expected = |files: &[&str]| -> Vec<String> {
            files.iter().map(|file| format!("unseen:{file}")).collect()
        };
        let found = Problem::all(&unseen);
        assert_eq!(
            verdict(
                "#1",
                &expected(&["a.h", "b.h"]),
                &BTreeMap::new(),
                found.clone()
            ),
            Ok(vec!["no writer".to_owned()])
        );
        assert_eq!(
            verdict("#1", &expected(&["a.h"]), &BTreeMap::new(), found),
            Err(vec!["no writer".to_owned()])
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
