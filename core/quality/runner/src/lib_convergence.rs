use super::*;
use crate::synthetic::{apply_synthetic, per_path, stage, texts};

type Fixer = fn(&str, &str, &str) -> String;

fn converge(
    initial: &Texts,
    stages: &[StageSpec],
    fixer: Fixer,
) -> Result<(Texts, u32, Convergence), RunnerError> {
    run_convergence(
        initial,
        stages,
        MAX_COMPLETED_ROUNDS,
        &full_selection(stages),
        per_path(fixer),
    )
}

const KEEP: Fixer = |_, _, text| text.to_owned();
const FLIP: Fixer = |_, _, text| if text == "a" { "b" } else { "a" }.to_owned();
const CYCLE: Fixer = |_, _, text| {
    match text {
        "a" => "b",
        "b" => "c",
        _ => "a",
    }
    .to_owned()
};
const UNDO: Fixer = |tool, _, text| {
    match (tool, text) {
        ("lint-a", "a") => "b",
        ("lint-b", "b") => "a",
        _ => text,
    }
    .to_owned()
};
const AGREE: Fixer = |_, _, _| "a".to_owned();
const DISAGREE: Fixer = |tool, _, _| if tool == "lint-a" { "a" } else { "b" }.to_owned();
const GROW: Fixer = |_, _, text| format!("{text}x");
const GROW_B: Fixer = |_, path, text| {
    if path == "b" {
        format!("{text}x")
    } else {
        text.replace("BAD", "GOOD")
    }
};

#[test]
fn rounds_end_stable_oscillating_or_at_the_limit() {
    let one = [stage("lint-a", &["a"])];
    let pair = [stage("lint-a", &["a"]), stage("lint-b", &["a"])];
    let both = [stage("lint-a", &["a", "b"])];
    let grown = format!("a{}", "x".repeat(MAX_COMPLETED_ROUNDS as usize));
    for (name, stages, initial, fixer, terminal, rounds, convergence) in [
        (
            "nothing to fix",
            one.as_slice(),
            texts(&[("a", "a")]),
            KEEP,
            texts(&[("a", "a")]),
            1,
            Convergence::Stable,
        ),
        (
            "one fix and one round that confirms it",
            &one,
            texts(&[("a", "BAD")]),
            apply_synthetic,
            texts(&[("a", "GOOD")]),
            2,
            Convergence::Stable,
        ),
        (
            "two states in turn",
            &one,
            texts(&[("a", "a")]),
            FLIP,
            texts(&[("a", "a")]),
            2,
            Convergence::Oscillation,
        ),
        (
            "three states in turn",
            &one,
            texts(&[("a", "a")]),
            CYCLE,
            texts(&[("a", "a")]),
            3,
            Convergence::Oscillation,
        ),
        (
            "a stage that undoes the one before it",
            &pair,
            texts(&[("a", "a")]),
            UNDO,
            texts(&[("a", "a")]),
            1,
            Convergence::Oscillation,
        ),
        (
            "two stages that want the same text",
            &pair,
            texts(&[("a", "BAD")]),
            AGREE,
            texts(&[("a", "a")]),
            2,
            Convergence::Stable,
        ),
        (
            "two stages that each want their own text",
            &pair,
            texts(&[("a", "BAD")]),
            DISAGREE,
            texts(&[("a", "b")]),
            2,
            Convergence::Oscillation,
        ),
        (
            "a new state every round",
            &one,
            texts(&[("a", "a")]),
            GROW,
            texts(&[("a", &grown)]),
            MAX_COMPLETED_ROUNDS,
            Convergence::IterationLimit,
        ),
        (
            "one file settles and the other never does",
            &both,
            texts(&[("a", "BAD"), ("b", "a")]),
            GROW_B,
            texts(&[("a", "GOOD"), ("b", &grown)]),
            MAX_COMPLETED_ROUNDS,
            Convergence::IterationLimit,
        ),
    ] {
        assert_eq!(
            converge(&initial, stages, fixer),
            Ok((terminal, rounds, convergence)),
            "{name}"
        );
    }
}

#[test]
fn each_stage_spawns_once_per_round_on_changed_files() {
    let stages = [
        stage("lint-a", &["a", "b", "c"]),
        stage("fmt-a", &["a", "c", "a"]),
        stage("lint-b", &["b"]),
    ];
    let initial = texts(&[("a", "BAD \n"), ("b", "BADBAD"), ("c", "fine\n")]);
    let mut round = 0u32;
    let mut calls: Vec<(u32, usize, Vec<String>)> = Vec::new();
    let mut fix = per_path(|tool, path, text| match (tool, path) {
        ("lint-a", "b") => text.replacen("BAD", "", 1),
        _ => apply_synthetic(tool, path, text),
    });
    let (terminal, completed, convergence) = run_convergence(
        &initial,
        &stages,
        MAX_COMPLETED_ROUNDS,
        &full_selection(&stages),
        |index, spec, current, targets| {
            if index == 0 {
                round += 1;
            }
            calls.push((round, index, targets.to_vec()));
            fix(index, spec, current, targets)
        },
    )
    .unwrap();
    assert_eq!((completed, convergence), (3, Convergence::Stable));
    assert_eq!(
        terminal,
        texts(&[("a", "GOOD\n"), ("b", ""), ("c", "fine\n")])
    );
    let names = |paths: &[&str]| paths.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        calls,
        [
            (1, 0, names(&["a", "b", "c"])),
            (1, 1, names(&["a", "c"])),
            (1, 2, names(&["b"])),
            (2, 0, names(&["a", "b"])),
            (2, 1, names(&["a"])),
            (2, 2, names(&["b"])),
            (3, 0, names(&["b"])),
            (3, 2, names(&["b"])),
        ]
    );
}

#[test]
fn dirty_tracking_matches_full_rerun() {
    fn naive(initial: &Texts, stages: &[StageSpec], fixer: Fixer) -> (Texts, u32, Convergence) {
        let mut current = initial.clone();
        let mut seen = vec![initial.clone()];
        for round in 1..=MAX_COMPLETED_ROUNDS {
            let mut changed = false;
            for stage in stages {
                for path in &stage.source_paths {
                    let next = fixer(&stage.tool_id, path, &current[path]);
                    changed |= next != current[path];
                    drop(current.insert(path.clone(), next));
                }
            }
            if !changed {
                return (current, round, Convergence::Stable);
            }
            if seen.contains(&current) {
                return (current, round, Convergence::Oscillation);
            }
            seen.push(current.clone());
        }
        (current, MAX_COMPLETED_ROUNDS, Convergence::IterationLimit)
    }
    let one = [stage("lint-a", &["a"])];
    let two = [stage("lint-a", &["a", "b"]), stage("fmt-a", &["b"])];
    let flat = texts(&[("a", "a"), ("b", "a")]);
    let dirty = texts(&[("a", "BAD\n"), ("b", "BAD \nok\n")]);
    for (name, stages, initial, fixer) in [
        ("flip one", one.as_slice(), &flat, FLIP),
        ("cycle one", &one, &flat, CYCLE),
        ("flip two", &two, &flat, FLIP),
        ("grow one of two", &two, &dirty, GROW_B),
        ("settle two", &two, &dirty, apply_synthetic),
    ] {
        assert_eq!(
            converge(initial, stages, fixer),
            Ok(naive(initial, stages, fixer)),
            "{name}"
        );
    }
}

#[test]
fn a_fixer_must_return_exactly_the_files_it_was_given() {
    let stages = [stage("lint-a", &["a"])];
    let initial = texts(&[("a", "a"), ("b", "b")]);
    for (name, returned, error) in [
        (
            "a file is left out",
            texts(&[]),
            RunnerError::MissingFile {
                path: "a".to_owned(),
            },
        ),
        (
            "a file nobody asked for is changed",
            texts(&[("a", "a"), ("b", "changed")]),
            RunnerError::ToolOutput {
                detail: "fixer returned unrequested file \"b\"".to_owned(),
                tool_id: "lint-a".to_owned(),
            },
        ),
    ] {
        assert_eq!(
            run_convergence(
                &initial,
                &stages,
                MAX_COMPLETED_ROUNDS,
                &full_selection(&stages),
                |_, _, _, _| Ok(returned.clone()),
            ),
            Err(error),
            "{name}"
        );
    }
}

#[test]
fn a_failed_fixer_ends_the_rounds_before_the_next_stage() {
    let stages = [stage("lint-a", &["a"]), stage("lint-b", &["a"])];
    let failure = || RunnerError::ToolExecution {
        detail: "exit 2".to_owned(),
        tool_id: "lint-a".to_owned(),
    };
    let mut calls = Vec::new();
    let outcome = run_convergence(
        &texts(&[("a", "a")]),
        &stages,
        MAX_COMPLETED_ROUNDS,
        &full_selection(&stages),
        |index, _, _, _| {
            calls.push(index);
            Err(failure())
        },
    );
    assert_eq!(outcome, Err(failure()));
    assert_eq!(calls, [0]);
}

#[test]
fn the_state_digest_tells_file_states_apart() {
    let states = [
        texts(&[("a", "1"), ("b", "2")]),
        texts(&[("a", "2"), ("b", "1")]),
        texts(&[("a", "1b2")]),
        texts(&[("a", "1"), ("b", "")]),
        texts(&[("a", "1")]),
        texts(&[("b", "1")]),
        texts(&[("a1", "")]),
        texts(&[]),
    ];
    let digests: BTreeSet<[u8; 32]> = states.iter().map(state_digest).collect();
    assert_eq!(digests.len(), states.len());
}
