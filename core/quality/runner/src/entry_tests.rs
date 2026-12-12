use super::*;
use crate::request::ResolveList;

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
        config_rel: None,
        dep_lists: vec![scan, pkg],
        dialect: None,
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: Vec::new(),
        path_tools: Vec::new(),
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
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        edition: None,
        env: Vec::new(),
        file_lists: vec![list],
        files: vec![("pkg/tsconfig.json".to_owned(), types.display().to_string())],
        path_tools: Vec::new(),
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
        search_paths: vec![venv],
        upstream: vec![PathBuf::from("out/ruff.diag")],
    };
    let tool =
        real_tool("ruff", &entry, cwd.as_deref(), &SourcePaths::default()).expect("tool");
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
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: Vec::new(),
        path_tools: Vec::new(),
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
}
