use super::*;
use crate::request::{ResolveList, SearchList};
use quality_result::proto::{Capability, Convergence, Stage};

#[test]
fn a_missing_input_names_the_role_that_could_not_read_it() {
    type Unreadable = fn(String, String) -> RunnerError;
    let scratch = dx_test_scratch::tempdir("absent_input");
    let missing = scratch.path().join("quality_runner_absent_input.py");
    let mappings = [("a.py".to_owned(), missing.display().to_string())];
    let cases: [(Unreadable, &str); 3] = [
        (unreadable_source, "cannot read \"a.py\""),
        (unreadable_sibling, "cannot read sibling \"a.py\""),
        (unreadable_resolve, "cannot read resolve \"a.py\""),
    ];
    for (unreadable, expected) in cases {
        let error = read_inputs(&mappings, unreadable).expect_err("missing input");
        let (RunnerError::UnreadableSource { workspace, detail }
        | RunnerError::UnreadableSibling { workspace, detail }
        | RunnerError::UnreadableResolve { workspace, detail }) = error.clone()
        else {
            panic!("unexpected error: {error:?}")
        };
        assert_eq!(workspace, "a.py");
        assert!(!detail.is_empty(), "{error:?}");
        assert!(error.to_string().starts_with(expected), "{error}");
    }
}

#[test]
fn dep_lists_stage_each_exec_once_and_skip_source_execs() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let owned = dir.path().join("owned.php");
    fs::write(&owned, b"owned").expect("file");
    let dep = dir.path().join("dep.php");
    fs::write(&dep, b"dep").expect("file");
    let other = dir.path().join("other.php");
    fs::write(&other, b"other").expect("file");
    let scan = dir.path().join("scan.txt");
    fs::write(
        &scan,
        format!(
            "dx-phpstan/scan/pkg/owned.php\t{owned}\ndx-phpstan/scan/pkg/dep.php\t{dep}\n",
            owned = owned.display(),
            dep = dep.display(),
        ),
    )
    .expect("list");
    let pkg = dir.path().join("pkg.txt");
    fs::write(
        &pkg,
        format!(
            "dx-phpstan/pkg/pkg/dep.php\t{dep}\ndx-phpstan/pkg/pkg/other.php\t{other}\n",
            dep = dep.display(),
            other = other.display(),
        ),
    )
    .expect("list");
    let entry = RequestTool {
        args: Vec::new(),
        binary: None,
        classpath_lists: Vec::new(),
        config_rel: None,
        dep_lists: vec![scan, pkg],
        dialect: None,
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: Vec::new(),
        path_tools: Vec::new(),
        search_lists: Vec::new(),
        search_paths: Vec::new(),
        upstream: vec![PathBuf::from("out/phpstan.diag")],
    };
    let owned_exec = owned.display().to_string();
    let sources = [("pkg/owned.php".to_owned(), owned_exec)];
    let tool = real_tool("phpstan", &entry, None, &SourcePaths::of(&sources)).expect("tool");
    assert_eq!(
        tool.tool_files,
        [
            ("dx-phpstan/scan/pkg/dep.php".to_owned(), b"dep".to_vec()),
            ("dx-phpstan/pkg/pkg/other.php".to_owned(), b"other".to_vec()),
        ]
    );
}

#[test]
fn directory_tool_files_are_staged_file_by_file_in_sorted_order() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let tree = dir.path().join("ebin");
    fs::create_dir_all(tree.join("sub")).expect("layout");
    fs::write(tree.join("b.beam"), b"b").expect("file");
    fs::write(tree.join("a.app"), b"a").expect("file");
    fs::write(tree.join("sub/c.beam"), b"c").expect("file");
    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty).expect("empty");
    let entry = RequestTool {
        args: Vec::new(),
        binary: None,
        classpath_lists: Vec::new(),
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: vec![
            ("owned/0/ebin".to_owned(), tree.display().to_string()),
            ("owned/1/empty".to_owned(), empty.display().to_string()),
        ],
        path_tools: Vec::new(),
        search_lists: Vec::new(),
        search_paths: Vec::new(),
        upstream: Vec::new(),
    };
    let tool = real_tool("dialyzer", &entry, None, &SourcePaths::default()).expect("tool");
    assert_eq!(
        tool.tool_files,
        [
            ("owned/0/ebin/a.app".to_owned(), b"a".to_vec()),
            ("owned/0/ebin/b.beam".to_owned(), b"b".to_vec()),
            ("owned/0/ebin/sub/c.beam".to_owned(), b"c".to_vec()),
        ]
    );
}

fn jar(role: ClasspathRole, owner: &str, short_path: &str, exec: &str) -> ClasspathJar {
    ClasspathJar {
        exec: exec.to_owned(),
        owner: owner.to_owned(),
        role,
        short_path: short_path.to_owned(),
    }
}

#[test]
fn auxiliary_classpath_keeps_full_jars_and_drops_their_header_jars() {
    use ClasspathRole::{Compile, Extra, Owned, Runtime};
    let jars = [
        jar(Owned, "//app:app", "app/libapp.jar", "bin/app/libapp.jar"),
        // The target's own jar on its runtime classpath, and its own header jar.
        jar(Runtime, "//app:app", "app/libapp.jar", "bin/app/libapp.jar"),
        jar(
            Compile,
            "//app:app",
            "app/libapp-hjar.jar",
            "bin/app/libapp-hjar.jar",
        ),
        jar(Runtime, "//dep:dep", "dep/libdep.jar", "bin/dep/libdep.jar"),
        // Header jars of a runtime library, named by key under another owner.
        jar(
            Compile,
            "//other:hjar",
            "dep/libdep-hjar.jar",
            "bin/dep/libdep-hjar.jar",
        ),
        jar(
            Compile,
            "//other:ijar",
            "dep/libdep-ijar.jar",
            "bin/dep/libdep-ijar.jar",
        ),
        jar(
            Compile,
            "//other:header",
            "dep/header_libdep.jar",
            "bin/dep/header_libdep.jar",
        ),
        // An interface jar in another directory, named by its owner.
        jar(
            Runtime,
            "//imp:guava",
            "../maven/guava.jar",
            "external/maven/guava.jar",
        ),
        jar(
            Compile,
            "//imp:guava",
            "imp/_ijar/guava-ijar.jar",
            "bin/imp/_ijar/guava-ijar.jar",
        ),
        // A compile-only library has no full jar to prefer.
        jar(
            Compile,
            "//api:api",
            "api/libapi-hjar.jar",
            "bin/api/libapi-hjar.jar",
        ),
        jar(Compile, "", "neverlink.jar", "neverlink.jar"),
        jar(Extra, "", "sdk/android.jar", "external/sdk/android.jar"),
        jar(Extra, "//dep:dep", "dep/libdep.jar", "bin/dep/libdep.jar"),
        jar(Extra, "//app:app", "app/libapp.jar", "bin/app/libapp.jar"),
    ];
    assert_eq!(
        auxiliary_classpath("spotbugs", &jars),
        [
            (
                "dx-spotbugs/aux/0-libapi-hjar.jar",
                "bin/api/libapi-hjar.jar"
            ),
            ("dx-spotbugs/aux/1-libdep.jar", "bin/dep/libdep.jar"),
            ("dx-spotbugs/aux/2-guava.jar", "external/maven/guava.jar"),
            ("dx-spotbugs/aux/3-android.jar", "external/sdk/android.jar"),
            ("dx-spotbugs/aux/4-neverlink.jar", "neverlink.jar"),
        ]
        .map(|(rel, exec)| (rel.to_owned(), exec.to_owned()))
    );
}

#[test]
fn auxiliary_classpath_reads_roles_in_order_whatever_the_line_order() {
    use ClasspathRole::{Compile, Runtime};
    let jars = [
        jar(
            Compile,
            "//dep:dep",
            "dep/libdep-hjar.jar",
            "bin/dep/libdep-hjar.jar",
        ),
        jar(Runtime, "//dep:dep", "dep/libdep.jar", "bin/dep/libdep.jar"),
    ];
    assert_eq!(
        auxiliary_classpath("scalafix", &jars),
        [(
            "dx-scalafix/aux/0-libdep.jar".to_owned(),
            "bin/dep/libdep.jar".to_owned()
        )]
    );
}

#[test]
fn classpath_lists_stage_the_deduped_auxiliary_jars() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let full = dir.path().join("libdep.jar");
    fs::write(&full, b"full").expect("file");
    let header = dir.path().join("libdep-hjar.jar");
    fs::write(&header, b"header").expect("file");
    let list = dir.path().join("classpath.txt");
    fs::write(
        &list,
        format!(
            "runtime\t//dep:dep\tdep/libdep.jar\t{full}\ncompile\t//dep:dep\tdep/libdep-hjar.jar\t{header}\n",
            full = full.display(),
            header = header.display(),
        ),
    )
    .expect("list");
    let entry = RequestTool {
        args: Vec::new(),
        binary: None,
        classpath_lists: vec![list],
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: Vec::new(),
        path_tools: Vec::new(),
        search_lists: Vec::new(),
        search_paths: Vec::new(),
        upstream: vec![PathBuf::from("out/spotbugs.diag")],
    };
    let tool = real_tool("spotbugs", &entry, None, &SourcePaths::default()).expect("tool");
    assert_eq!(
        tool.tool_files,
        [("dx-spotbugs/aux/0-libdep.jar".to_owned(), b"full".to_vec())]
    );
    for bad in [
        "runtime\t//dep:dep\tdep/libdep.jar\n",
        "source\t\ta.jar\ta.jar\n",
        "runtime\t\t\ta.jar\n",
    ] {
        let path = dir.path().join("bad.txt");
        fs::write(&path, bad).expect("list");
        match read_classpath_list("spotbugs", &path) {
            Err(RunnerError::UnreadableToolFile {
                detail,
                tool: failed_tool,
                ..
            }) => {
                assert_eq!(failed_tool, "spotbugs");
                assert!(detail.contains("role<TAB>owner"), "{detail}");
            }
            other => panic!("a malformed classpath line {bad:?} must fail: {other:?}"),
        }
    }
}

#[test]
fn file_lists_stage_each_rel_once_and_skip_sources() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let types = dir.path().join("dep.d.ts");
    fs::write(&types, b"export {};").expect("file");
    let config = dir.path().join("tsconfig.json");
    fs::write(&config, b"{}").expect("file");
    let list = dir.path().join("eslint-staged.txt");
    fs::write(
        &list,
        format!(
            "pkg/a.ts\t{config}\npkg/dep.d.ts\t{types}\npkg/tsconfig.json\t{config}\npkg/dep.d.ts\t{config}\n",
            config = config.display(),
            types = types.display(),
        ),
    )
    .expect("list");
    let entry = RequestTool {
        args: Vec::new(),
        binary: None,
        classpath_lists: Vec::new(),
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        edition: None,
        env: Vec::new(),
        file_lists: vec![list],
        files: vec![("pkg/tsconfig.json".to_owned(), types.display().to_string())],
        path_tools: Vec::new(),
        search_lists: Vec::new(),
        search_paths: Vec::new(),
        upstream: vec![PathBuf::from("out/eslint.diag")],
    };
    let tool = real_tool(
        "eslint",
        &entry,
        None,
        &SourcePaths::of(&[("pkg/a.ts".to_owned(), "out/a.ts".to_owned())]),
    )
    .expect("tool");
    assert_eq!(
        tool.tool_files,
        [
            ("pkg/tsconfig.json".to_owned(), b"export {};".to_vec()),
            ("pkg/dep.d.ts".to_owned(), b"export {};".to_vec()),
        ]
    );
    let bad = dir.path().join("bad.txt");
    fs::write(&bad, b"no-tab\n").expect("list");
    let bad_entry = RequestTool {
        file_lists: vec![bad],
        files: Vec::new(),
        ..entry
    };
    match real_tool("eslint", &bad_entry, None, &SourcePaths::default()) {
        Err(RunnerError::UnreadableToolFile { detail, .. }) => {
            assert!(detail.contains("no-tab"), "{detail}");
        }
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("a malformed file list must fail"),
    }
}

#[test]
fn inputs_are_read_from_the_exec_path_under_the_workspace_name() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let exec = dir.path().join("a.py");
    fs::write(&exec, b"x = 1\n").expect("source file");
    let mappings = [("a.py".to_owned(), exec.display().to_string())];
    let inputs = read_inputs(&mappings, unreadable_source).expect("inputs");
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].path, "a.py");
    assert_eq!(inputs[0].bytes, b"x = 1\n");
    assert_eq!(
        read_inputs(&mappings, unreadable_sibling).expect("siblings")[0].path,
        "a.py"
    );
    assert_eq!(
        read_inputs(&mappings, unreadable_resolve).expect("resolves")[0].path,
        "a.py"
    );
    assert_eq!(read_inputs(&[], unreadable_source).expect("none"), []);
}

#[test]
fn relative_paths_resolve_against_the_workspace_only_when_known() {
    assert_eq!(
        absolute(Some(Path::new("/work")), PathBuf::from("bin/ruff")),
        PathBuf::from("/work/bin/ruff")
    );
    assert_eq!(
        absolute(None, PathBuf::from("bin/ruff")),
        PathBuf::from("bin/ruff")
    );
    assert_eq!(
        absolute(Some(Path::new("/work")), PathBuf::from("/usr/bin/ruff")),
        PathBuf::from("/usr/bin/ruff")
    );
}

#[test]
fn request_failures_name_the_request() {
    let scratch = dx_test_scratch::tempdir("absent_request");
    let missing = scratch.path().join("quality_runner_absent_request.json");
    let missed = run_request(
        &missing.display().to_string(),
        &missing.display().to_string(),
        None,
        quality_spawn::spawn,
    )
    .expect_err("missing request");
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
    let malformed_error = run_request(
        &malformed.display().to_string(),
        &dir.path().join("out.pb").display().to_string(),
        None,
        quality_spawn::spawn,
    )
    .expect_err("malformed request");
    let RunnerError::BadRequest {
        detail: malformed_detail,
    } = malformed_error
    else {
        panic!("unexpected error: {malformed_error:?}")
    };
    assert!(!malformed_detail.is_empty(), "{malformed_detail}");
}

#[test]
fn request_tools_become_real_tools() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let file = dir.path().join("ruff.toml");
    fs::write(&file, b"line-length = 1\n").expect("tool file");
    let venv = dir.path().join("venv");
    let site = venv.join("lib/python3.12/site-packages");
    fs::create_dir_all(&site).expect("layout");
    let cwd = Some(PathBuf::from("/work"));
    let entry = RequestTool {
        args: Vec::new(),
        binary: Some(PathBuf::from("bin/ruff")),
        classpath_lists: Vec::new(),
        config_rel: Some("ruff.toml".to_owned()),
        dep_lists: Vec::new(),
        dialect: None,
        edition: Some("3.9".to_owned()),
        env: vec![
            ("B".to_owned(), "2".to_owned()),
            ("A".to_owned(), "1".to_owned()),
        ],
        file_lists: Vec::new(),
        files: vec![("ruff.toml".to_owned(), file.display().to_string())],
        path_tools: Vec::new(),
        search_lists: Vec::new(),
        search_paths: vec![venv],
        upstream: vec![PathBuf::from("out/ruff.diag")],
    };
    let tool = real_tool("ruff", &entry, cwd.as_deref(), &SourcePaths::default()).expect("tool");
    assert_eq!(tool.binary, PathBuf::from("/work/bin/ruff"));
    assert_eq!(tool.config_rel.as_deref(), Some("ruff.toml"));
    assert_eq!(tool.edition.as_deref(), Some("3.9"));
    assert_eq!(
        tool.tool_files,
        [("ruff.toml".to_owned(), b"line-length = 1\n".to_vec())]
    );
    assert_eq!(
        tool.extra_env,
        [
            ("B".to_owned(), "2".to_owned()),
            ("A".to_owned(), "1".to_owned())
        ]
    );
    assert_eq!(
        tool.upstream_diagnostics,
        [PathBuf::from("/work/out/ruff.diag")]
    );
    assert_eq!(tool.search_paths, [site]);
    let upstream_only = RequestTool {
        args: Vec::new(),
        binary: None,
        classpath_lists: Vec::new(),
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: Vec::new(),
        path_tools: Vec::new(),
        search_lists: Vec::new(),
        search_paths: Vec::new(),
        upstream: vec![PathBuf::from("/abs/ty.diag")],
    };
    let ty_tool = real_tool(
        "ty",
        &upstream_only,
        cwd.as_deref(),
        &SourcePaths::default(),
    )
    .expect("upstream only");
    assert_eq!(ty_tool.binary, PathBuf::new());
    assert_eq!(
        ty_tool.upstream_diagnostics,
        [PathBuf::from("/abs/ty.diag")]
    );
    let missing = RequestTool {
        files: vec![(
            "ty.toml".to_owned(),
            dir.path().join("absent.toml").display().to_string(),
        )],
        ..upstream_only
    };
    match real_tool("ty", &missing, cwd.as_deref(), &SourcePaths::default()) {
        Err(RunnerError::UnreadableToolFile {
            detail,
            rel,
            tool: tool_id,
        }) => {
            assert_eq!(rel, "ty.toml");
            assert_eq!(tool_id, "ty");
            assert!(!detail.is_empty(), "{detail}");
        }
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("an unreadable tool file must fail"),
    }
}

#[test]
fn search_lists_add_plain_paths_then_keyed_paths_in_key_order() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let list = dir.path().join("search.txt");
    let keys = dir.path().join("keys.txt");
    fs::write(
        &list,
        "out/click.install\n_main\tout\n_main/pkg\tout/pkg\next+\tout/external/ext+\nout/click.install\n",
    )
    .expect("list");
    fs::write(&keys, "ext+\n_main/pkg\n_main/absent\n").expect("keys");
    let entry = RequestTool {
        args: Vec::new(),
        binary: Some(PathBuf::from("bin/ty")),
        classpath_lists: Vec::new(),
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: Vec::new(),
        path_tools: Vec::new(),
        search_lists: vec![SearchList {
            keys: Some(keys),
            list: list.clone(),
        }],
        search_paths: vec![PathBuf::from("wheels/site")],
        upstream: Vec::new(),
    };
    assert_eq!(
        listed_search_paths("ty", &entry).expect("lists"),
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
        ..entry.clone()
    };
    assert_eq!(
        listed_search_paths("ty", &unkeyed).expect("lists"),
        [PathBuf::from("out/click.install")]
    );
    let missing = RequestTool {
        search_lists: vec![SearchList {
            keys: None,
            list: dir.path().join("absent.txt"),
        }],
        ..entry
    };
    match listed_search_paths("ty", &missing) {
        Err(RunnerError::UnreadableToolFile { tool, .. }) => assert_eq!(tool, "ty"),
        other => panic!("an unreadable search list must fail: {other:?}"),
    }
}

#[test]
fn resolve_lists_keep_extensions_and_skip_taken_paths() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let list = dir.path().join("opa-resolves.txt");
    fs::write(
        &list,
        "pkg/a.rego\tx/a.rego\npkg/b.rego\tx/b.rego\npkg/data.json\tx/data.json\npkg/c.rego\tx/c.rego\npkg/b.rego\ty/b.rego\n",
    )
    .expect("list");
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
    let every = RealRequest {
        resolve_lists: vec![ResolveList {
            extensions: Vec::new(),
            list,
            strip_roots: None,
        }],
        ..request.clone()
    };
    assert_eq!(listed_resolves(&every).expect("resolves").len(), 3);
    let bad = dir.path().join("bad.txt");
    fs::write(&bad, b"../escape.rego\tx/escape.rego\n").expect("list");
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
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let list = dir.path().join("buf-resolves.txt");
    fs::write(
        &list,
        "bin/api/_virtual_imports/api/v1/a.proto\tbin/api/_virtual_imports/api/v1/a.proto\n\
         external/wkt/src/google/any.proto\texternal/wkt/src/google/any.proto\n\
         pkg/b.proto\tpkg/b.proto\n\
         bin/c.proto\tbin/c.proto\n",
    )
    .expect("list");
    let roots = dir.path().join("buf-roots.txt");
    fs::write(
        &roots,
        "bin\nexternal/wkt/src\nbin/api/_virtual_imports/api\n",
    )
    .expect("roots");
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
    let missing = RealRequest {
        resolve_lists: vec![ResolveList {
            strip_roots: Some(dir.path().join("absent.txt")),
            ..request.resolve_lists[0].clone()
        }],
        ..request
    };
    assert!(matches!(
        listed_resolves(&missing),
        Err(RunnerError::UnreadableResolve { .. })
    ));
}

#[test]
fn strip_roots_match_a_path_mapped_configuration() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let list = dir.path().join("thrift-resolves.txt");
    fs::write(
        &list,
        "bazel-out/cfg/bin/api/_stage/api/a.thrift\tbazel-out/cfg/bin/api/_stage/api/a.thrift\n\
         bazel-out/cfg/bin/other/b.thrift\tbazel-out/cfg/bin/other/b.thrift\n",
    )
    .expect("list");
    let roots = dir.path().join("thrift-roots.txt");
    fs::write(&roots, "bazel-out/k8-fastbuild/bin/api/_stage\n").expect("roots");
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

#[test]
fn site_packages_prefers_the_wheel_install_layout() {
    let root = dx_test_scratch::tempdir("dx-quality-");
    let site = root.path().join("lib/python3.12/site-packages");
    fs::create_dir_all(&site).expect("layout");
    assert_eq!(site_packages(root.path().to_path_buf()), site);
    let bare = dx_test_scratch::tempdir("dx-quality-");
    assert_eq!(
        site_packages(bare.path().to_path_buf()),
        bare.path().to_path_buf()
    );
    fs::create_dir_all(bare.path().join("lib/python3.12")).expect("layout");
    assert_eq!(
        site_packages(bare.path().to_path_buf()),
        bare.path().to_path_buf()
    );
}

#[test]
fn source_paths_know_the_workspace_names_only() {
    let sources = [("pkg/a.php".to_owned(), "bin/pkg/a.php".to_owned())];
    let paths = SourcePaths::of(&sources);
    for (rel, known) in [("pkg/a.php", true), ("bin/pkg/a.php", false)] {
        assert_eq!(paths.has_rel(rel), known, "{rel}");
    }
}

#[test]
fn directory_paths_are_listed_file_by_file_in_sorted_order() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    fs::create_dir_all(dir.path().join("sub")).expect("layout");
    for rel in ["b.beam", "a.app", "sub/c.beam"] {
        fs::write(dir.path().join(rel), rel).expect("file");
    }
    let mut listed = Vec::new();
    tool_directory_paths("ebin", dir.path(), &mut listed).expect("listing");
    let read: Vec<(String, String)> = listed
        .into_iter()
        .map(|(rel, exec)| (rel, fs::read_to_string(exec).expect("listed file")))
        .collect();
    assert_eq!(
        read,
        [
            ("ebin/a.app".to_owned(), "a.app".to_owned()),
            ("ebin/b.beam".to_owned(), "b.beam".to_owned()),
            ("ebin/sub/c.beam".to_owned(), "sub/c.beam".to_owned()),
        ]
    );
}

#[test]
fn a_tool_that_cannot_start_fails_the_pipeline_and_writes_no_result() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let source = dir.path().join("a.toml");
    fs::write(&source, b"a = 1\n").expect("source");
    let request = dir.path().join("request.json");
    let document = serde_json::json!({
        "schema_version": 1i32,
        "producer": "//pkg:a",
        "capability": "lint",
        "stages": [{"tool": "taplo", "classes": ["toml"], "sources": ["a.toml"]}],
        "sources": [{"workspace": "a.toml", "exec": source.display().to_string()}],
        "tools": {"taplo": {"binary": "external/taplo/taplo", "files": [], "env": [], "upstream": []}},
    });
    fs::write(&request, document.to_string()).expect("request");
    let output = dir.path().join("out.pb");
    let error = run_request(
        &request.display().to_string(),
        &output.display().to_string(),
        None,
        |_, _, _| Err(io::Error::from(io::ErrorKind::NotFound)),
    )
    .expect_err("a tool that cannot start");
    assert!(
        matches!(error, RunnerError::PipelineFailed { ref detail } if detail.contains("taplo")),
        "{error:?}"
    );
    assert!(!output.exists(), "{}", output.display());
}

#[test]
fn a_result_that_is_invalid_or_has_nowhere_to_go_is_an_error() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let output = dir.path().join("out.pb").display().to_string();
    assert!(matches!(
        write_result(&QualityResult::default(), &output),
        Err(RunnerError::InvalidResult { .. })
    ));
    let valid = QualityResult {
        capability: Capability::Lint.into(),
        convergence: Convergence::Stable.into(),
        producer: "//pkg:a".to_owned(),
        stages: vec![Stage {
            class_ids: vec!["toml".to_owned()],
            source_paths: vec!["a.toml".to_owned()],
            tool_id: "taplo".to_owned(),
        }],
        ..QualityResult::default()
    };
    let blocked = dir.path().join("file/out.pb").display().to_string();
    fs::write(dir.path().join("file"), b"").expect("file");
    let error = write_result(&valid, &blocked).expect_err("a file as the parent");
    assert!(
        matches!(error, RunnerError::UnwritableOutput { output: ref named, .. } if *named == blocked),
        "{error:?}"
    );
}
