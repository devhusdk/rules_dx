use crate::crates::{CratesApiCheck, crates_main_checked, manifest_name};
use crate::test_support::{live_env, logging_script, scratch_dir, script_calls};
use std::path::Path;

const APPROVED: &[(&str, &str)] = &[
    ("CRATES_API_TOKEN", "s3cret"),
    ("CRATES_PUBLISH_APPROVED", "1"),
];

fn live_publish(dir: &Path, version: &str, vars: &[(&str, &str)], pinned: bool, exit: i32) -> i32 {
    let runfiles = dir.join("runfiles");
    drop(dx_testing::write_at(
        &runfiles,
        manifest_name(),
        format!("[package]\nname = \"crates_demo\"\nversion = \"{version}\"\n"),
    ));
    drop(dx_testing::write_at(&runfiles, "src/lib.rs", "\n"));
    for tool in ["rustc", "rustdoc"] {
        drop(dx_testing::write_at(&runfiles, tool, ""));
    }
    logging_script(&runfiles.join("cargo"), &format!("exit {exit}"));
    let rloc = |name: &'static str| if pinned { name } else { "" };
    crates_main_checked(
        &live_env(&runfiles, &runfiles, vars),
        &[manifest_name().to_owned(), "src/lib.rs".to_owned()],
        "crates_demo",
        version,
        &CratesApiCheck {
            api_compat: "off",
            api_baseline: "registry",
            semver_checks_rloc: "",
            crate_dir: "",
            cargo_rloc: rloc("cargo"),
            rustc_rloc: rloc("rustc"),
            rustdoc_rloc: rloc("rustdoc"),
        },
        &["prog".to_owned(), dx_testing::path_text(&dir.join("out"))],
    )
}

#[test]
fn a_refused_live_publish_never_runs_cargo() {
    let approved_dirty = [APPROVED, &[("CRATES_ALLOW_DIRTY", "1")]].concat();
    let unapproved = &APPROVED[..1];
    let no_token = &APPROVED[1..];
    for (case, version, vars, pinned) in [
        ("no approval", "1.0.0", unapproved, true),
        ("no token", "1.0.0", no_token, true),
        ("allow dirty", "1.0.0", approved_dirty.as_slice(), true),
        ("placeholder", "0.0.0", APPROVED, true),
        ("dry-run version", "0.0.0-dryrun", APPROVED, true),
        ("no pinned cargo", "1.0.0", APPROVED, false),
    ] {
        let scratch = scratch_dir();
        let dir = scratch.path();
        assert_eq!(live_publish(dir, version, vars, pinned, 0), 1i32, "{case}");
        assert_eq!(
            script_calls(&dir.join("runfiles/cargo")),
            Vec::<String>::new(),
            "{case}"
        );
    }
}

#[test]
fn an_approved_live_publish_runs_cargo_publish_once_and_passes_on_its_failure() {
    for (cargo_exit, want) in [(0i32, 0i32), (101i32, 1i32)] {
        let scratch = scratch_dir();
        let dir = scratch.path();
        assert_eq!(
            live_publish(dir, "1.0.0", APPROVED, true, cargo_exit),
            want,
            "cargo exits {cargo_exit}"
        );
        let calls = script_calls(&dir.join("runfiles/cargo"));
        let [call] = calls.as_slice() else {
            panic!("one cargo call: {calls:?}");
        };
        let staged = call
            .strip_prefix("publish --manifest-path ")
            .expect("cargo publish");
        assert!(
            !Path::new(staged).exists(),
            "the staged crate was left behind"
        );
    }
}
