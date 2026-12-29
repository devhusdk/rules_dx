use super::run::*;
use dx_testing::cli::strings;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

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
        &[],
        &options,
        Path::new("/o/corpus"),
        Path::new("/w/artifacts"),
    );
    assert_eq!(
        args,
        strings(&[
            "/o/corpus",
            "-max_total_time=60",
            "-artifact_prefix=/w/artifacts/",
            "-fork=3",
        ])
    );
}

#[test]
fn go_fuzzes_the_named_target() {
    let options = parse_options(&strings(&["--time", "4"])).expect("options");
    let args = fuzz_args(
        Engine::Go,
        "FuzzX",
        &[],
        &options,
        Path::new("/o/corpus"),
        Path::new("/c"),
    );
    assert_eq!(
        args,
        strings(&[
            "-test.fuzz=^FuzzX$",
            "-test.run=^$",
            "-test.fuzztime=4s",
            "-test.fuzzcachedir=/o/corpus",
        ])
    );
}

#[test]
fn an_unset_go_target_is_the_only_listed_fuzz_function() {
    for (listing, want) in [
        ("FuzzParse\n", Ok("FuzzParse".to_owned())),
        ("setting up\r\nFuzzParse\r\n", Ok("FuzzParse".to_owned())),
        (
            "",
            Err("fuzz runner: the test has no Fuzz function; add one to srcs".to_owned()),
        ),
        (
            "FuzzLength\nFuzzParse\n",
            Err("fuzz runner: the test has 2 Fuzz functions; set target to one of FuzzLength, FuzzParse".to_owned()),
        ),
    ] {
        assert_eq!(only_fuzz_function(listing), want, "{listing:?}");
    }
}

#[test]
fn libfuzzer_failures_keep_one_crash_prefix_and_slow_units_are_no_crash() {
    let name = |artifact: &str| crash_name(OsStr::new(artifact)).map(OsString::into_string);
    assert_eq!(name("crash-ab12"), Some(Ok("crash-ab12".to_owned())));
    assert_eq!(
        name("timeout-ab12"),
        Some(Ok("crash-timeout-ab12".to_owned()))
    );
    assert_eq!(name("oom-ab12"), Some(Ok("crash-oom-ab12".to_owned())));
    assert_eq!(name("leak-ab12"), Some(Ok("crash-leak-ab12".to_owned())));
    assert_eq!(name("ab12"), Some(Ok("crash-ab12".to_owned())));
    assert_eq!(name("slow-unit-ab12"), None);
}

#[test]
fn seeds_land_in_the_corpus_under_out_that_the_next_run_reuses() {
    let scratch = dx_test_scratch::tempdir("dx-fuzz-kept-corpus-");
    let out = scratch.path().join("out");
    let seeds = scratch.path().join("seeds");
    fs::create_dir_all(&seeds).expect("seeds");
    fs::write(seeds.join("seed-1"), "x").expect("seed");
    let bin = scratch.path().join("absent");
    let code = main_end(&strings(&[
        "libfuzzer",
        &bin.display().to_string(),
        "--out",
        &out.display().to_string(),
        "--corpus",
        &seeds.display().to_string(),
    ]))
    .code;
    assert_eq!(code, 127i32);
    assert_eq!(
        fs::read_to_string(out.join("corpus").join("seed-1")).expect("kept seed"),
        "x"
    );
}

#[test]
fn seeding_from_the_kept_corpus_leaves_its_files_whole() {
    let scratch = dx_test_scratch::tempdir("dx-fuzz-own-corpus-");
    let out = scratch.path().join("out");
    let corpus = out.join("corpus");
    fs::create_dir_all(&corpus).expect("corpus");
    fs::write(corpus.join("seed-1"), "x").expect("seed");
    let bin = scratch.path().join("absent");
    let code = main_end(&strings(&[
        "libfuzzer",
        &bin.display().to_string(),
        "--out",
        &out.display().to_string(),
        "--corpus",
        &corpus.display().to_string(),
    ]))
    .code;
    assert_eq!(code, 127i32);
    assert_eq!(
        fs::read_to_string(corpus.join("seed-1")).expect("kept seed"),
        "x"
    );
}

#[test]
fn repro_replays_the_file() {
    assert_eq!(
        repro_args(Engine::Jazzer, "a.B", &[], Path::new("/r")).expect("args"),
        strings(&["--target_class=a.B", "/r"])
    );
    assert_eq!(
        repro_args(Engine::Go, "FuzzX", &[], Path::new("/r")).expect("args"),
        strings(&["-test.run=^FuzzX$"])
    );
}

#[test]
fn crowbar_repro_reads_the_seed_file_and_keeps_the_program_args() {
    let scratch = dx_test_scratch::tempdir("dx-crowbar-seed-");
    let file = scratch.path().join("seed");
    fs::write(&file, "123\n").expect("write");
    for (program, want) in [
        (vec![], vec!["-s", "123", "-r", "500"]),
        (vec!["-r", "200"], vec!["-s", "123", "-r", "200"]),
        (vec!["-r200", "-v"], vec!["-s", "123", "-r", "200", "-v"]),
        (vec!["--repeat", "7"], vec!["-s", "123", "-r", "7"]),
        (vec!["--repeat=7"], vec!["-s", "123", "-r", "7"]),
    ] {
        assert_eq!(
            repro_args(Engine::Crowbar, "", &strings(&program), &file),
            Ok(strings(&want)),
            "{program:?}"
        );
    }
}

#[test]
fn crowbar_repro_fails_when_the_seed_file_is_unreadable() {
    let scratch = dx_test_scratch::tempdir("dx-crowbar-seed-");
    let missing = scratch.path().join("absent");
    let (code, message) =
        repro_args(Engine::Crowbar, "", &[], &missing).expect_err("unreadable seed");
    assert_eq!(code, 1i32);
    assert!(
        message.contains(&missing.display().to_string()),
        "{message}"
    );
}

#[test]
fn crowbar_rejects_args_it_would_take_for_a_crash() {
    for args in [
        vec!["-s"],
        vec!["--seed"],
        vec!["-i"],
        vec!["--infinite"],
        vec!["input"],
        vec!["-r"],
        vec!["-r", "0"],
        vec!["--repeat=x"],
    ] {
        let (code, message) = crowbar_program(&strings(&args)).expect_err("rejected");
        assert_eq!(code, 2i32, "{args:?}");
        assert!(message.contains(args[0]), "{message}");
    }
}

#[test]
fn program_args_are_split_from_the_runner_options() {
    let args = strings(&[
        "--program-args",
        "--out",
        "x",
        "--end-program-args",
        "--time",
        "5",
    ]);
    assert_eq!(
        split_program_args(&args),
        Ok((
            strings(&["--out", "x"]).as_slice(),
            strings(&["--time", "5"]).as_slice()
        ))
    );
    let plain = strings(&["--time", "5"]);
    assert_eq!(split_program_args(&plain), Ok((&[][..], plain.as_slice())));
    assert_eq!(
        split_program_args(&strings(&["--program-args", "-v"])),
        Err(USAGE.to_owned())
    );
}

#[test]
fn program_args_come_before_the_flags_of_the_runner_and_after_the_corpus() {
    let options = parse_options(&strings(&["--runs", "10"])).expect("options");
    let corpus = Path::new("/o/corpus");
    let crashes = Path::new("/w");
    assert_eq!(
        fuzz_args(
            Engine::Jazzer,
            "a.B",
            &strings(&["-max_len=9", "seeds"]),
            &options,
            corpus,
            crashes
        ),
        strings(&[
            "--target_class=a.B",
            "/o/corpus",
            "-max_len=9",
            "seeds",
            "-runs=10",
            "-artifact_prefix=/w/"
        ])
    );
    assert_eq!(
        fuzz_args(
            Engine::Go,
            "FuzzX",
            &strings(&["-test.v", "--", "-test.run=x"]),
            &options,
            corpus,
            crashes
        ),
        strings(&[
            "-test.v",
            "-test.fuzz=^FuzzX$",
            "-test.run=^$",
            "-test.fuzztime=10x",
            "-test.fuzzcachedir=/o/corpus",
            "--",
            "-test.run=x"
        ])
    );
}

#[test]
fn a_repro_keeps_the_program_flags_but_not_its_corpus_directories() {
    assert_eq!(
        repro_args(
            Engine::Libfuzzer,
            "",
            &strings(&["-max_len=9", "seeds"]),
            Path::new("/r")
        ),
        Ok(strings(&["-max_len=9", "/r"]))
    );
    assert_eq!(
        repro_args(Engine::Go, "FuzzX", &strings(&["-test.v"]), Path::new("/r")),
        Ok(strings(&["-test.v", "-test.run=^FuzzX$"]))
    );
}

#[test]
fn a_file_argument_becomes_absolute() {
    let resolve = |arg: &str| {
        resolve_file_arg(arg, |value| {
            (value == "a/x.dict").then(|| PathBuf::from("/r/a/x.dict"))
        })
    };
    assert_eq!(resolve("a/x.dict"), "/r/a/x.dict");
    assert_eq!(resolve("-dict=a/x.dict"), "-dict=/r/a/x.dict");
    for kept in ["-max_len=9", "-test.v", "k=a/x.dict", "", "-dict="] {
        assert_eq!(resolve(kept), kept);
    }
}

#[test]
fn crowbar_takes_no_fuzz_flags_of_its_own() {
    let options = parse_options(&[]).expect("options");
    let args = fuzz_args(
        Engine::Crowbar,
        "",
        &[],
        &options,
        Path::new("/w"),
        Path::new("/c"),
    );
    assert!(args.is_empty(), "{args:?}");
}

#[test]
fn go_rejects_a_seed_corpus_before_fuzzing() {
    let scratch = dx_test_scratch::tempdir("dx-fuzz-corpus-");
    let out = scratch.path().join("out");
    let seeds = scratch.path().join("seeds");
    fs::create_dir_all(&seeds).expect("seeds");
    let bin = scratch.path().join("absent");
    let code = main_end(&strings(&[
        "go",
        &bin.display().to_string(),
        "FuzzX",
        "--out",
        &out.display().to_string(),
        "--corpus",
        &seeds.display().to_string(),
    ]))
    .code;
    assert_eq!(code, 2i32);
}

#[test]
fn fuzzing_without_out_is_a_usage_error_that_requires_out() {
    let scratch = dx_test_scratch::tempdir("dx-fuzz-no-out-");
    let bin = scratch.path().join("absent");
    let code = main_end(&strings(&["libfuzzer", &bin.display().to_string()])).code;
    assert_eq!(code, 2i32);
    assert!(USAGE.contains("_run -- --out <dir> "), "{USAGE}");
    assert!(!USAGE.contains("[--out"), "{USAGE}");
    assert!(USAGE.contains("_run -- --repro <file>"), "{USAGE}");
}

#[test]
fn libfuzzer_engines_run_a_fixed_count_from_a_fixed_seed() {
    let options = parse_options(&strings(&["--runs", "1000", "--seed", "7"])).expect("options");
    let corpus = Path::new("/o/corpus");
    let artifacts = Path::new("/w/artifacts");
    assert_eq!(
        fuzz_args(Engine::Libfuzzer, "", &[], &options, corpus, artifacts),
        strings(&[
            "/o/corpus",
            "-runs=1000",
            "-seed=7",
            "-artifact_prefix=/w/artifacts/"
        ])
    );
    assert_eq!(
        fuzz_args(Engine::Jazzer, "a.B", &[], &options, corpus, artifacts),
        strings(&[
            "--target_class=a.B",
            "/o/corpus",
            "-runs=1000",
            "-seed=7",
            "-artifact_prefix=/w/artifacts/"
        ])
    );
    assert_eq!(
        fuzz_args(Engine::Dotnet, "/t.dll", &[], &options, corpus, artifacts),
        strings(&[
            "--target_path=/t.dll",
            "/o/corpus",
            "-runs=1000",
            "-seed=7",
            "-artifact_prefix=/w/artifacts/"
        ])
    );
}

#[test]
fn go_counts_iterations_when_runs_are_given() {
    let options = parse_options(&strings(&["--runs", "1000"])).expect("options");
    let args = fuzz_args(
        Engine::Go,
        "FuzzX",
        &[],
        &options,
        Path::new("/o/corpus"),
        Path::new("/c"),
    );
    assert_eq!(
        args,
        strings(&[
            "-test.fuzz=^FuzzX$",
            "-test.run=^$",
            "-test.fuzztime=1000x",
            "-test.fuzzcachedir=/o/corpus",
        ])
    );
}

#[test]
fn time_and_runs_together_are_a_usage_error() {
    assert_eq!(
        parse_options(&strings(&["--time", "5", "--runs", "10"])),
        Err(USAGE.to_owned())
    );
}

#[cfg(unix)]
fn crowbar_run_ending_in(body: &str) -> (End, Vec<String>) {
    let scratch = dx_test_scratch::tempdir("dx-crowbar-signal-");
    let out = scratch.path().join("out");
    let bin = scratch.path().join("fuzz");
    dx_testing::executable_script(&bin, body);
    let end = main_end(&strings(&[
        "crowbar",
        &bin.display().to_string(),
        "--out",
        &out.display().to_string(),
    ]));
    let crashes = fs::read_dir(&out)
        .expect("out")
        .map(|entry| entry.expect("entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| name != "corpus")
        .collect();
    (end, crashes)
}

#[cfg(unix)]
#[test]
fn an_interrupted_program_stops_the_run_and_records_no_crash() {
    assert_eq!(
        crowbar_run_ending_in("kill -INT $$"),
        (
            End {
                code: 130,
                signal: Some(2)
            },
            Vec::new()
        )
    );
}

#[cfg(unix)]
#[test]
fn a_killed_crowbar_program_is_no_crash() {
    assert_eq!(
        crowbar_run_ending_in("kill -KILL $$"),
        (
            End {
                code: 137,
                signal: None
            },
            Vec::new()
        )
    );
}

#[test]
fn a_caught_interrupt_still_stops_the_run() {
    use dx_process_core::lifecycle::Exit;
    assert_eq!(stop_signal(Some(2), Exit::Code(0)), Some(2));
    assert_eq!(stop_signal(None, Exit::Signal(15)), Some(15));
    assert_eq!(stop_signal(None, Exit::Signal(6)), None);
    assert_eq!(stop_signal(None, Exit::Code(77)), None);
}

#[test]
fn go_rejects_a_seed_before_fuzzing() {
    let scratch = dx_test_scratch::tempdir("dx-fuzz-go-seed-");
    let out = scratch.path().join("out");
    let bin = scratch.path().join("absent");
    let code = main_end(&strings(&[
        "go",
        &bin.display().to_string(),
        "FuzzX",
        "--out",
        &out.display().to_string(),
        "--seed",
        "1",
    ]))
    .code;
    assert_eq!(code, 2i32);
    assert!(!out.exists(), "{}", out.display());
}

fn crowbar_seeds(
    program: &[&str],
    options: &Options,
    crash_at: i64,
) -> (Result<i32, Failure>, Vec<String>) {
    let scratch = dx_test_scratch::tempdir("dx-crowbar-rounds-");
    let program = crowbar_program(&strings(program)).expect("program");
    let seeds = std::cell::RefCell::new(Vec::new());
    let spawn = |args: Vec<String>, _cwd: Option<&Path>| -> Result<i32, Failure> {
        let seed = args[1].clone();
        let status = if seed == crash_at.to_string() { 3 } else { 0 };
        seeds.borrow_mut().push(seed);
        Ok(status)
    };
    let result = crowbar_rounds(&spawn, &program, options, scratch.path());
    if result == Ok(3) {
        let name = format!("{crash_at:016x}");
        assert_eq!(
            fs::read_to_string(scratch.path().join(name)).expect("seed file"),
            crash_at.to_string()
        );
    }
    (result, seeds.into_inner())
}

#[test]
fn crowbar_walks_the_seeds_from_the_given_one_for_the_given_runs() {
    let options = parse_options(&strings(&["--runs", "1001", "--seed", "40"])).expect("options");
    assert_eq!(
        crowbar_seeds(&[], &options, -1),
        (Ok(0), strings(&["40", "41", "42"]))
    );
    assert_eq!(
        crowbar_seeds(&[], &options, 41),
        (Ok(3), strings(&["40", "41"]))
    );
    assert_eq!(
        crowbar_seeds(&["-r", "1001"], &options, -1),
        (Ok(0), strings(&["40"]))
    );
    for seed in [
        vec!["-s", "7"],
        vec!["-s7"],
        vec!["--seed", "7"],
        vec!["--seed=7"],
    ] {
        assert_eq!(
            crowbar_seeds(&seed, &options, 41),
            (Ok(3), strings(&["40", "41"])),
            "{seed:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_repro_runs_the_program_only_on_a_file_it_can_read() {
    let scratch = dx_test_scratch::tempdir("dx-fuzz-repro-");
    let bin = scratch.path().join("fuzz");
    dx_testing::executable_script(&bin, "exit 0");
    let file = scratch.path().join("crash");
    fs::write(&file, b"input").expect("input");
    for (repro, code) in [
        (file, 0),
        (scratch.path().join("missing"), 1),
        (scratch.path().to_path_buf(), 1),
    ] {
        let end = main_end(&strings(&[
            "libfuzzer",
            &bin.display().to_string(),
            "--repro",
            &repro.display().to_string(),
        ]));
        assert_eq!(end.code, code, "{}", repro.display());
    }
}
