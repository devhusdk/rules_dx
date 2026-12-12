use super::BIN;
use crate::commands::{
    ARGV_BATCH_BUDGET, ArgTransport, Invocation, LAUNCHER_BATCH_BUDGET,
    LAUNCHER_COMMAND_LINE_LIMIT, WINDOWS_COMMAND_LINE_LIMIT, argv_budget, argv_cost,
    argv_limit_for, argv_sizes, buf_format_fix, is_batch_launcher, keep_sorted_fix,
    native_argv_limit, plan_batches, plan_batches_with_budget, plan_invocation_batches,
    plan_invocation_batches_with_budget, spotbugs_check, transport_for, windows_argv_limit,
};
use dx_path::host::Os;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

#[test]
fn batch_argv_counts_bytes_and_utf16_units() {
    assert_eq!(argv_sizes(OsStr::new("")), (0, 0));
    assert_eq!(argv_sizes(OsStr::new("abc")), (3, 3));
    assert_eq!(argv_sizes(OsStr::new("--mode")), (6, 6));
    assert_eq!(argv_sizes(OsStr::new("\u{e9}")), (2, 1));
    assert_eq!(argv_sizes(OsStr::new("\u{5b57}")), (3, 1));
    assert_eq!(argv_sizes(OsStr::new("\u{1f980}")), (4, 2));
}

fn batch_cost(head: &[OsString], batch: &[&Path]) -> (usize, usize) {
    let mut bytes = 0usize;
    let mut units = 0usize;
    for arg in head
        .iter()
        .map(OsString::as_os_str)
        .chain(batch.iter().map(|file| file.as_os_str()))
    {
        let (argument_bytes, argument_units) = argv_sizes(arg);
        bytes += argument_bytes + 1;
        units += argument_units + 1;
    }
    (bytes, units)
}

#[test]
fn batches_keep_input_order_under_a_small_budget() {
    let head = vec![
        OsString::from("/bin/tool"),
        OsString::from("--mode"),
        OsString::from("lint"),
    ];
    let owned: Vec<PathBuf> = (0..8)
        .map(|index| PathBuf::from(format!("/s/notes-{index}.txt")))
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let batches = plan_batches_with_budget(&head, &refs, 80);
    assert!(batches.len() > 1, "small budget forces batches");
    let roundtrip: Vec<&Path> = batches.iter().flatten().copied().collect();
    assert_eq!(roundtrip, refs);
    for batch in &batches {
        assert!(!batch.is_empty(), "{batch:?}");
        let (bytes, units) = batch_cost(&head, batch);
        assert!(bytes <= 80, "bytes {bytes} fit");
        assert!(units <= 80, "units {units} fit");
    }
}

#[test]
fn a_small_selection_stays_on_one_spawn() {
    let head = vec![OsString::from("/bin/tool")];
    let owned: Vec<PathBuf> = (0..3)
        .map(|index| PathBuf::from(format!("/s/notes-{index}.txt")))
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    assert_eq!(plan_batches(&head, &refs), vec![refs]);
}

#[test]
fn an_empty_selection_keeps_one_spawn() {
    let head = vec![OsString::from("/bin/tool")];
    let batches: Vec<Vec<&Path>> = plan_batches(&head, &[]);
    assert_eq!(batches.len(), 1);
    let actual = &batches[0];
    assert!(actual.is_empty(), "{actual:?}");
}

#[test]
fn an_oversized_file_travels_alone() {
    let head = vec![OsString::from("/bin/tool")];
    let big = PathBuf::from(format!("/s/{}.txt", "x".repeat(300)));
    let small = PathBuf::from("/s/a.txt");
    let refs = vec![big.as_path(), small.as_path()];
    let batches = plan_batches_with_budget(&head, &refs, 100);
    assert_eq!(batches.len(), 2);
    assert_eq!(batches[0], vec![big.as_path()]);
    assert_eq!(batches[1], vec![small.as_path()]);
}

#[test]
fn argv_budget_shrinks_behind_batch_launchers() {
    assert_eq!(
        argv_budget(OsStr::new("/bin/tool.bat")),
        LAUNCHER_BATCH_BUDGET
    );
    assert_eq!(
        argv_budget(OsStr::new("C:\\bin\\TOOL.CMD")),
        LAUNCHER_BATCH_BUDGET
    );
    assert_eq!(
        argv_budget(OsStr::new("C:\\bin\\tool.exe")),
        ARGV_BATCH_BUDGET
    );
    assert_eq!(argv_budget(OsStr::new("/bin/tool")), ARGV_BATCH_BUDGET);
    assert!(!is_batch_launcher(OsStr::new("/bin/bat")));
}

#[test]
fn windows_limit_is_tighter_for_launchers() {
    assert_eq!(
        windows_argv_limit(OsStr::new("tool.bat")),
        Some(LAUNCHER_COMMAND_LINE_LIMIT)
    );
    assert_eq!(
        windows_argv_limit(OsStr::new("tool.exe")),
        Some(WINDOWS_COMMAND_LINE_LIMIT)
    );
    const {
        assert!(ARGV_BATCH_BUDGET < WINDOWS_COMMAND_LINE_LIMIT);
        assert!(LAUNCHER_BATCH_BUDGET < LAUNCHER_COMMAND_LINE_LIMIT);
        assert!(LAUNCHER_COMMAND_LINE_LIMIT < WINDOWS_COMMAND_LINE_LIMIT);
    }
    assert_eq!(
        argv_limit_for(OsStr::new("tool"), Os::Windows),
        Some(WINDOWS_COMMAND_LINE_LIMIT)
    );
    assert_eq!(argv_limit_for(OsStr::new("tool"), Os::Linux), None);
    assert_eq!(argv_limit_for(OsStr::new("tool"), Os::Macos), None);
    assert_eq!(
        native_argv_limit(OsStr::new("tool")),
        argv_limit_for(OsStr::new("tool"), Os::host())
    );
}

#[test]
fn plan_batches_honours_launcher_budget() {
    let head = vec![OsString::from("/bin/tool.bat"), OsString::from("--check")];
    let owned: Vec<PathBuf> = (0..200)
        .map(|index| PathBuf::from(format!("/s/{index:04}-{}.txt", "p".repeat(60))))
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let batches = plan_batches(&head, &refs);
    assert!(batches.len() > 2, "launcher budget forces batches");
    let roundtrip: Vec<&Path> = batches.iter().flatten().copied().collect();
    assert_eq!(roundtrip, refs);
    for batch in &batches {
        let (bytes, units) = batch_cost(&head, batch);
        assert!(bytes <= LAUNCHER_BATCH_BUDGET, "bytes {bytes} fit");
        assert!(units <= LAUNCHER_BATCH_BUDGET, "units {units} fit");
    }
}

#[test]
fn file_independent_tools_batch() {
    for tool in [
        "actionlint",
        "keep_sorted",
        "typos",
        "lychee",
        "notebook_outputs",
        "ruff",
        "pydoclint",
        "buildifier",
        "deadnix",
        "xml_check",
        "selene",
    ] {
        assert_eq!(transport_for(tool), ArgTransport::Batched, "{tool}");
    }
    for tool in [
        "ty",
        "scalafix",
        "spotbugs",
        "fsharplint",
        "rustfmt",
        "clang_tidy",
        "staticcheck",
        "biome",
        "eslint",
    ] {
        assert_eq!(transport_for(tool), ArgTransport::Single, "{tool}");
    }
}

#[test]
fn batched_probe_spawns_deliver_every_byte() {
    let probe = dx_testing::process_probe();
    let session = dx_test_scratch::tempdir("dx-commands-");
    let ambient: Vec<(OsString, OsString)> = Vec::new();
    let env = crate::exec::hermetic_env(session.path(), &[], &ambient);
    let head = vec![probe.into_os_string(), OsString::from("--print-argv")];
    let owned: Vec<OsString> = (0..400)
        .map(|index| {
            OsString::from(format!(
                "--stderr-text=padded-{index:04}-{}",
                "n".repeat(100)
            ))
        })
        .collect();
    let file_refs: Vec<&Path> = owned.iter().map(Path::new).collect();
    let batches = plan_batches(&head, &file_refs);
    assert!(batches.len() > 1, "oversized selection splits");
    let mut delivered: Vec<String> = Vec::new();
    for batch in &batches {
        let mut argv = head.clone();
        argv.extend(batch.iter().map(|file| file.as_os_str().to_owned()));
        let mut bytes = 0usize;
        let mut units = 0usize;
        for arg in &argv {
            let (argument_bytes, argument_units) = argv_sizes(arg.as_os_str());
            bytes += argument_bytes + 1;
            units += argument_units + 1;
        }
        assert!(bytes <= ARGV_BATCH_BUDGET, "bytes {bytes} fit");
        assert!(units <= ARGV_BATCH_BUDGET, "units {units} fit");
        let out = crate::exec::spawn(&argv, session.path(), &env).expect("probe runs");
        assert_eq!(out.code, Some(0));
        let mut lines: Vec<String> = String::from_utf8(out.stdout)
            .expect("probe prints text")
            .split('\n')
            .map(str::to_owned)
            .collect();
        let _unused = lines.pop();
        delivered.extend(lines);
    }
    let mut expected: Vec<String> = Vec::new();
    for batch in &batches {
        expected.push("--print-argv".to_owned());
        expected.extend(batch.iter().map(|file| file.to_string_lossy().into_owned()));
    }
    assert_eq!(delivered, expected);
}

#[test]
fn probe_spawn_preserves_shell_metacharacters() {
    let probe = dx_testing::process_probe();
    let session = dx_test_scratch::tempdir("dx-commands-");
    let ambient: Vec<(OsString, OsString)> = Vec::new();
    let env = crate::exec::hermetic_env(session.path(), &[], &ambient);
    let tricky = vec![
        OsString::from("--stderr-text=with space"),
        OsString::from("--stderr-text=quote\"back\\slash'tick`dollar$"),
        OsString::from("--stderr-text=uni\u{e7}\u{f8}d\u{e9}-\u{5b57}-\u{1f980}"),
        OsString::from("--stderr-text="),
        OsString::from("--stderr-text=--mode"),
    ];
    let mut argv = vec![probe.into_os_string(), OsString::from("--print-argv")];
    argv.extend(tricky.clone());
    let out = crate::exec::spawn(&argv, session.path(), &env).expect("probe runs");
    assert_eq!(out.code, Some(0));
    assert_eq!(out.stderr, b"--mode");
    let mut lines: Vec<String> = String::from_utf8(out.stdout)
        .expect("probe prints text")
        .split('\n')
        .map(str::to_owned)
        .collect();
    let _unused = lines.pop();
    let expected: Vec<String> = core::iter::once("--print-argv".to_owned())
        .chain(tricky.iter().map(|arg| arg.to_string_lossy().into_owned()))
        .collect();
    assert_eq!(lines, expected);
}

#[test]
fn spotbugs_check_rejects_aux_jar_that_cannot_be_joined() {
    let bad = if cfg!(windows) {
        "/scratch/a\".jar"
    } else {
        "/scratch/a:b.jar"
    };
    let java = Path::new("/scratch/src/Hello.java");
    let _unused = spotbugs_check(Path::new(BIN), &[java], &[Path::new(bad)], "default", None)
        .expect_err("unjoinable aux jar is refused");
    let colon_target = Path::new("/scratch/src/He:llo.java");
    let _unused1 = spotbugs_check(Path::new(BIN), &[colon_target], &[], "default", None)
        .expect("colon in target is kept");
}

fn infallible(invocation: Invocation) -> Result<Invocation, core::convert::Infallible> {
    Ok(invocation)
}

#[test]
fn invocation_batches_count_per_file_flags() {
    let root = PathBuf::from("/scratch/root");
    let owned: Vec<PathBuf> = (0..400)
        .map(|index| {
            PathBuf::from(format!(
                "/scratch/root/p/{index:04}-{}.proto",
                "q".repeat(60)
            ))
        })
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let build = |files: &[&Path]| infallible(buf_format_fix(Path::new(BIN), files, &root));
    let batches = plan_invocation_batches(&refs, build).expect("planned");
    assert!(batches.len() > 1, "per-file flags force more batches");
    let roundtrip: Vec<&Path> = batches.iter().flatten().copied().collect();
    assert_eq!(roundtrip, refs);
    for batch in &batches {
        let (bytes, units) = argv_cost(&buf_format_fix(Path::new(BIN), batch, &root).argv);
        assert!(bytes <= ARGV_BATCH_BUDGET, "bytes {bytes} fit");
        assert!(units <= ARGV_BATCH_BUDGET, "units {units} fit");
    }
}

#[test]
fn invocation_batches_keep_order_and_isolate_oversized() {
    let huge = PathBuf::from(format!("/s/{}", "h".repeat(500)));
    let small: Vec<PathBuf> = (0..6)
        .map(|index| PathBuf::from(format!("/s/{index}.txt")))
        .collect();
    let refs: Vec<&Path> = vec![
        small[0].as_path(),
        small[1].as_path(),
        huge.as_path(),
        small[2].as_path(),
        small[3].as_path(),
        small[4].as_path(),
        small[5].as_path(),
    ];
    let build = |files: &[&Path]| infallible(keep_sorted_fix(Path::new(BIN), files));
    let batches = plan_invocation_batches_with_budget(&refs, build, 200).expect("planned");
    let roundtrip: Vec<&Path> = batches.iter().flatten().copied().collect();
    assert_eq!(roundtrip, refs);
    assert!(batches.contains(&vec![huge.as_path()]), "{batches:?}");
    let empty = plan_invocation_batches(&[], build).expect("planned");
    assert_eq!(empty, vec![Vec::<&Path>::new()]);
    let failing = plan_invocation_batches(&refs, |_: &[&Path]| Err::<Invocation, _>("no build"));
    assert_eq!(failing, Err("no build"));
}

#[test]
fn invocation_batches_respect_launcher_budget() {
    let owned: Vec<PathBuf> = (0..200)
        .map(|index| PathBuf::from(format!("/s/{index:04}-{}.txt", "p".repeat(60))))
        .collect();
    let refs: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
    let build = |files: &[&Path]| infallible(keep_sorted_fix(Path::new("/bin/tool.cmd"), files));
    let batches = plan_invocation_batches(&refs, build).expect("planned");
    assert!(batches.len() > 2, "launcher budget forces batches");
    for batch in &batches {
        let (bytes, units) = argv_cost(&keep_sorted_fix(Path::new("/bin/tool.cmd"), batch).argv);
        assert!(bytes <= LAUNCHER_BATCH_BUDGET, "bytes {bytes} fit");
        assert!(units <= LAUNCHER_BATCH_BUDGET, "units {units} fit");
    }
}
