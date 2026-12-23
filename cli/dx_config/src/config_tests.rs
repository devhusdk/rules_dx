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
fn paths_are_not_supported_yet() {
    assert_eq!(
        parse("[[paths]]\nglob = \"a\"").unwrap_err(),
        LoadProblem::PathsNotSupported
    );
}

#[test]
fn a_problem_points_at_its_line_only_when_the_parser_knows_it() {
    for (text, line) in [
        ("[scope]\nskip = []", Some(2)),
        ("\nskip_tools = [", Some(2)),
        ("[coverage]\nmin = 101", None),
        ("[scope]\nexclude = [\"third_party\"]", None),
        ("[[paths]]", None),
    ] {
        let place = parse(text).unwrap_err().location();
        assert_eq!((place.file(), place.line()), ("dx.toml", line), "{text}");
    }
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
fn every_load_sees_the_file_as_it_is_now() {
    let scratch = dx_test_scratch::tempdir("dx_config_");
    let dir = scratch.path().to_path_buf();
    let file = dir.join("dx.toml");
    for _ in 0..2 {
        for tool in ["typos", "ruff"] {
            std::fs::write(&file, format!("skip_tools = [\"{tool}\"]\n")).unwrap();
            for _ in 0..2 {
                assert_eq!(load(&dir).unwrap().unwrap().skip_tools, [tool]);
            }
        }
        std::fs::write(&file, "skip_tools = 1\n").unwrap();
        for _ in 0..2 {
            assert!(matches!(load(&dir), Err(LoadProblem::Invalid { .. })));
        }
    }
    std::fs::remove_file(&file).unwrap();
    assert_eq!(load(&dir).unwrap(), None);
}

#[test]
fn large_files_allow_parses() {
    let config = parse("[large_files]\nallow = [\"data/\"]\n").unwrap();
    assert_eq!(config.large_files.allow, ["data/"]);
}

#[test]
fn generate_targets_parse_in_order() {
    let config = parse("[generate]\ntargets = [\"//tools:update\", \"//docs\"]\n").unwrap();
    assert_eq!(config.generate.targets, ["//tools:update", "//docs"]);
    assert_eq!(parse("").unwrap().generate.targets, Vec::<String>::new());
}

#[test]
fn a_dangling_symlink_is_not_a_missing_file() {
    let scratch = dx_test_scratch::tempdir("dx_config_");
    let dir = scratch.path().to_path_buf();
    dx_os_sys_core::fs::link_dir(&dir.join("gone.toml"), &dir.join("dx.toml")).unwrap();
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
fn every_problem_names_dx_toml_once() {
    let top = "expected one of `cache`, `check`, `coverage`, `families`, `generate`, `git`, `large_files`, `scope`, `skip_tools`";
    let cases = [
        ("colour = 1", format!("dx.toml:1:1: unknown field `colour`, {top}")),
        (
            "[families.go]\nlnit = []",
            "dx.toml:2:1: unknown field `lnit`, expected one of `disabled`, `format`, `lint`, `typecheck`".to_owned(),
        ),
        (
            "[families.python]\naudit = [\"ruff\"]",
            "dx.toml:2:1: unknown field `audit`, expected one of `disabled`, `format`, `lint`, `typecheck`".to_owned(),
        ),
        ("[scope]\nskip = []", "dx.toml:2:1: unknown field `skip`, expected `exclude`".to_owned()),
        (
            "skip_tools = []\n\nskip_tool = []\n",
            format!("dx.toml:3:1: unknown field `skip_tool`, {top}"),
        ),
        ("[coverage]\nmin []\n", "dx.toml:2:5: invalid TOML: key with no value, expected `=`".to_owned()),
        ("skip_tools = [", "dx.toml:1:15: invalid TOML: unclosed array, expected `]`".to_owned()),
        ("[[paths]]", "dx.toml: `paths` is not supported yet".to_owned()),
        (
            "[scope]\nexclude = [\"third_party\"]",
            "dx.toml: invalid label pattern \"third_party\"".to_owned(),
        ),
        (
            "[generate]\ntargets = [\"//tools:update\", \"//tools/...\"]",
            "dx.toml: [generate] targets has \"//tools/...\", which must be the label of one target, such as //tools:update".to_owned(),
        ),
        (
            "[coverage]\nmin = 101",
            "dx.toml: [coverage] min = 101 is not a whole percent from 0 to 100".to_owned(),
        ),
        (
            "[coverage]\nmin_changed_lines = -1",
            "dx.toml:2:21: invalid value: integer `-1`, expected u32".to_owned(),
        ),
        (
            "[coverage]\nminimum = 1",
            "dx.toml:2:1: unknown field `minimum`, expected `min` or `min_changed_lines`".to_owned(),
        ),
        (
            "[cache]\nremote = \"grpcs://user:key@cache.example.com\"\n",
            "dx.toml: [cache] remote = \"grpcs://user:key@cache.example.com\" must name a host and hold no credentials; put the key in DX_REMOTE_CACHE_KEY".to_owned(),
        ),
        (
            "[cache]\nremote = \"cache.example.com\"\n",
            "dx.toml: [cache] remote = \"cache.example.com\" must start with grpc://, grpcs://, http:// or https://".to_owned(),
        ),
        (
            "[cache]\nremote = \"grpcs://c\"\nheader = \"x key\"\n",
            "dx.toml: [cache] header = \"x key\" must be an HTTP header name, such as x-buildbuddy-api-key".to_owned(),
        ),
        ("[cache]\nheader = \"x-key\"\n", "dx.toml: [cache] header needs [cache] remote".to_owned()),
        (
            "[cache]\nkey = \"secret\"\n",
            "dx.toml:2:1: unknown field `key`, expected one of `header`, `remote`, `upload`".to_owned(),
        ),
        ("[large_files]\nallw = []\n", "dx.toml:2:1: unknown field `allw`, expected `allow`".to_owned()),
    ];
    let got: Vec<(&str, String)> = cases
        .iter()
        .map(|(text, _)| (*text, message(text)))
        .collect();
    assert_eq!(got, cases);
}
