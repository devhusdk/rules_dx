use super::{Unrecognized, read, unnamed};
use dx_exec_core::common::read_output_events;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

fn found(rows: &[(&str, &[&str])]) -> Unrecognized {
    rows.iter()
        .map(|(kind, paths)| {
            (
                (*kind).to_owned(),
                paths.iter().map(|path| (*path).to_owned()).collect(),
            )
        })
        .collect()
}

#[test]
fn the_files_of_two_targets_of_one_rule_are_joined() {
    let dir = dx_test_scratch::tempdir("dx-exec-quality-");
    let mut lines = Vec::new();
    for (label, text) in [
        ("//a:a", "perl_binary\ta/a.pl\na/no-kind.pl\n"),
        ("//b:b", "perl_binary\tb/b.pl\njs_library\tb/b.js\n"),
    ] {
        let set = label.trim_start_matches("//").replace(':', "-");
        let file = dir.path().join(format!("{set}.txt"));
        fs::write(&file, text).expect("list file");
        lines.push(
            serde_json::json!({
                "id": {"namedSet": {"id": set}},
                "namedSetOfFiles": {"files": [{"uri": format!("file://{}", file.display())}]},
            })
            .to_string(),
        );
        lines.push(
            serde_json::json!({
                "id": {"targetCompleted": {"label": label, "aspect": "//q:a.bzl%real_lint_aspect"}},
                "completed": {"success": true, "outputGroup": [{"name": "dx_unrecognized", "fileSets": [{"id": set}]}]},
            })
            .to_string(),
        );
    }
    let bep = dir.path().join("events.bin");
    fs::write(
        &bep,
        dx_bep_testing::encode_stream(&lines.join("\n")).expect("encode"),
    )
    .expect("bep");
    assert_eq!(
        read(
            &read_output_events(&bep).expect("events"),
            &dx_bep::Foreign::default(),
            dir.path(),
        )
        .expect("read"),
        found(&[
            ("js_library", &["b/b.js"]),
            ("perl_binary", &["a/a.pl", "b/b.pl"]),
        ])
    );
}

#[test]
fn a_file_that_another_target_checked_or_a_phase_named_is_left_out() {
    let files = found(&[
        ("js_library", &["a.js"]),
        ("perl_binary", &["a.pl", "b.pl"]),
    ]);
    let checked = BTreeMap::from([
        ("a.js".to_owned(), [0u8; 32]),
        ("a.pl".to_owned(), [0u8; 32]),
    ]);
    let mut named = BTreeSet::new();
    assert_eq!(
        unnamed(&files, &checked, &mut named),
        vec![("perl_binary".to_owned(), vec!["b.pl".to_owned()])]
    );
    assert_eq!(unnamed(&files, &checked, &mut named), Vec::new());
}
