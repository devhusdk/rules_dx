use crate::config::{LoadProblem, load, parse};

fn message(text: &str) -> String {
    parse(text).unwrap_err().to_string()
}

#[test]
fn a_full_file_parses() {
    let config = parse(
        r#"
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
fn unknown_keys_are_errors() {
    assert!(message("colour = 1").contains("unknown field `colour`"));
    assert!(message("[families.go]\nlnit = []").contains("unknown field `lnit`"));
    assert!(message("[scope]\nskip = []").contains("unknown field `skip`"));
}

#[test]
fn paths_are_not_supported_yet() {
    assert_eq!(
        parse("[[paths]]\nglob = \"a\"").unwrap_err(),
        LoadProblem::PathsNotSupported
    );
    assert!(message("[[paths]]").contains("not supported yet"));
}

#[test]
fn a_bad_pattern_is_an_error() {
    assert!(message("[scope]\nexclude = [\"third_party\"]").contains("invalid label pattern"));
}

#[test]
fn a_missing_file_is_no_config() {
    let scratch = dx_test_scratch::tempdir("dx_config_");
    let dir = scratch.path().to_path_buf();
    assert_eq!(load(&dir).unwrap(), None);
    std::fs::write(dir.join("dx.toml"), "skip_tools = [\"typos\"]\n").unwrap();
    assert_eq!(load(&dir).unwrap().unwrap().skip_tools, ["typos"]);
}

#[test]
fn large_files_allow_parses_and_rejects_unknown_keys() {
    let config = parse("[large_files]\nallow = [\"data/\"]\n").unwrap();
    assert_eq!(config.large_files.allow, ["data/"]);
    let _rejected = parse("[large_files]\nallw = []\n").unwrap_err();
}

#[test]
fn errors_name_the_line_and_column() {
    let typo = message("skip_tools = []\n\nskip_tool = []\n");
    assert!(typo.starts_with("dx.toml:3:1: "), "{typo}");
    assert!(typo.contains("unknown field `skip_tool`"), "{typo}");
    let no_equals = message("[coverage]\nmin []\n");
    assert!(no_equals.contains("dx.toml:2:"), "{no_equals}");
}

#[test]
fn a_dangling_symlink_is_not_a_missing_file() {
    let scratch = dx_test_scratch::tempdir("dx_config_");
    let dir = scratch.path().to_path_buf();
    dx_os_sys_core::fs::symlink_file(&dir.join("gone.toml"), &dir.join("dx.toml")).unwrap();
    assert!(matches!(load(&dir), Err(LoadProblem::Read { .. })));
}

#[test]
fn coverage_minimums_parse_and_stay_within_a_percent() {
    let config = parse("[coverage]\nmin = 80\nmin_changed_lines = 100\n").unwrap();
    assert_eq!(config.coverage.min, Some(80));
    assert_eq!(config.coverage.min_changed_lines, Some(100));
    let empty = parse("").unwrap();
    assert_eq!(empty.coverage.min, None);
    assert_eq!(empty.coverage.min_changed_lines, None);
    assert!(message("[coverage]\nmin = 101").contains("[coverage] min = 101"));
    assert!(message("[coverage]\nmin_changed_lines = -1").contains("invalid value"));
    assert!(message("[coverage]\nminimum = 1").contains("unknown field `minimum`"));
}

#[test]
fn the_cache_table_names_a_remote_cache_and_its_header() {
    let config = parse(
        "[cache]\nremote = \"grpcs://remote.buildbuddy.io\"\nheader = \"x-buildbuddy-api-key\"\n",
    )
    .unwrap();
    assert_eq!(
        config.cache.remote.as_deref(),
        Some("grpcs://remote.buildbuddy.io")
    );
    assert_eq!(config.cache.header.as_deref(), Some("x-buildbuddy-api-key"));
    assert!(config.cache.upload);
    assert!(
        !parse("[cache]\nremote = \"grpc://c:9092\"\nupload = false\n")
            .unwrap()
            .cache
            .upload
    );
    assert_eq!(parse("").unwrap().cache.remote, None);
}

#[test]
fn a_cache_url_with_credentials_or_an_odd_scheme_is_an_error() {
    assert!(
        message("[cache]\nremote = \"grpcs://user:key@cache.example.com\"\n")
            .contains("hold no credentials")
    );
    assert!(
        message("[cache]\nremote = \"cache.example.com\"\n").contains("must start with grpc://")
    );
    assert!(
        message("[cache]\nremote = \"grpcs://c\"\nheader = \"x key\"\n")
            .contains("HTTP header name")
    );
    assert!(message("[cache]\nheader = \"x-key\"\n").contains("needs [cache] remote"));
    assert!(message("[cache]\nkey = \"secret\"\n").contains("unknown field `key`"));
}
