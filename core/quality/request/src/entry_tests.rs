use super::*;
use crate::request::{ResolveList, SearchList};

fn listed(text: &str) -> Listed {
    Listed {
        name: "list-0".to_owned(),
        text: text.to_owned(),
    }
}

#[test]
fn each_output_starts_a_group_and_a_malformed_command_line_is_refused() {
    let grouped = |args: &[&str]| {
        let owned: Vec<String> = args.iter().map(ToString::to_string).collect();
        groups(&owned, &["--output", "--shard"])
    };
    let split = grouped(&[
        "--output",
        "a",
        "--shard",
        "s",
        "--output",
        "b",
        "--json={}",
        "--output",
        "c",
        "--list=l",
    ])
    .expect("groups");
    let read: Vec<_> = split
        .iter()
        .map(|group| {
            (
                group.flags.required("--output"),
                group.flags.optional("--shard"),
                group.has_request(),
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (Ok("a"), Some("s"), false),
            (Ok("b"), None, true),
            (Ok("c"), None, true),
        ]
    );
    assert_eq!(
        split[1].flags.required("--shard"),
        Err("missing --shard".to_owned())
    );
    for (args, message) in [
        (&["--bogus"][..], "unknown argument --bogus"),
        (&["--shard", "s"][..], "--shard comes before --output"),
        (&["--json={}"][..], "--json={} comes before --output"),
        (&["--output"][..], "--output needs a value"),
        (
            &["--output", "a", "--shard", "s", "--shard", "t"][..],
            "--shard given twice",
        ),
        (
            &["--output", "a", "--line=x"][..],
            "--line=x comes before --list",
        ),
        (
            &["--output", "a", "--list=l", "--output", "b", "--line=x"][..],
            "--line=x comes before --list",
        ),
        (
            &["--output", "a", "--list=l", "--line=x", "--list=l"][..],
            "list l given twice",
        ),
    ] {
        assert_eq!(grouped(args).expect_err("refused"), message, "{args:?}");
    }
}

#[test]
fn request_failures_name_the_request() {
    let scratch = dx_test_scratch::tempdir("absent_request");
    let missing = scratch.path().join("quality_runner_absent_request.json");
    let missed =
        read_request(&missing.display().to_string(), &["ruff"]).expect_err("missing request");
    let RunnerError::UnreadableRequest { path, detail } = missed else {
        panic!("unexpected error: {missed:?}")
    };
    assert!(
        path.ends_with("quality_runner_absent_request.json"),
        "{path}"
    );
    assert!(!detail.is_empty(), "{path}");
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let malformed = dir.path().join("malformed.json");
    fs::write(&malformed, b"{not json").expect("request file");
    let malformed_error =
        read_request(&malformed.display().to_string(), &["ruff"]).expect_err("malformed request");
    let RunnerError::BadRequest {
        detail: malformed_detail,
    } = malformed_error
    else {
        panic!("unexpected error: {malformed_error:?}")
    };
    assert!(!malformed_detail.is_empty(), "{malformed_detail}");
}

#[test]
fn search_lists_add_plain_paths_then_keyed_paths_in_key_order() {
    let list = listed(
        "out/click.install\n_main\tout\n_main/pkg\tout/pkg\next+\tout/external/ext+\nout/click.install\n",
    );
    let keys = listed("ext+\n_main/pkg\n_main/absent\n");
    let entry = RequestTool {
        args: Vec::new(),
        binary: Some(PathBuf::from("bin/ty")),
        classpath_lists: Vec::new(),
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        dll_lists: Vec::new(),
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: Vec::new(),
        path_tools: Vec::new(),
        name_lists: Vec::new(),
        search_lists: vec![SearchList {
            keys: Some(keys),
            list: list.clone(),
        }],
        search_paths: vec![PathBuf::from("wheels/site")],
        upstream: Vec::new(),
    };
    assert_eq!(
        listed_search_paths(&entry),
        [
            PathBuf::from("wheels/site"),
            PathBuf::from("out/click.install"),
            PathBuf::from("out/external/ext+"),
            PathBuf::from("out/pkg"),
        ]
    );
    let unkeyed = RequestTool {
        search_lists: vec![SearchList { keys: None, list }],
        search_paths: Vec::new(),
        ..entry
    };
    assert_eq!(
        listed_search_paths(&unkeyed),
        [PathBuf::from("out/click.install")]
    );
}

#[test]
fn resolve_lists_keep_extensions_and_skip_taken_paths() {
    let list = listed(
        "pkg/a.rego\tx/a.rego\npkg/b.rego\tx/b.rego\npkg/data.json\tx/data.json\npkg/c.rego\tx/c.rego\npkg/b.rego\ty/b.rego\n",
    );
    let request = RealRequest {
        capability: "typecheck".to_owned(),
        producer: "//pkg:policy".to_owned(),
        resolve_lists: vec![ResolveList {
            extensions: vec!["rego".to_owned()],
            list: list.clone(),
            strip_roots: None,
        }],
        resolves: vec![("pkg/c.rego".to_owned(), "z/c.rego".to_owned())],
        scratch_parent: None,
        siblings: Vec::new(),
        sources: vec![("pkg/a.rego".to_owned(), "x/a.rego".to_owned())],
        stages: Vec::new(),
        tools: BTreeMap::new(),
        unsafe_fixes: false,
    };
    assert_eq!(
        listed_resolves(&request).expect("resolves"),
        [
            ("pkg/c.rego".to_owned(), "z/c.rego".to_owned()),
            ("pkg/b.rego".to_owned(), "x/b.rego".to_owned()),
        ]
    );
    assert_eq!(
        listed_files(&request).expect("files"),
        [
            ("pkg/c.rego".to_owned(), "z/c.rego".to_owned()),
            ("pkg/a.rego".to_owned(), "x/a.rego".to_owned()),
            ("pkg/b.rego".to_owned(), "x/b.rego".to_owned()),
        ]
    );
    let every = RealRequest {
        resolve_lists: vec![ResolveList {
            extensions: Vec::new(),
            list,
            strip_roots: None,
        }],
        ..request.clone()
    };
    assert_eq!(listed_resolves(&every).expect("resolves").len(), 3);
    let bad = listed("../escape.rego\tx/escape.rego\n");
    let escaping = RealRequest {
        resolve_lists: vec![ResolveList {
            extensions: Vec::new(),
            list: bad,
            strip_roots: None,
        }],
        ..request
    };
    assert!(matches!(
        listed_resolves(&escaping),
        Err(RunnerError::UnreadableResolve { .. })
    ));
}

#[test]
fn resolve_lists_strip_the_longest_root() {
    let list = listed(
        "bin/api/_virtual_imports/api/v1/a.proto\tbin/api/_virtual_imports/api/v1/a.proto\n\
         external/wkt/src/google/any.proto\texternal/wkt/src/google/any.proto\n\
         pkg/b.proto\tpkg/b.proto\n\
         bin/c.proto\tbin/c.proto\n",
    );
    let roots = listed("bin\nexternal/wkt/src\nbin/api/_virtual_imports/api\n");
    let request = RealRequest {
        capability: "lint".to_owned(),
        producer: "//api:api".to_owned(),
        resolve_lists: vec![ResolveList {
            extensions: Vec::new(),
            list,
            strip_roots: Some(roots),
        }],
        resolves: Vec::new(),
        scratch_parent: None,
        siblings: Vec::new(),
        sources: vec![("c.proto".to_owned(), "c.proto".to_owned())],
        stages: Vec::new(),
        tools: BTreeMap::new(),
        unsafe_fixes: false,
    };
    assert_eq!(
        listed_resolves(&request).expect("resolves"),
        [
            (
                "v1/a.proto".to_owned(),
                "bin/api/_virtual_imports/api/v1/a.proto".to_owned()
            ),
            (
                "google/any.proto".to_owned(),
                "external/wkt/src/google/any.proto".to_owned()
            ),
            ("pkg/b.proto".to_owned(), "pkg/b.proto".to_owned()),
        ]
    );
}

#[test]
fn strip_roots_match_a_path_mapped_configuration() {
    let list = listed(
        "bazel-out/cfg/bin/api/_stage/api/a.thrift\tbazel-out/cfg/bin/api/_stage/api/a.thrift\n\
         bazel-out/cfg/bin/other/b.thrift\tbazel-out/cfg/bin/other/b.thrift\n",
    );
    let roots = listed("bazel-out/k8-fastbuild/bin/api/_stage\n");
    let request = RealRequest {
        capability: "lint".to_owned(),
        producer: "//api:api".to_owned(),
        resolve_lists: vec![ResolveList {
            extensions: Vec::new(),
            list,
            strip_roots: Some(roots),
        }],
        resolves: Vec::new(),
        scratch_parent: None,
        siblings: Vec::new(),
        sources: Vec::new(),
        stages: Vec::new(),
        tools: BTreeMap::new(),
        unsafe_fixes: false,
    };
    assert_eq!(
        listed_resolves(&request).expect("resolves"),
        [
            (
                "api/a.thrift".to_owned(),
                "bazel-out/cfg/bin/api/_stage/api/a.thrift".to_owned()
            ),
            (
                "bazel-out/cfg/bin/other/b.thrift".to_owned(),
                "bazel-out/cfg/bin/other/b.thrift".to_owned()
            ),
        ]
    );
}
