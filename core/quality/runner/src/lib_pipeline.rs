use super::*;
use crate::synthetic::{
    PRODUCER, apply_synthetic, file, run_pipeline, run_pipeline_with, stage, texts,
};
use quality_parse::outcome::assemble;
use quality_result::{
    encode_validated,
    proto::{Capability, Diagnostic, FileEdits, QualityResult},
};

const FLIP_B: fn(&str, &str, &str) -> String = |_, path, text| {
    match (path, text) {
        ("a", _) => "GOOD",
        (_, "a") => "b",
        _ => "a",
    }
    .to_owned()
};

fn splice(original: &str, edits: &FileEdits) -> String {
    let mut out = original.as_bytes().to_vec();
    for edit in edits.edits.iter().rev() {
        let start = usize::try_from(edit.start_byte).unwrap();
        let end = usize::try_from(edit.end_byte).unwrap();
        drop(out.splice(start..end, edit.replacement.iter().copied()));
    }
    String::from_utf8(out).unwrap()
}

fn reasons(result: &QualityResult) -> Vec<(&str, bool, &str)> {
    result
        .initial_diagnostics
        .iter()
        .map(|item| (item.path.as_str(), item.fixable, &*item.unfixable_reason))
        .collect()
}

#[test]
fn replacements_turn_every_changed_file_into_its_fixed_text() {
    for (name, original, fixed) in [
        ("one word", "BAD\n", "GOOD\n"),
        ("two words", "BAD x BAD\n", "GOOD x GOOD\n"),
        ("touching words", "BADBAD\n", "GOODGOOD\n"),
        ("no final newline", "ok\nBAD", "ok\nGOOD"),
        ("carriage returns", "BAD\r\nok\r\n", "GOOD\r\nok\r\n"),
        ("into an empty file", "", "GOOD\n"),
        ("everything removed", "BAD\n", ""),
        (
            "characters with a common first byte",
            "\u{e9}\n",
            "\u{e8}\n",
        ),
        (
            "characters with a common last byte",
            "\u{e9}\n",
            "\u{129}\n",
        ),
    ] {
        let files = [file("b", original), file("a", "same\n"), file("c", "BAD")];
        let result = run_pipeline_with(
            (PRODUCER, "lint"),
            &[stage("lint-a", &["c", "a", "b"])],
            &files,
            |_, path, text| match path {
                "a" => text.to_owned(),
                "b" => fixed.to_owned(),
                _ => "GOOD".to_owned(),
            },
            |_| {},
        )
        .unwrap();
        drop(encode_validated(&result).unwrap_or_else(|err| panic!("{name}: {err}")));
        let applied: Vec<(&str, String)> = result
            .replacements
            .iter()
            .map(|edits| {
                let before = if edits.path == "b" { original } else { "BAD" };
                assert_eq!(edits.original_digest, digest(before.as_bytes()), "{name}");
                (edits.path.as_str(), splice(before, edits))
            })
            .collect();
        assert_eq!(
            applied,
            [("b", fixed.to_owned()), ("c", "GOOD".to_owned())],
            "{name}"
        );
        for (snapshot, b, c) in [
            (&result.original_snapshot, original, "BAD"),
            (&result.terminal_snapshot, fixed, "GOOD"),
        ] {
            let found: Vec<_> = snapshot
                .iter()
                .map(|item| (item.path.as_str(), item.digest.clone()))
                .collect();
            let expected = [("a", "same\n"), ("b", b), ("c", c)]
                .map(|(path, text)| (path, digest(text.as_bytes()).to_vec()));
            assert_eq!(found, expected, "{name}");
        }
    }
}

#[test]
fn a_finding_is_fixable_only_when_the_fix_removes_it() {
    let stages = [stage("lint-a", &["a", "b", "c"]), stage("lint-b", &["b"])];
    let files = [file("a", "BAD"), file("b", "BAD FAIL"), file("c", "BAD")];
    let result = run_pipeline_with(
        (PRODUCER, "lint"),
        &stages,
        &files,
        |tool, path, text| {
            if path == "c" {
                text.to_owned()
            } else {
                apply_synthetic(tool, path, text)
            }
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(
        reasons(&result),
        [
            ("a", true, ""),
            ("b", true, ""),
            ("b", false, "persists"),
            ("c", false, "no_change"),
        ]
    );
    let left: Vec<(&str, &str)> = result
        .terminal_diagnostics
        .iter()
        .map(|item| (item.path.as_str(), item.message.as_str()))
        .collect();
    assert_eq!(left, [("b", "found FAIL"), ("c", "found BAD")]);
}

#[test]
fn a_finding_that_went_away_counts_as_fixed_only_in_a_changed_file() {
    let finding = |tool: &str| Diagnostic {
        message: "same words".to_owned(),
        path: "a".to_owned(),
        tool_id: tool.to_owned(),
        ..Diagnostic::default()
    };
    for (name, fixed, left, reason) in [
        ("the file did not change", "BAD", vec![], "no_change"),
        (
            "the same tool still says it",
            "GOOD",
            vec!["lint-a"],
            "persists",
        ),
        ("only another tool says it", "GOOD", vec!["lint-b"], ""),
    ] {
        let result = assemble(
            PRODUCER,
            i32::from(Capability::Lint),
            &[stage("lint-a", &["a"]), stage("lint-b", &["a"])],
            &texts(&[("a", "BAD")]),
            &texts(&[("a", fixed)]),
            (
                vec![finding("lint-a")],
                left.into_iter().map(finding).collect(),
            ),
            (2, Convergence::Stable),
        )
        .unwrap();
        assert_eq!(
            reasons(&result),
            [("a", reason.is_empty(), reason)],
            "{name}"
        );
    }
}

#[test]
fn an_unstable_fix_changes_no_file() {
    let stages = [stage("lint-a", &["a", "b"])];
    let files = [file("a", "BAD"), file("b", "a")];
    for (name, capability, fixer, rounds, convergence) in [
        ("oscillation", "lint", FLIP_B, 3, Convergence::Oscillation),
        (
            "a new state every round",
            "format",
            |_, _, text| format!("{text}x"),
            MAX_COMPLETED_ROUNDS,
            Convergence::IterationLimit,
        ),
        (
            "a change in the only round of a type check",
            "typecheck",
            apply_synthetic,
            1,
            Convergence::IterationLimit,
        ),
    ] {
        let result =
            run_pipeline_with((PRODUCER, capability), &stages, &files, fixer, |_| {}).unwrap();
        drop(encode_validated(&result).unwrap_or_else(|err| panic!("{name}: {err}")));
        assert_eq!(result.completed_rounds, rounds, "{name}");
        assert_eq!(result.convergence, i32::from(convergence), "{name}");
        assert_eq!(result.replacements, Vec::<FileEdits>::new(), "{name}");
        assert_eq!(reasons(&result), [("a", false, "unstable")], "{name}");
    }
}

#[test]
fn files_are_checked_again_only_after_a_fix_changed_one() {
    let stages = [stage("lint-a", &["a"]), stage("lint-b", &["b"])];
    for (body, calls) in [
        ("ok", vec![(0, false), (1, false)]),
        ("BAD", vec![(0, false), (1, false), (0, true), (1, true)]),
    ] {
        let mut seen = Vec::new();
        let result = run_pipeline_with(
            (PRODUCER, "lint"),
            &stages,
            &[file("a", body), file("b", "FAIL")],
            apply_synthetic,
            |call| seen.push((call.index, call.recheck)),
        )
        .unwrap();
        assert_eq!(seen, calls, "{body}");
        let left: Vec<&Diagnostic> = result.terminal_diagnostics.iter().collect();
        assert_eq!(left.len(), 1, "{body}");
        assert_eq!(left[0].message, "found FAIL", "{body}");
    }
}

#[test]
fn the_result_does_not_depend_on_the_order_of_the_inputs() {
    let files = [file("a", "BAD FAIL"), file("b", "FAIL BAD")];
    let reversed = [files[1].clone(), files[0].clone()];
    let stages = [stage("lint-a", &["a", "b"]), stage("lint-b", &["a", "b"])];
    let first = run_pipeline("lint", &stages, &files).unwrap();
    assert_eq!(first.initial_diagnostics.len(), 4);
    assert_eq!(run_pipeline("lint", &stages, &reversed).unwrap(), first);
    let swapped = [stage("lint-b", &["b", "a"]), stage("lint-a", &["b", "a"])];
    let second = run_pipeline("lint", &swapped, &files).unwrap();
    assert_eq!(
        QualityResult {
            stages: first.stages.clone(),
            ..second
        },
        first
    );
}

#[test]
fn a_malformed_request_is_refused_before_any_tool_runs() {
    let good = || vec![stage("lint-a", &["a"])];
    let with = |edit: fn(&mut StageSpec)| {
        let mut stages = good();
        stages.iter_mut().for_each(edit);
        stages
    };
    let one = || vec![file("a", "BAD")];
    let path = || "a".to_owned();
    for (target, stages, files, error) in [
        (("", "lint"), good(), one(), RunnerError::EmptyProducer),
        (
            (PRODUCER, "smell"),
            good(),
            one(),
            RunnerError::UnknownCapability {
                capability: "smell".to_owned(),
            },
        ),
        (
            (PRODUCER, "lint"),
            Vec::new(),
            one(),
            RunnerError::EmptyStages,
        ),
        (
            (PRODUCER, "lint"),
            with(|spec| spec.tool_id.clear()),
            one(),
            RunnerError::EmptyToolId { stage: 0 },
        ),
        (
            (PRODUCER, "lint"),
            with(|spec| "clippy".clone_into(&mut spec.tool_id)),
            one(),
            RunnerError::UnknownTool {
                tool_id: "clippy".to_owned(),
            },
        ),
        (
            (PRODUCER, "lint"),
            with(|spec| spec.class_ids.clear()),
            one(),
            RunnerError::EmptyClassIds { stage: 0 },
        ),
        (
            (PRODUCER, "lint"),
            with(|spec| spec.source_paths.clear()),
            one(),
            RunnerError::EmptyStageSources { stage: 0 },
        ),
        (
            (PRODUCER, "lint"),
            good(),
            vec![file("a", "x"), file("a", "x")],
            RunnerError::DuplicateFile { path: path() },
        ),
        (
            (PRODUCER, "lint"),
            good(),
            vec![FileInput {
                bytes: vec![0xFF],
                path: path(),
            }],
            RunnerError::InvalidUtf8 {
                path: path(),
                reason: "invalid utf-8 sequence of 1 bytes from index 0".to_owned(),
            },
        ),
        (
            (PRODUCER, "lint"),
            good(),
            vec![file("b", "BAD")],
            RunnerError::MissingFile { path: path() },
        ),
    ] {
        let mut ran = false;
        let outcome = run_pipeline_with(target, &stages, &files, apply_synthetic, |_| ran = true);
        assert_eq!(outcome, Err(error));
        assert!(!ran, "{outcome:?}");
    }
}

#[test]
fn only_the_files_of_the_request_can_be_replaced() {
    let stages = [stage("lint-a", &["a"])];
    let outcome = |initial, terminal| {
        assemble(
            PRODUCER,
            i32::from(Capability::Lint),
            &stages,
            &texts(initial),
            &texts(terminal),
            (Vec::new(), Vec::new()),
            (2, Convergence::Stable),
        )
    };
    let created = outcome(&[("a", "BAD")], &[("a", "GOOD"), ("new", "GOOD")]).unwrap();
    let paths: Vec<&str> = created
        .replacements
        .iter()
        .map(|edits| edits.path.as_str())
        .collect();
    assert_eq!(paths, ["a"]);
    assert_eq!(
        outcome(&[("a", "BAD"), ("b", "BAD")], &[("a", "GOOD")]),
        Err(RunnerError::MissingFile {
            path: "b".to_owned()
        })
    );
}
