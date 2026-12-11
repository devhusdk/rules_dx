use crate::config::{LoadProblem, load, parse};
use crate::conventions::ConventionProblem;

fn message(text: &str) -> String {
    parse(text).unwrap_err().to_string()
}

#[test]
fn a_full_file_parses() {
    let config = parse(
        r#"
schema_version = 1

[families.rust]
lint = ["clippy"]
disabled = false

[scope]
exclude = ["//third_party/..."]
"#,
    )
    .unwrap();
    assert_eq!(
        config.families["rust"].lint.as_deref(),
        Some(["clippy".to_owned()].as_slice())
    );
    assert_eq!(config.scope.exclude, ["//third_party/..."]);
}

#[test]
fn schema_version_is_required() {
    assert_eq!(
        parse("skip_tools = []").unwrap_err(),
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
fn a_bad_pattern_is_an_error() {
    assert!(
        message("schema_version = 1\n[scope]\nexclude = [\"third_party\"]")
            .contains("invalid label pattern")
    );
}

#[test]
fn a_missing_file_is_no_config() {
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
    let _rejected = parse("schema_version = 1\n[large_files]\nallw = []\n").unwrap_err();
}

#[test]
fn errors_name_the_line_and_column() {
    let typo = message("schema_version = 1\n\nskip_tool = []\n");
    assert!(typo.starts_with("dx.toml:3:1: "), "{typo}");
    assert!(typo.contains("unknown field `skip_tool`"), "{typo}");
    let no_equals = message("schema_version = 1\nskip_tools []\n");
    assert!(no_equals.contains("dx.toml:2:"), "{no_equals}");
}

#[test]
fn a_dangling_symlink_is_not_a_missing_file() {
    let scratch = dx_test_scratch::scratch("dx_config_").unwrap();
    let dir = scratch.path().to_path_buf();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("gone.toml"), dir.join("dx.toml")).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(dir.join("gone.toml"), dir.join("dx.toml")).unwrap();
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

#[test]
fn the_cache_table_names_a_remote_cache_and_its_header() {
    let config = parse(
        "schema_version = 1\n[cache]\nremote = \"grpcs://remote.buildbuddy.io\"\nheader = \"x-buildbuddy-api-key\"\n",
    )
    .unwrap();
    assert_eq!(
        config.cache.remote.as_deref(),
        Some("grpcs://remote.buildbuddy.io")
    );
    assert_eq!(config.cache.header.as_deref(), Some("x-buildbuddy-api-key"));
    assert!(config.cache.upload);
    assert!(
        !parse("schema_version = 1\n[cache]\nremote = \"grpc://c:9092\"\nupload = false\n")
            .unwrap()
            .cache
            .upload
    );
    assert_eq!(parse("schema_version = 1").unwrap().cache.remote, None);
}

#[test]
fn a_cache_url_with_credentials_or_an_odd_scheme_is_an_error() {
    assert!(
        message("schema_version = 1\n[cache]\nremote = \"grpcs://user:key@cache.example.com\"\n")
            .contains("hold no credentials")
    );
    assert!(
        message("schema_version = 1\n[cache]\nremote = \"cache.example.com\"\n")
            .contains("must start with grpc://")
    );
    assert!(
        message("schema_version = 1\n[cache]\nremote = \"grpcs://c\"\nheader = \"x key\"\n")
            .contains("HTTP header name")
    );
    assert!(
        message("schema_version = 1\n[cache]\nheader = \"x-key\"\n")
            .contains("needs [cache] remote")
    );
    assert!(
        message("schema_version = 1\n[cache]\nkey = \"secret\"\n").contains("unknown field `key`")
    );
}
