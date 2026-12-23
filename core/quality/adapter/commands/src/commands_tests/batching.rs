use super::BIN;
use crate::commands::{
    ARGV_BATCH_BUDGET, ArgTransport, LAUNCHER_BATCH_BUDGET, LAUNCHER_COMMAND_LINE_LIMIT,
    WINDOWS_COMMAND_LINE_LIMIT, argv_budget, is_batch_launcher, spotbugs_check, transport_for,
    windows_argv_limit,
};
use std::ffi::OsStr;
use std::path::Path;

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
