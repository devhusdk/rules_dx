use super::{plan, run_plan, running, stage, step, temp};
use crate::engine::file_units;
use crate::quoted_parent_dirs;
use crate::schema::{FILE_DIRS, FILES, FILES_JOINED, SCRATCH};
use dx_testing::fake_tool;
use std::path::{MAIN_SEPARATOR, Path};

#[test]
fn a_check_budget_splits_the_check_into_batches_in_path_order() {
    let root = temp("check_batches");
    let mut only = stage(&["c.toml", "a.toml", "b.toml"], None);
    only.check_budget = Some(0);
    only.per_file_on_failure = true;
    let capture = run_plan(
        &root,
        &plan(
            &root,
            &[("a.toml", "a"), ("b.toml", "B"), ("c.toml", "c")],
            vec![only],
        ),
    );
    let sep = MAIN_SEPARATOR;
    let runs: Vec<(Vec<String>, Option<i32>, bool)> = capture
        .runs
        .iter()
        .map(|run| (run.args.clone(), run.code, run.optional))
        .collect();
    let batch = |rel: &str, code: i32| {
        (
            vec!["check".to_owned(), format!("{SCRATCH}{sep}{rel}")],
            Some(code),
            false,
        )
    };
    assert_eq!(
        runs,
        vec![
            batch("a.toml", 1i32),
            batch("b.toml", 0i32),
            batch("c.toml", 1i32)
        ]
    );
}

#[test]
fn file_dirs_expand_to_the_parents_of_each_spawn() {
    let root = temp("file_dirs");
    let mut only = stage(&["a/x.toml", "a/y.toml", "b.toml"], None);
    only.checks = vec![step(running(vec![
        fake_tool(),
        "args".to_owned(),
        format!("src = [{FILE_DIRS}]"),
        FILES.to_owned(),
    ]))];
    let texts = [("a/x.toml", "x"), ("a/y.toml", "y"), ("b.toml", "b")];
    let sep = MAIN_SEPARATOR;
    let scratch = |rel: &str| format!("{SCRATCH}{sep}{}", rel.replace('/', &sep.to_string()));
    let whole = run_plan(&root, &plan(&root, &texts, vec![only]));
    let [ref run] = *whole.runs.as_slice() else {
        panic!("one run: {:?}", whole.runs)
    };
    assert_eq!(
        run.args,
        vec![
            "args".to_owned(),
            format!("src = ['{SCRATCH}', '{}']", scratch("a")),
            scratch("a/x.toml"),
            scratch("a/y.toml"),
            scratch("b.toml"),
        ]
    );
}

#[test]
fn joined_files_expand_inside_one_element_with_their_separator() {
    let root = temp("files_joined");
    let mut only = stage(&["a.toml", "b.toml"], None);
    only.checks = vec![step(running(vec![
        fake_tool(),
        "args".to_owned(),
        format!("--input={FILES_JOINED},}}!"),
    ]))];
    let texts = [("a.toml", "a"), ("b.toml", "b")];
    let capture = run_plan(&root, &plan(&root, &texts, vec![only]));
    let sep = MAIN_SEPARATOR;
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    assert_eq!(
        run.args,
        vec![
            "args".to_owned(),
            format!("--input={SCRATCH}{sep}a.toml,{SCRATCH}{sep}b.toml!"),
        ]
    );
}

#[test]
fn a_file_counts_its_listed_directory_against_the_budget() {
    let file = "/r/a/x.toml";
    let alone = file.len() + 1;
    assert_eq!(file_units(file, false), (alone, alone));
    let listed = alone + "'/r/a', ".len() + 1;
    assert_eq!(file_units(file, true), (listed, listed));
}

#[test]
fn quoted_parent_dirs_are_sorted_unique_and_literal_unless_quoted() {
    let files = [
        Path::new("/s/it's \"q\"/w.py"),
        Path::new("/s/b/x.py"),
        Path::new("top.py"),
        Path::new("/s/b/z.py"),
    ];
    assert_eq!(
        quoted_parent_dirs(files),
        Some(r#"'/s/b', "/s/it's \"q\"""#.to_owned())
    );
    assert_eq!(quoted_parent_dirs([Path::new("top.py")]), None);
}

#[test]
fn a_check_budget_keeps_files_that_fit_in_one_spawn() {
    let root = temp("check_one_batch");
    let mut only = stage(&["a.toml", "b.toml"], None);
    only.check_budget = Some(24_000);
    let capture = run_plan(
        &root,
        &plan(&root, &[("a.toml", "a"), ("b.toml", "B")], vec![only]),
    );
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    assert_eq!(run.args.len(), 3usize);
}
