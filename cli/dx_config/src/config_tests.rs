use crate::config::{LoadProblem, Tier, load, parse};
use crate::conventions::ConventionProblem;

fn message(text: &str) -> String {
    parse(text).unwrap_err().to_string()
}

#[test]
fn a_full_file_parses() {
    let config = parse(
        r#"
schema_version = 1
tier = "strict"

[families.rust]
tier = "standard"
lint = ["clippy"]
disabled = false

[scope]
exclude = ["//third_party/..."]
"#,
    )
    .unwrap();
    assert_eq!(config.tier, Some(Tier::Strict));
    assert_eq!(config.families["rust"].tier, Some(Tier::Standard));
    assert_eq!(config.scope.exclude, ["//third_party/..."]);
}

#[test]
fn schema_version_is_required() {
    assert_eq!(
        parse("tier = \"strict\"").unwrap_err(),
        LoadProblem::Convention(ConventionProblem::MissingSchemaVersion)
    );
    assert!(message("schema_version = 9").contains("the only accepted value is 1"));
    assert!(message("schema_version = \"one\"").contains("whole number"));
}

#[test]
fn unknown_keys_are_errors() {
    assert!(message("schema_version = 1\ncolour = 1").contains("unknown field `colour`"));
    assert!(
        message("schema_version = 1\n[families.go]\nlnit = []").contains("unknown field `lnit`")
    );
    assert!(message("schema_version = 1\n[scope]\nskip = []").contains("unknown field `skip`"));
}

#[test]
fn paths_are_not_supported_yet() {
    assert_eq!(
        parse("schema_version = 1\n[[paths]]\nglob = \"a\"").unwrap_err(),
        LoadProblem::PathsNotSupported
    );
    assert!(message("schema_version = 1\n[[paths]]").contains("not supported yet"));
}

#[test]
fn bad_tier_and_pattern_are_errors() {
    assert!(message("schema_version = 1\ntier = \"loose\"").contains("loose"));
    assert!(
        message("schema_version = 1\n[scope]\nexclude = [\"third_party\"]")
            .contains("invalid label pattern")
    );
}

#[test]
fn a_missing_file_is_the_standard_tier() {
    let scratch = dx_test_scratch::scratch("dx_config_").unwrap();
    let dir = scratch.path().to_path_buf();
    assert_eq!(load(&dir).unwrap(), None);
    std::fs::write(dir.join("dx.toml"), "schema_version = 1\n").unwrap();
    assert_eq!(load(&dir).unwrap().unwrap().schema_version, 1);
}

#[test]
fn large_files_allow_parses_and_rejects_unknown_keys() {
    let config = parse("schema_version = 1\n[large_files]\nallow = [\"data/\"]\n").unwrap();
    assert_eq!(config.large_files.allow, ["data/"]);
    assert!(parse("schema_version = 1\n[large_files]\nallw = []\n").is_err());
}

#[test]
fn errors_name_the_line_and_column() {
    let typo = message("schema_version = 1\n\ntierr = \"strict\"\n");
    assert!(typo.starts_with("dx.toml:3:1: "), "{typo}");
    assert!(typo.contains("unknown field `tierr`"), "{typo}");
    let no_equals = message("schema_version = 1\ntier \"strict\"\n");
    assert!(no_equals.contains("dx.toml:2:"), "{no_equals}");
}

#[cfg(unix)]
#[test]
fn a_dangling_symlink_is_not_a_missing_file() {
    let scratch = dx_test_scratch::scratch("dx_config_").unwrap();
    let dir = scratch.path().to_path_buf();
    std::os::unix::fs::symlink(dir.join("gone.toml"), dir.join("dx.toml")).unwrap();
    assert!(matches!(load(&dir), Err(LoadProblem::Read { .. })));
}

#[test]
fn coverage_minimums_parse_and_stay_within_a_percent() {
    let config =
        parse("schema_version = 1\n[coverage]\nmin = 80\nmin_changed_lines = 100\n").unwrap();
    assert_eq!(config.coverage.min, Some(80));
    assert_eq!(config.coverage.min_changed_lines, Some(100));
    let empty = parse("schema_version = 1\n").unwrap();
    assert_eq!(empty.coverage.min, None);
    assert_eq!(empty.coverage.min_changed_lines, None);
    assert!(message("schema_version = 1\n[coverage]\nmin = 101").contains("[coverage] min = 101"));
    assert!(
        message("schema_version = 1\n[coverage]\nmin_changed_lines = -1").contains("invalid value")
    );
    assert!(
        message("schema_version = 1\n[coverage]\nminimum = 1").contains("unknown field `minimum`")
    );
}
