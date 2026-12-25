use super::*;
use crate::split;
use quality_exec_schema::schema::EXECROOT;
use quality_request::request::Listed;

fn listed(text: &str) -> Listed {
    Listed {
        name: "list-0".to_owned(),
        text: text.to_owned(),
    }
}

fn staged(
    tool_id: &str,
    entry: &RequestTool,
    sources: &[(String, String)],
) -> Result<Vec<(String, Vec<u8>)>, RunnerError> {
    let mut out = Vec::new();
    for (rel, exec) in split::tool_paths(tool_id, entry, &SourcePaths::of(sources))? {
        stage_tool_file(tool_id, &rel, &exec, &mut out)?;
    }
    Ok(out)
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
    let scan = listed(&format!(
        "dx-phpstan/scan/pkg/owned.php\t{owned}\ndx-phpstan/scan/pkg/dep.php\t{dep}\n",
        owned = owned.display(),
        dep = dep.display(),
    ));
    let pkg = listed(&format!(
        "dx-phpstan/pkg/pkg/dep.php\t{dep}\ndx-phpstan/pkg/pkg/other.php\t{other}\n",
        dep = dep.display(),
        other = other.display(),
    ));
    let entry = RequestTool {
        args: Vec::new(),
        binary: None,
        classpath_lists: Vec::new(),
        config_rel: None,
        dep_lists: vec![scan, pkg],
        dialect: None,
        dll_lists: Vec::new(),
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
    let files = staged("phpstan", &entry, &sources).expect("tool files");
    assert_eq!(
        files,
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
        dll_lists: Vec::new(),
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
    let files = staged("dialyzer", &entry, &[]).expect("tool files");
    assert_eq!(
        files,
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
        jar(Runtime, "//app:app", "app/libapp.jar", "bin/app/libapp.jar"),
        jar(
            Compile,
            "//app:app",
            "app/libapp-hjar.jar",
            "bin/app/libapp-hjar.jar",
        ),
        jar(Runtime, "//dep:dep", "dep/libdep.jar", "bin/dep/libdep.jar"),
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
fn auxiliary_classpath_puts_fallback_jars_after_every_other_jar() {
    let list = listed(
        "fallback\t//jdk:classes\tjdk/platformclasspath.jar\tbazel-out/exec/jdk/platformclasspath.jar\n\
         extra\t//sdk:android\t../sdk/android.jar\texternal/sdk/android.jar\n\
         runtime\t//dep:dep\tdep/libdep.jar\tbazel-out/target/dep/libdep.jar\n",
    );
    let jars = read_classpath_list("spotbugs", &list).expect("jars");
    assert_eq!(
        auxiliary_classpath("spotbugs", &jars),
        [
            (
                "dx-spotbugs/aux/0-libdep.jar",
                "bazel-out/target/dep/libdep.jar"
            ),
            ("dx-spotbugs/aux/1-android.jar", "external/sdk/android.jar"),
            (
                "dx-spotbugs/aux/2-platformclasspath.jar",
                "bazel-out/exec/jdk/platformclasspath.jar"
            ),
        ]
        .map(|(rel, exec)| (rel.to_owned(), exec.to_owned()))
    );
}

#[test]
fn classpath_lists_stage_the_deduped_auxiliary_jars() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let full = dir.path().join("libdep.jar");
    fs::write(&full, b"full").expect("file");
    let header = dir.path().join("libdep-hjar.jar");
    fs::write(&header, b"header").expect("file");
    let list = listed(&format!(
        "runtime\t//dep:dep\tdep/libdep.jar\t{full}\ncompile\t//dep:dep\tdep/libdep-hjar.jar\t{header}\n",
        full = full.display(),
        header = header.display(),
    ));
    let entry = RequestTool {
        args: Vec::new(),
        binary: None,
        classpath_lists: vec![list],
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        dll_lists: Vec::new(),
        edition: None,
        env: Vec::new(),
        file_lists: Vec::new(),
        files: Vec::new(),
        path_tools: Vec::new(),
        search_lists: Vec::new(),
        search_paths: Vec::new(),
        upstream: vec![PathBuf::from("out/spotbugs.diag")],
    };
    let files = staged("spotbugs", &entry, &[]).expect("tool files");
    assert_eq!(
        files,
        [("dx-spotbugs/aux/0-libdep.jar".to_owned(), b"full".to_vec())]
    );
    for bad in [
        "runtime\t//dep:dep\tdep/libdep.jar\n",
        "source\t\ta.jar\ta.jar\n",
        "runtime\t\t\ta.jar\n",
    ] {
        let path = listed(bad);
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
    let list = listed(&format!(
        "pkg/a.ts\t{config}\npkg/dep.d.ts\t{types}\npkg/tsconfig.json\t{config}\npkg/dep.d.ts\t{config}\n",
        config = config.display(),
        types = types.display(),
    ));
    let entry = RequestTool {
        args: Vec::new(),
        binary: None,
        classpath_lists: Vec::new(),
        config_rel: None,
        dep_lists: Vec::new(),
        dialect: None,
        dll_lists: Vec::new(),
        edition: None,
        env: Vec::new(),
        file_lists: vec![list],
        files: vec![("pkg/tsconfig.json".to_owned(), types.display().to_string())],
        path_tools: Vec::new(),
        search_lists: Vec::new(),
        search_paths: Vec::new(),
        upstream: vec![PathBuf::from("out/eslint.diag")],
    };
    let files = staged(
        "eslint",
        &entry,
        &[("pkg/a.ts".to_owned(), "out/a.ts".to_owned())],
    )
    .expect("tool files");
    assert_eq!(
        files,
        [
            ("pkg/tsconfig.json".to_owned(), b"export {};".to_vec()),
            ("pkg/dep.d.ts".to_owned(), b"export {};".to_vec()),
        ]
    );
    let bad = listed("no-tab\n");
    let bad_entry = RequestTool {
        file_lists: vec![bad],
        files: Vec::new(),
        ..entry
    };
    match staged("eslint", &bad_entry, &[]) {
        Err(RunnerError::UnreadableToolFile { detail, .. }) => {
            assert!(detail.contains("no-tab"), "{detail}");
        }
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("a malformed file list must fail"),
    }
}

#[test]
fn request_tools_become_real_tools() {
    let dir = dx_test_scratch::tempdir("dx-quality-");
    let file = dir.path().join("ruff.toml");
    fs::write(&file, b"line-length = 1\n").expect("tool file");
    let venv = dir.path().join("venv");
    let site = venv.join("lib/python3.12/site-packages");
    fs::create_dir_all(&site).expect("layout");
    let entry = RequestTool {
        args: Vec::new(),
        binary: Some(PathBuf::from("bin/ruff")),
        classpath_lists: Vec::new(),
        config_rel: Some("ruff.toml".to_owned()),
        dep_lists: Vec::new(),
        dialect: None,
        dll_lists: Vec::new(),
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
    let tool = split::split_tool("ruff", &entry, &SourcePaths::default()).expect("tool");
    assert_eq!(tool.binary, PathBuf::from("bin/ruff"));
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
    assert_eq!(tool.upstream_diagnostics, [PathBuf::from("out/ruff.diag")]);
    let ty = split::split_tool("ty", &entry, &SourcePaths::default()).expect("ty");
    assert_eq!(ty.search_paths, [Path::new(EXECROOT).join(site)]);
    let upstream_only = RequestTool {
        args: Vec::new(),
        binary: None,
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
        search_lists: Vec::new(),
        search_paths: Vec::new(),
        upstream: vec![PathBuf::from("/abs/ty.diag")],
    };
    let ty_tool =
        split::split_tool("ty", &upstream_only, &SourcePaths::default()).expect("upstream only");
    assert_eq!(ty_tool.binary, PathBuf::new());
    assert_eq!(
        ty_tool.upstream_diagnostics,
        [PathBuf::from("/abs/ty.diag")]
    );
    let missing = RequestTool {
        config_rel: Some("ty.toml".to_owned()),
        files: vec![(
            "ty.toml".to_owned(),
            dir.path().join("absent.toml").display().to_string(),
        )],
        ..upstream_only
    };
    match split::split_tool("ty", &missing, &SourcePaths::default()) {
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
