use super::*;

fn phase(name: &str, exit_code: i32) -> Value {
    json!({"event": "phase_finished", "phase": name, "exit_code": exit_code})
}

fn labels(label: &str) -> Vec<String> {
    vec![label.to_owned()]
}

fn saved(root: &Path, key: &str) -> Unverified {
    let blob = LocalBaselineStore::new(root)
        .load(key)
        .expect("loads")
        .expect("saved");
    Baseline::decode(&blob).expect("decodes").unverified
}

#[test]
fn each_finished_phase_saves_a_baseline_that_the_final_save_replaces() {
    let selected = Unverified::from([
        (TESTS.to_owned(), labels("//a:t")),
        (COVERAGE_TESTS.to_owned(), labels("//a:c")),
        (FORMAT.to_owned(), labels("//a:lib")),
        (LINT.to_owned(), labels("//a:lib")),
        (TYPECHECK.to_owned(), labels("//a:lib")),
        (GENERATE.to_owned(), labels("//a")),
    ]);
    let passed = json!({"event": "test_outcome", "target": "//a:t", "outcome": "passed"});
    let quality = [
        phase("generate", 0),
        phase("format", 0),
        phase("lint", 0),
        phase("typecheck", 0),
    ];
    let cut_after_test: Vec<Value> = quality
        .iter()
        .cloned()
        .chain([passed, phase("test", 0)])
        .collect();
    let mut lint_failed = cut_after_test.clone();
    lint_failed[2] = phase("lint", 1);
    lint_failed.push(phase("coverage", 0));
    let mut green = cut_after_test.clone();
    green.push(phase("coverage", 0));
    let mut repeated = cut_after_test.clone();
    repeated.push(phase("lint", 0));
    let cases = [
        (
            "cut after test",
            cut_after_test,
            Unverified::from([(COVERAGE_TESTS.to_owned(), labels("//a:c"))]),
            true,
        ),
        (
            "unchanged after a repeated phase",
            repeated,
            Unverified::from([(COVERAGE_TESTS.to_owned(), labels("//a:c"))]),
            false,
        ),
        (
            "lint exited 1",
            lint_failed,
            Unverified::from([(LINT.to_owned(), labels("//a:lib"))]),
            true,
        ),
        ("green", green, Unverified::new(), true),
    ];
    for (name, events, checkpointed, rewrites) in cases {
        let dir = repo();
        let root = dir.path();
        write(root, "a/a.txt", "changed\n").unwrap();
        let invocation =
            args::parse(&cli::strings(&["check", "--coverage", "--affected"])).expect("parses");
        seed_baseline(root, &invocation);
        let mut plain = invocation.clone();
        plain.coverage = false;
        let runner = GitRunner::new(&[&graph(), &graph(), &graph(), &graph()]);
        let cached = PersistentGraphQuery::new(&runner);
        let (_plan, pending) =
            resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
        let mut pending = pending.expect("head state");
        pending.selected = selected.clone();
        let keys = pending.keys.clone();
        assert!(keys.contains(&baseline_key_of(&plain)), "{name}");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut on_phase = |phase: &str, record: &RunRecord| {
            checkpoint(
                &mut pending,
                phase,
                record,
                &invocation,
                root,
                &cached,
                &mut err,
            );
        };
        let mut observed = Observed::new(&mut out, &mut on_phase);
        let (last_event, earlier) = events.split_last().expect("events");
        for event in earlier {
            writeln!(observed, "{event}").expect("write");
        }
        let store = dx_path::state::affected_baseline_dir(root);
        for key in &keys {
            fs::remove_file(store.join(key)).expect("checkpoint saved");
        }
        writeln!(observed, "{last_event}").expect("write");
        let record = observed.into_record();
        let last = last_event["phase"].as_str().expect("phase");
        let left: usize = checkpointed.values().map(Vec::len).sum();
        assert_eq!(
            String::from_utf8_lossy(&err).lines().last(),
            Some(
                format!("dx: affected: baseline saved after {last}, {left} labels unverified")
                    .as_str()
            ),
            "{name}"
        );
        for key in &keys {
            if rewrites {
                assert_eq!(saved(root, key), checkpointed, "{name}: {key}");
            } else {
                assert!(!store.join(key).exists(), "{name}: {key}");
            }
        }
        save_baseline(0, Some(pending), &record, &mut err);
        for key in &keys {
            assert_eq!(saved(root, key), Unverified::new(), "{name}: {key}");
        }
    }
}

#[test]
fn a_wrapper_mismatch_after_a_checkpoint_still_reaches_the_saved_baseline() {
    let dir = repo();
    let root = dir.path();
    let invocation = args::parse(&cli::strings(&["check", "--affected"])).expect("parses");
    seed_baseline(root, &invocation);
    let runner = GitRunner::new(&[&graph(), &graph()]);
    let cached = PersistentGraphQuery::new(&runner);
    let (_plan, pending) =
        resolve_plan(&invocation, root, &cached, &mut Vec::new(), false).expect("plan");
    let mut pending = pending.expect("head state");
    let probed = BTreeMap::from([("build".to_owned(), "probed".to_owned())]);
    pending.head.rc.options.clone_from(&probed);
    let keys = pending.keys.clone();
    let options = |key: &str| {
        let blob = LocalBaselineStore::new(root)
            .load(key)
            .expect("loads")
            .expect("saved");
        Baseline::decode(&blob).expect("decodes").rc.options
    };
    let record = RunRecord::default();
    let mut err = Vec::new();
    checkpoint(
        &mut pending,
        "format",
        &record,
        &invocation,
        root,
        &cached,
        &mut err,
    );
    for key in &keys {
        assert_eq!(options(key), probed, "{key}");
    }
    poison(&mut pending);
    save_baseline(UNFINISHED, Some(pending), &record, &mut err);
    let poisoned = BTreeMap::from([("build".to_owned(), POISON.to_owned())]);
    for key in &keys {
        assert_eq!(options(key), poisoned, "{key}");
    }
}
