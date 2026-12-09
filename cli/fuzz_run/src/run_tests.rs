use super::run::*;
use std::fs;
use std::path::Path;

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn options_default_to_sixty_seconds() {
    let options = parse_options(&[]).expect("options");
    assert_eq!(options.seconds, "60");
    assert_eq!(options.out, None);
}

#[test]
fn options_read_every_flag() {
    let options = parse_options(&strings(&[
        "--time", "5", "--out", "o", "--jobs", "2", "--corpus", "c", "--repro", "r",
    ]))
    .expect("options");
    assert_eq!(options.seconds, "5");
    assert_eq!(options.out.as_deref(), Some("o"));
    assert_eq!(options.jobs.as_deref(), Some("2"));
    assert_eq!(options.corpus.as_deref(), Some("c"));
    assert_eq!(options.repro.as_deref(), Some("r"));
}

#[test]
fn an_unknown_flag_or_missing_value_is_a_usage_error() {
    assert_eq!(parse_options(&strings(&["--bogus"])), Err(USAGE.to_owned()));
    assert_eq!(parse_options(&strings(&["--time"])), Err(USAGE.to_owned()));
}

#[test]
fn libfuzzer_forks_when_jobs_are_given() {
    let options = parse_options(&strings(&["--jobs", "3"])).expect("options");
    let args = fuzz_args(
        Engine::Libfuzzer,
        "",
        &options,
        Path::new("/w"),
        Path::new("/w/artifacts"),
    );
    assert_eq!(args[0], "-max_total_time=60");
    assert_eq!(args[1], "-artifact_prefix=/w/artifacts/");
    assert_eq!(args[2], "-fork=3");
}

#[test]
fn go_fuzzes_the_named_target() {
    let options = parse_options(&strings(&["--time", "4"])).expect("options");
    let args = fuzz_args(
        Engine::Go,
        "FuzzX",
        &options,
        Path::new("/w"),
        Path::new("/c"),
    );
    assert_eq!(args[0], "-test.fuzz=^FuzzX$");
    assert_eq!(args[2], "-test.fuzztime=4s");
}

#[test]
fn repro_replays_the_file() {
    assert_eq!(
        repro_args(Engine::Jazzer, "a.B", Path::new("/r")).expect("args"),
        strings(&["--target_class=a.B", "/r"])
    );
    assert_eq!(
        repro_args(Engine::Go, "FuzzX", Path::new("/r")).expect("args"),
        strings(&["-test.run=^FuzzX$"])
    );
}

#[test]
fn crowbar_runs_five_hundred_cases_from_one_seed() {
    assert_eq!(crowbar_args("42\n"), strings(&["-s", "42", "-r", "500"]));
}

#[test]
fn crowbar_repro_reads_the_seed_file() {
    let scratch = dx_test_scratch::scratch("dx-crowbar-seed-").unwrap();
    let file = scratch.path().join("seed");
    fs::write(&file, "123").expect("write");
    let args = repro_args(Engine::Crowbar, "", &file).expect("args");
    assert_eq!(args, strings(&["-s", "123", "-r", "500"]));
}

#[test]
fn crowbar_repro_fails_when_the_seed_file_is_unreadable() {
    let scratch = dx_test_scratch::scratch("dx-crowbar-seed-").unwrap();
    let missing = scratch.path().join("absent");
    let error = repro_args(Engine::Crowbar, "", &missing).expect_err("unreadable seed");
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn crowbar_takes_no_fuzz_flags_of_its_own() {
    let options = parse_options(&[]).expect("options");
    let args = fuzz_args(
        Engine::Crowbar,
        "",
        &options,
        Path::new("/w"),
        Path::new("/c"),
    );
    assert!(args.is_empty(), "{args:?}");
}

#[test]
fn go_rejects_a_seed_corpus_before_fuzzing() {
    let scratch = dx_test_scratch::scratch("dx-fuzz-corpus-").unwrap();
    let out = scratch.path().join("out");
    let seeds = scratch.path().join("seeds");
    fs::create_dir_all(&seeds).expect("seeds");
    let bin = scratch.path().join("absent");
    let code = main_code(&strings(&[
        "go",
        &bin.display().to_string(),
        "FuzzX",
        "--out",
        &out.display().to_string(),
        "--corpus",
        &seeds.display().to_string(),
    ]));
    assert_eq!(code, 2i32);
}

#[test]
fn fuzzing_without_out_is_a_usage_error_that_requires_out() {
    let scratch = dx_test_scratch::scratch("dx-fuzz-no-out-").unwrap();
    let bin = scratch.path().join("absent");
    let code = main_code(&strings(&["libfuzzer", &bin.display().to_string()]));
    assert_eq!(code, 2i32);
    assert!(USAGE.contains("_run -- --out <dir> "), "{USAGE}");
    assert!(!USAGE.contains("[--out"), "{USAGE}");
    assert!(USAGE.contains("_run -- --repro <file>"), "{USAGE}");
}
