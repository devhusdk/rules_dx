use alloc::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use dx_bep::{Foreign, collect_root_causes};
use dx_exec_core::common::{own_account, read_output_events};
use dx_plan::plan::{SKIP_OUTPUT_GROUP, results_group};

use crate::list::Check;

pub(crate) const UNKNOWN_CAUSE: &str = "unknown cause";

pub(crate) type Unbuilt = BTreeMap<String, BTreeSet<String>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failures {
    Fatal,
    Listed,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Results {
    pub checked: BTreeSet<Check>,
    pub skipped: BTreeSet<String>,
    pub unbuilt: Unbuilt,
}

pub(crate) fn read_results(
    bep: &Path,
    workspace: &Path,
    check_targets: &BTreeMap<String, String>,
    code: Option<i32>,
    failures: Failures,
) -> Result<Results, String> {
    match (code, failures) {
        (Some(0), _) | (Some(1), Failures::Listed) => {}
        (Some(other), _) => {
            return Err(format!(
                "bazel exited with {other}, so the list would miss checks"
            ));
        }
        (None, _) => return Err("bazel was stopped by a signal".to_owned()),
    }
    let events = read_output_events(bep).map_err(|error| error.to_string())?;
    let foreign = Foreign {
        owners: check_targets.clone(),
        ..Foreign::default()
    };
    let read_group =
        |group| own_account(&events, group, workspace, &foreign).map_err(|error| error.to_string());
    let account = read_group(results_group(false))?;
    if let Some(problem) = &account.problem {
        return Err(format!("build events cut off at {problem}"));
    }
    if !account.ended {
        return Err("build events ended before Bazel's last event".to_owned());
    }
    let mut unbuilt: BTreeSet<String> = check_targets
        .iter()
        .filter(|(label, _)| events.filtered_out(label))
        .map(|(_, owner)| owner.clone())
        .collect();
    let mut found = Results::default();
    for gap in account.missing_events() {
        let label = gap.label.clone().ok_or_else(|| gap.describe())?;
        let _new = unbuilt.insert(label);
    }
    for gap in account.gaps.iter().filter(|gap| gap.is_skipped()) {
        let label = gap.label.clone().ok_or_else(|| gap.describe())?;
        let _new = found.skipped.insert(label);
    }
    let skips = read_group(SKIP_OUTPUT_GROUP)?.targets;
    for target in skips.iter().filter(|target| target.success) {
        for artifact in &target.artifacts {
            let notes = str::from_utf8(&artifact.bytes).map_err(|error| {
                format!("{} reported an unreadable skip note: {error}", target.label)
            })?;
            found.skipped.extend(
                notes
                    .lines()
                    .map(|note| format!("{}\t{note}", target.label)),
            );
        }
    }
    for target in &account.targets {
        if !target.success {
            let _new = unbuilt.insert(target.label.clone());
            continue;
        }
        if target.incomplete {
            return Err(format!(
                "{} reported only a part of its results",
                target.label
            ));
        }
        for artifact in &target.artifacts {
            add_checks(&target.label, &artifact.bytes, &mut found.checked).map_err(|error| {
                format!(
                    "{} reported an unreadable result {}: {error}",
                    target.label,
                    artifact.exec_path.display()
                )
            })?;
        }
    }
    if unbuilt.is_empty() {
        return Ok(found);
    }
    if failures == Failures::Fatal {
        let labels: Vec<&str> = unbuilt.iter().map(String::as_str).collect();
        return Err(format!("targets without a result: {}", labels.join(" ")));
    }
    let mut known = causes(bep, &foreign)?;
    found.unbuilt = unbuilt
        .into_iter()
        .map(|label| {
            let causes = known
                .remove(&label)
                .unwrap_or_else(|| [UNKNOWN_CAUSE.to_owned()].into());
            (label, causes)
        })
        .collect();
    Ok(found)
}

fn causes(bep: &Path, foreign: &Foreign) -> Result<Unbuilt, String> {
    let file =
        File::open(bep).map_err(|error| format!("cannot read {}: {error}", bep.display()))?;
    let targets = collect_root_causes(BufReader::new(file)).map_err(|error| error.to_string())?;
    let mut found = Unbuilt::new();
    for target in targets {
        let causes = found
            .entry(foreign.owner_of(&target.label).to_owned())
            .or_default();
        match target.causes {
            Some(known) => causes.extend(
                known
                    .iter()
                    .map(|cause| format!("{} {}", cause.reason, foreign.owner_of(&cause.label))),
            ),
            None => causes.extend([UNKNOWN_CAUSE.to_owned()]),
        }
    }
    Ok(found)
}

fn add_checks(
    owner: &str,
    bytes: &[u8],
    checked: &mut BTreeSet<Check>,
) -> Result<(), quality_result::Error> {
    let result = quality_result::decode_validated(bytes)?;
    let kind = result
        .capability()
        .as_str_name()
        .trim_start_matches("CAPABILITY_")
        .to_ascii_lowercase();
    for stage in result.stages {
        checked.extend(stage.source_paths.into_iter().map(|path| Check {
            path,
            tool: stage.tool_id.clone(),
            kind: kind.clone(),
            owner: owner.to_owned(),
        }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Failures, Results, UNKNOWN_CAUSE, read_results};
    use crate::list::Check;
    use alloc::collections::{BTreeMap, BTreeSet};
    use quality_result::proto::{Capability, Convergence, FileSnapshot, QualityResult, Stage};
    use std::fs;

    const END: &str = r#"{"id":{"buildMetrics":{}},"lastMessage":true}"#;

    fn result() -> Vec<u8> {
        let snapshot = vec![FileSnapshot {
            path: "a.py".to_owned(),
            digest: vec![7; 32],
        }];
        quality_result::encode_validated(&QualityResult {
            producer: "//a:a".to_owned(),
            capability: Capability::Typecheck as i32,
            stages: vec![Stage {
                tool_id: "ty".to_owned(),
                class_ids: vec!["python".to_owned()],
                source_paths: vec!["a.py".to_owned()],
            }],
            completed_rounds: 1,
            convergence: Convergence::Stable as i32,
            original_snapshot: snapshot.clone(),
            terminal_snapshot: snapshot,
            ..QualityResult::default()
        })
        .expect("result")
    }

    fn completed(label: &str, success: bool, incomplete: bool) -> String {
        format!(
            r#"{{"id":{{"targetCompleted":{{"label":"{label}"}}}},"completed":{{"success":{success},"outputGroup":[{{"name":"dx_results","incomplete":{incomplete},"fileSets":[{{"id":"1"}}]}}]}}}}"#
        )
    }

    fn aborted(label: &str, reason: &str) -> String {
        format!(
            r#"{{"id":{{"targetCompleted":{{"label":"{label}"}}}},"aborted":{{"reason":"{reason}"}}}}"#
        )
    }

    fn read(
        artifact: Option<&[u8]>,
        events: &[String],
        code: Option<i32>,
        failures: Failures,
    ) -> Result<Results, String> {
        let dir = dx_test_scratch::tempdir("check_coverage");
        let file = dir.path().join("a.result");
        if let Some(bytes) = artifact {
            fs::write(&file, bytes).expect("artifact");
        }
        let uri = dx_path::uri(&file).expect("uri");
        let set = format!(
            r#"{{"id":{{"namedSet":{{"id":"1"}}}},"namedSetOfFiles":{{"files":[{{"name":"a.result","uri":"{uri}"}}]}}}}"#
        );
        let stream = [&[set], events].concat().join("\n");
        let bep = dir.path().join("build.bep");
        fs::write(
            &bep,
            dx_bep_testing::encode_stream(&stream).expect("events"),
        )
        .expect("bep");
        let check_targets = BTreeMap::from(
            ["//a:a", "//a:bad"].map(|owner| (format!("{owner}_check"), owner.to_owned())),
        );
        read_results(&bep, dir.path(), &check_targets, code, failures)
    }

    fn found(unbuilt: &[(&str, &str)]) -> Results {
        Results {
            checked: [Check::new(["a.py", "ty", "typecheck", "//a:a"])].into(),
            skipped: BTreeSet::new(),
            unbuilt: unbuilt
                .iter()
                .map(|&(label, cause)| (label.to_owned(), [cause.to_owned()].into()))
                .collect(),
        }
    }

    #[test]
    fn a_result_names_its_checks_and_their_owner() {
        for label in ["//a:a", "//a:a_check"] {
            let done = [completed(label, true, false), END.to_owned()];
            assert_eq!(
                read(Some(&result()), &done, Some(0), Failures::Fatal),
                Ok(found(&[])),
                "{label}"
            );
        }
    }

    #[test]
    fn check_targets_that_a_filter_leaves_out_count_as_not_built() {
        let expanded = r#"{"id":{"pattern":{"pattern":["//a:a","//a:a_check"]}},"children":[{"targetConfigured":{"label":"//a:a"}}],"expanded":{}}"#;
        let events = [
            expanded.to_owned(),
            completed("//a:a", true, false),
            END.to_owned(),
        ];
        assert_eq!(
            read(Some(&result()), &events, Some(0), Failures::Listed),
            Ok(found(&[
                ("//a:a", UNKNOWN_CAUSE),
                ("//a:bad", UNKNOWN_CAUSE)
            ]))
        );
        let strict = read(Some(&result()), &events, Some(0), Failures::Fatal);
        assert!(strict.is_err(), "{strict:?}");
    }

    #[test]
    fn a_target_that_does_not_build_is_listed_or_fails() {
        const ACTION: &str =
            r#"{"actionCompleted":{"primaryOutput":"out/v","label":"//a:bad_check"}}"#;
        let action = format!(r#"{{"id":{ACTION},"action":{{"type":"Validate"}}}}"#);
        let linked = completed("//a:bad", false, true).replace(
            r#""completed""#,
            &format!(r#""children":[{ACTION}],"completed""#),
        );
        for (bad, cause) in [
            (completed("//a:bad", false, true), UNKNOWN_CAUSE),
            (format!("{action}\n{linked}"), "Validate //a:bad"),
            (
                aborted("//a:bad", "ANALYSIS_FAILURE"),
                "ANALYSIS_FAILURE //a:bad",
            ),
            (
                aborted("//a:bad_check", "ANALYSIS_FAILURE"),
                "ANALYSIS_FAILURE //a:bad",
            ),
        ] {
            let events = [completed("//a:a", true, false), bad, END.to_owned()];
            let bytes = result();
            assert_eq!(
                read(Some(&bytes), &events, Some(1), Failures::Listed),
                Ok(found(&[("//a:bad", cause)])),
                "{events:?}"
            );
            for code in [Some(0), Some(1)] {
                let strict = read(Some(&bytes), &events, code, Failures::Fatal);
                assert!(strict.is_err(), "{events:?}: {strict:?}");
            }
        }
    }

    #[test]
    fn a_skipped_target_or_tool_is_listed() {
        let events = [
            completed("//a:a", true, false),
            aborted("//a:other_os", "SKIPPED"),
            END.to_owned(),
        ];
        assert_eq!(
            read(Some(&result()), &events, Some(0), Failures::Fatal),
            Ok(Results {
                skipped: ["//a:other_os".to_owned()].into(),
                ..found(&[])
            })
        );
        let note = completed("//a:a", true, false).replace("dx_results", "dx_skips");
        assert_eq!(
            read(
                Some(b"tool: skipped\n"),
                &[note, END.to_owned()],
                Some(0),
                Failures::Fatal
            ),
            Ok(Results {
                skipped: ["//a:a\ttool: skipped".to_owned()].into(),
                ..Results::default()
            })
        );
    }

    #[test]
    fn what_cannot_be_read_is_an_error() {
        let good = result();
        let whole = [completed("//a:a", true, false), END.to_owned()];
        let partial = [completed("//a:a", true, true), END.to_owned()];
        let open = [completed("//a:a", true, false)];
        let cases = [
            ("missing result", None, whole.as_slice(), Some(0)),
            (
                "corrupt result",
                Some([0xff, 0xff].as_slice()),
                whole.as_slice(),
                Some(0),
            ),
            (
                "empty result",
                Some([].as_slice()),
                whole.as_slice(),
                Some(0),
            ),
            ("incomplete group", Some(&good), partial.as_slice(), Some(0)),
            ("no last event", Some(&good), open.as_slice(), Some(0)),
            ("bazel broke", Some(&good), whole.as_slice(), Some(37)),
            ("bazel was killed", Some(&good), whole.as_slice(), None),
        ];
        for (name, artifact, events, code) in cases {
            for failures in [Failures::Fatal, Failures::Listed] {
                let read = read(artifact, events, code, failures);
                assert!(read.is_err(), "{name}, {failures:?}: {read:?}");
            }
        }
    }

    #[test]
    fn missing_build_events_are_an_error() {
        let dir = dx_test_scratch::tempdir("check_coverage");
        let bep = dir.path().join("build.bep");
        let read = read_results(
            &bep,
            dir.path(),
            &BTreeMap::new(),
            Some(0),
            Failures::Listed,
        );
        assert!(read.is_err(), "{read:?}");
    }
}
