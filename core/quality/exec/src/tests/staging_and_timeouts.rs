use super::{fix, plan, run_plan, running, stage, step, temp};
use crate::engine::execute_on;
use crate::schema::FILES;
use crate::{Os, execute, spawn};
use alloc::collections::BTreeMap;
use core::time::Duration;
use dx_testing::fake_tool;
use std::ffi::OsString;
use std::{env, fs};

#[test]
fn context_and_tool_files_are_staged() {
    let root = temp("context");
    let config = root.join("taplo.toml");
    fs::write(&config, "cfg").expect("config");
    let schema = root.join("schema.json");
    fs::write(&schema, "s").expect("schema");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![
        fake_tool(),
        "check".to_owned(),
        "${scratch}/cfg/taplo.toml".to_owned(),
        "${scratch}/schema.json".to_owned(),
    ]))];
    only.tool_files = vec![(
        "cfg/taplo.toml".to_owned(),
        config.to_str().expect("utf8").to_owned(),
    )];
    let mut planned = plan(&root, &[("a.toml", "A")], vec![only]);
    drop(planned.context.insert(
        "schema.json".to_owned(),
        schema.to_str().expect("utf8").to_owned(),
    ));
    let capture = run_plan(&root, &planned);
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(
        run.code,
        Some(1i32),
        "both staged files hold lowercase text"
    );
}

#[test]
fn a_context_file_may_be_binary() {
    let root = temp("binary_context");
    let image = root.join("logo.png");
    fs::write(&image, [0x89, 0xFF]).expect("image");
    let mut only = stage(&["a.toml"], Some(fix("list", 24_000)));
    only.checks = Vec::new();
    let mut planned = plan(&root, &[("a.toml", "abc")], vec![only]);
    planned.max_rounds = 1;
    drop(planned.context.insert(
        "logo.png".to_owned(),
        image.to_str().expect("utf8").to_owned(),
    ));
    assert_eq!(
        run_plan(&root, &planned).changed,
        BTreeMap::from([("a.toml".to_owned(), "a.toml:3 logo.png:2".to_owned())])
    );
}

#[test]
fn a_tool_directory_is_staged_with_its_nested_files() {
    let root = temp("tool_dir");
    let nested = root.join("rules").join("nested");
    fs::create_dir_all(&nested).expect("rules");
    fs::write(nested.join("one.toml"), "cfg").expect("rule");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![
        fake_tool(),
        "check".to_owned(),
        "${scratch}/cfg/nested/one.toml".to_owned(),
    ]))];
    only.tool_files = vec![(
        "cfg".to_owned(),
        root.join("rules").to_str().expect("utf8").to_owned(),
    )];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "A")], vec![only]));
    assert_eq!(
        capture.runs[0].code,
        Some(1i32),
        "the staged file holds lowercase text"
    );
}

#[test]
fn a_missing_tool_file_names_the_tool_and_the_file() {
    let root = temp("missing_tool_file");
    let mut only = stage(&["a.toml"], None);
    only.tool_files = vec![(
        "cfg/gone.toml".to_owned(),
        root.join("gone").to_str().expect("utf8").to_owned(),
    )];
    let planned = plan(&root, &[("a.toml", "A")], vec![only]);
    let err =
        { execute(&planned, &root, &root, dx_test_wait::time_left(), None).expect_err("missing") };
    assert!(
        err.0
            .starts_with("fake: cannot stage tool file \"cfg/gone.toml\": "),
        "{}",
        err.0
    );
}

#[test]
fn a_source_that_is_missing_or_not_utf8_is_named() {
    for (name, bytes, context, message) in [
        ("missing", None, false, "cannot read \"b.toml\": "),
        ("binary", Some([0xFF]), false, "\"b.toml\" is not UTF-8: "),
        (
            "missing context",
            None,
            true,
            "cannot read context \"b.toml\": ",
        ),
    ] {
        let root = temp("bad_source");
        let path = root.join("b.toml");
        if let Some(bytes) = bytes {
            fs::write(&path, bytes).expect("source");
        }
        let mut planned = plan(&root, &[("a.toml", "A")], vec![stage(&["a.toml"], None)]);
        let inputs = if context {
            &mut planned.context
        } else {
            &mut planned.sources
        };
        drop(inputs.insert("b.toml".to_owned(), path.to_str().expect("utf8").to_owned()));
        let err = execute(&planned, &root, &root, dx_test_wait::time_left(), None)
            .expect_err("bad source");
        assert!(err.0.starts_with(message), "{name}: {}", err.0);
    }
}

#[test]
fn a_fixer_reads_the_tool_files_of_its_stage() {
    let root = temp("fix_tool_file");
    let config = root.join("cfg.toml");
    fs::write(&config, "from the config").expect("config");
    let mut fixer = fix("copy", 24_000);
    fixer.command = running(vec![
        fake_tool(),
        "copy".to_owned(),
        "${scratch}/cfg.toml".to_owned(),
        FILES.to_owned(),
    ]);
    let mut only = stage(&["a.toml"], Some(fixer));
    only.tool_files = vec![(
        "cfg.toml".to_owned(),
        config.to_str().expect("utf8").to_owned(),
    )];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "A")], vec![only]));
    assert_eq!(capture.changed["a.toml"], "from the config");
}

#[test]
fn a_hung_tool_times_out() {
    let root = temp("timeout");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![fake_tool(), "sleep".to_owned()]))];
    let planned = plan(&root, &[("a.toml", "A")], vec![only]);
    let err =
        { execute(&planned, &root, &root, Duration::from_millis(50), None).expect_err("timeout") };
    assert_eq!(
        err.0,
        format!(
            "fake: spawn: {} on a.toml: tool timed out after 0s",
            fake_tool()
        )
    );
}

#[test]
fn a_tool_that_times_out_keeps_what_it_printed() {
    let root = temp("timeout_output");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![
        fake_tool(),
        "report_and_sleep".to_owned(),
        FILES.to_owned(),
    ]))];
    let planned = plan(&root, &[("a.toml", "A")], vec![only]);
    let err = execute(&planned, &root, &root, Duration::from_secs(2), None).expect_err("timeout");
    assert!(
        err.0
            .ends_with("tool timed out after 2s; last output:\nchecking the first file"),
        "{}",
        err.0
    );
}

#[test]
fn an_argv_over_the_windows_limit_is_refused_before_the_tool_starts() {
    for (os, limit, starts) in [
        (Os::Windows, Some(8), false),
        (Os::Windows, Some(32_000), true),
        (Os::Windows, None, true),
        (Os::Linux, Some(8), true),
        (Os::Macos, Some(8), true),
    ] {
        let root = temp("argv_limit");
        let marker = root.join("started");
        let mut only = stage(&["a.toml"], None);
        let mut long = running(vec![
            fake_tool(),
            "copy".to_owned(),
            FILES.to_owned(),
            marker.to_str().expect("utf8").to_owned(),
        ]);
        long.argv_limit = limit;
        only.checks = vec![step(long)];
        let planned = plan(&root, &[("a.toml", "A")], vec![only]);
        let got = execute_on(os, &planned, &root, &root, dx_test_wait::time_left(), None);
        assert_eq!(marker.exists(), starts, "{os:?} {limit:?}");
        match got {
            Ok(_) => assert!(starts, "{os:?} {limit:?}"),
            Err(err) => {
                assert!(!starts, "{os:?} {limit:?}: {}", err.0);
                assert!(
                    err.0
                        .starts_with("fake: selection too large for one fake spawn: "),
                    "{}",
                    err.0
                );
            }
        }
    }
}

#[test]
fn a_failed_run_leaves_no_scratch_behind() {
    let root = temp("leak");
    let parent = root.join("parent");
    fs::create_dir_all(&parent).expect("parent");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![fake_tool(), "sleep".to_owned()]))];
    let planned = plan(&root, &[("a.toml", "A")], vec![only]);
    let _err =
        execute(&planned, &root, &parent, Duration::from_millis(50), None).expect_err("timeout");
    let left: Vec<_> = fs::read_dir(&parent).expect("read").collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_run_ends_the_grandchild_that_holds_stdout_open() {
    let root = temp("tree");
    let argv = [OsString::from(fake_tool()), OsString::from("orphan")];
    let env: Vec<(OsString, OsString)> = env::var_os("SystemRoot")
        .map(|value| (OsString::from("SystemRoot"), value))
        .into_iter()
        .collect();
    let out = spawn::run(&argv, &root, &env, dx_test_wait::time_left()).expect("run");
    assert_eq!(out.exit, Ok(0));
}

#[test]
fn a_program_that_does_not_exist_fails_the_stage() {
    let root = temp("missing_program");
    let program = root.join("absent-tool");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![
        program.to_str().expect("utf8").to_owned(),
        FILES.to_owned(),
    ]))];
    let planned = plan(&root, &[("a.toml", "A")], vec![only]);
    let err = execute(&planned, &root, &root, dx_test_wait::time_left(), None)
        .expect_err("missing program");
    assert!(err.0.starts_with("fake: spawn: "), "{}", err.0);
}

#[test]
fn a_tool_file_that_is_also_a_source_holds_the_text_of_the_round() {
    let root = temp("config_source");
    let config = root.join("cfg.toml");
    fs::write(&config, "low").expect("config");
    let mut only = stage(&["cfg.toml"], Some(fix("upper", 24_000)));
    only.tool_files = vec![(
        "cfg.toml".to_owned(),
        config.to_str().expect("utf8").to_owned(),
    )];
    let capture = run_plan(&root, &plan(&root, &[("cfg.toml", "low")], vec![only]));
    let codes: Vec<Option<i32>> = capture.runs.iter().map(|run| run.code).collect();
    assert_eq!(capture.changed["cfg.toml"], "LOW");
    assert_eq!(codes, [Some(1i32), Some(0i32)]);
}
