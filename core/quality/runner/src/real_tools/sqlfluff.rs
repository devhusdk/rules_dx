use super::super::real_fixtures::*;
use super::super::*;
use super::common::*;
use super::shared::fake_check;

const SQL_DIRTY: &str = "select a,b from t\n";
const SQL_CLEAN: &str = "select a from t\n";

static SQLFLUFF_SPAWNS: SpawnCount = SpawnCount::new();

const SQLFLUFF_CONFIG: &str = "[sqlfluff]\ntemplater = raw\n";

thread_local! {
    static SQLFLUFF_FORMAT_ARGV: RefCell<Vec<Vec<String>>> = const { RefCell::new(Vec::new()) };
}

thread_local! {
    static SQLFLUFF_DIALECT_RUNS: RefCell<Vec<(String, Vec<String>)>> =
        const { RefCell::new(Vec::new()) };
}

thread_local! {
    static SQLFLUFF_NESTED_ARGV: RefCell<Vec<Vec<String>>> = const { RefCell::new(Vec::new()) };
}

fn sqlfluff_tool(config: &str) -> RealTool {
    RealTool {
        config_rel: Some("sql/.sqlfluff".to_owned()),
        tool_files: vec![("sql/.sqlfluff".to_owned(), config.as_bytes().to_vec())],
        ..plain_tool()
    }
}

fn sqlfluff_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fake_check(
        env.iter().all(|entry| {
            let key = &entry.0;
            key != "HOME"
        }),
        "HOME leaked",
    )?;
    let _unused_19 = SQLFLUFF_SPAWNS.bump();
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        words[..3] == ["lint", "--format", "json"],
        "sqlfluff must run lint --format json",
    )?;
    let config_at = words
        .iter()
        .position(|arg| arg == "--config")
        .ok_or_else(|| io::Error::other("sqlfluff got no --config"))?;
    fake_check(
        Path::new(&words[config_at + 1]).is_file(),
        "config file exists",
    )?;
    fake_check(
        words[config_at + 2] == "--dialect",
        "sqlfluff argv is missing --dialect",
    )?;
    fake_check(
        words[config_at + 4] == "--ignore-local-config",
        "sqlfluff argv is missing --ignore-local-config",
    )?;
    let separator = words
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("sqlfluff argv has no -- separator"))?;
    let mut entries = Vec::new();
    let mut dirty = false;
    for name in &words[separator + 1..] {
        let violations = if std::fs::read_to_string(name)?.contains("a,b") {
            dirty = true;
            r#"{"start_line_no":1,"start_line_pos":9,"code":"LT01","description":"Expected single whitespace.","name":"layout.spacing","warning":false}"#
        } else {
            ""
        };
        entries.push(format!(
            r#"{{"filepath":"{name}","violations":[{violations}],"statistics":{{}},"timings":{{}}}}"#,
name = json_escape(name)
        ));
    }
    Ok(ChildOutput {
        code: Some(i32::from(dirty)),
        stdout: format!("[{}]", entries.join(",")).into_bytes(),
        stderr: Vec::new(),
    })
}

fn sqlfluff_usage_error(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(2),
        stdout: Vec::new(),
        stderr: b"User Error: No dialect was specified.\n".to_vec(),
    })
}

fn sqlfluff_malformed(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"not json".to_vec(),
        stderr: Vec::new(),
    })
}

fn sqlfluff_skips_every_file(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"[]".to_vec(),
        stderr: b"WARNING    Length of file is over the limit. Skipping".to_vec(),
    })
}

fn sqlfluff_crash(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: None,
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn sqlfluff_missing_binary(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Err(io::Error::new(io::ErrorKind::NotFound, "no such file"))
}

#[test]
fn sqlfluff_lints_every_file_in_one_run_and_stays_check_only() {
    let backend = backend_for("sqlfluff", sqlfluff_tool(SQLFLUFF_CONFIG), sqlfluff_fake);
    let mut files = single("db/a.sql", SQL_DIRTY);
    let _unused_20 = files.insert("db/b.sql".to_owned(), SQL_CLEAN.to_owned());
    let before = SQLFLUFF_SPAWNS.get();
    let findings = backend
        .diagnose("sqlfluff", "lint", &files)
        .expect("diagnosed");
    assert_eq!(SQLFLUFF_SPAWNS.get() - before, 1);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "db/a.sql");
    assert_eq!(findings[0].rule_id, "LT01");
    assert_eq!(findings[0].tool_id, "sqlfluff");
    assert_eq!(
        backend
            .apply_fix("sqlfluff", "db/a.sql", SQL_DIRTY, "lint")
            .expect("check-only"),
        SQL_DIRTY
    );
}

#[test]
fn sqlfluff_without_a_config_is_refused() {
    let backend = backend_for("sqlfluff", plain_tool(), sqlfluff_fake);
    let before = SQLFLUFF_SPAWNS.get();
    let err = backend
        .diagnose("sqlfluff", "lint", &single("db/a.sql", SQL_CLEAN))
        .expect_err("needs a config");
    assert!(
        err.to_string()
            .contains("invariant: sqlfluff reached the runner with no bound config"),
        "{err}"
    );
    assert_eq!(SQLFLUFF_SPAWNS.get(), before);
}

#[test]
fn sqlfluff_refuses_a_config_the_preflight_rejects() {
    for config in [
        "[sqlfluff]\ndialect = postgres\n",
        "[sqlfluff]\ntemplater = dbt\n",
        "[sqlfluff]\n[sqlfluff:templater:jinja]\nload_macros_from_path = m\n",
    ] {
        let err = backend_for("sqlfluff", sqlfluff_tool(config), sqlfluff_fake)
            .diagnose("sqlfluff", "lint", &single("db/a.sql", SQL_CLEAN))
            .expect_err(config);
        assert!(err.to_string().contains("sqlfluff config"), "{err}");
    }
}

#[test]
fn sqlfluff_refuses_inline_directives_that_load_files() {
    let sql = "-- sqlfluff:templater:jinja:library_path:/some/dir\nselect a from t\n";
    let err = backend_for("sqlfluff", sqlfluff_tool(SQLFLUFF_CONFIG), sqlfluff_fake)
        .diagnose("sqlfluff", "lint", &single("db/a.sql", sql))
        .expect_err("inline library_path");
    assert!(
        err.to_string().contains("inline sqlfluff directive"),
        "{err}"
    );
}

#[test]
fn sqlfluff_failures_are_never_clean() {
    let one = single("db/a.sql", SQL_CLEAN);
    for spawn in [
        sqlfluff_usage_error,
        sqlfluff_malformed,
        sqlfluff_skips_every_file,
        sqlfluff_crash,
        sqlfluff_missing_binary,
    ] {
        let _unused_21 = backend_for("sqlfluff", sqlfluff_tool(SQLFLUFF_CONFIG), spawn)
            .diagnose("sqlfluff", "lint", &one)
            .expect_err("a failed run is an error");
    }
}

#[test]
fn sqlfluff_has_no_delegated_mode() {
    let tool = RealTool {
        upstream_diagnostics: vec![PathBuf::from("/fake/up.json")],
        ..sqlfluff_tool(SQLFLUFF_CONFIG)
    };
    let err = backend_for("sqlfluff", tool, sqlfluff_fake)
        .diagnose("sqlfluff", "lint", &single("db/a.sql", SQL_CLEAN))
        .expect_err("delegated");
    assert!(err.to_string().contains("no delegated mode"), "{err}");
}

fn sqlfluff_format_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    SQLFLUFF_FORMAT_ARGV.with(|log| log.borrow_mut().push(words.clone()));
    if words[0] != "format" {
        return sqlfluff_fake(argv, cwd, env);
    }
    fake_check(
        words[1] == "--config",
        "sqlfluff format must pass --config first",
    )?;
    fake_check(
        words[3] == "--dialect",
        "sqlfluff format must pass --dialect",
    )?;
    fake_check(
        words[5] == "--ignore-local-config",
        "sqlfluff format must pass --ignore-local-config",
    )?;
    let separator = words
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("sqlfluff argv has no -- separator"))?;
    for name in &words[separator + 1..] {
        let text = std::fs::read_to_string(name)?;
        std::fs::write(name, text.replace("a,b", "a, b"))?;
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
fn sqlfluff_format_check_lints_with_only_the_format_rules() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_tool("[sqlfluff]\nexclude_rules = LT01\n"),
        sqlfluff_format_fake,
    );
    SQLFLUFF_FORMAT_ARGV.with(|log| log.borrow_mut().clear());
    let findings = backend
        .diagnose("sqlfluff", "format", &single("db/a.sql", SQL_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    let calls = SQLFLUFF_FORMAT_ARGV.with(|log| log.borrow().clone());
    let argv = calls.last().expect("spawned");
    let at = argv
        .iter()
        .position(|arg| arg == "--rules")
        .expect("--rules");
    assert_eq!(argv[at + 1], commands::SQLFLUFF_FORMAT_RULES);
    let clean = backend
        .diagnose("sqlfluff", "format", &single("db/a.sql", SQL_CLEAN))
        .expect("diagnosed");
    assert_eq!(clean, []);
}

fn sqlfluff_dialect_fake(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let words: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let at = words
        .iter()
        .position(|arg| arg == "--dialect")
        .ok_or_else(|| io::Error::other("sqlfluff got no --dialect flag"))?;
    let separator = words
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("sqlfluff argv has no -- separator"))?;
    let names: Vec<String> = words[separator + 1..].to_vec();
    let entries: Vec<String> = names
        .iter()
        .map(|name| {
            format!(
                r#"{{"filepath":"{name}","violations":[],"statistics":{{}},"timings":{{}}}}"#,
                name = json_escape(name)
            )
        })
        .collect();
    let files = names
        .iter()
        .map(|name| name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned())
        .collect();
    SQLFLUFF_DIALECT_RUNS.with(|log| log.borrow_mut().push((words[at + 1].clone(), files)));
    Ok(ChildOutput {
        code: Some(0),
        stdout: format!("[{}]", entries.join(",")).into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn sqlfluff_dialect_comes_from_the_tool_or_the_file_suffix() {
    let mut files = single("db/a.sql", SQL_CLEAN);
    let _unused_22 = files.insert("db/b.postgresql.sql".to_owned(), SQL_CLEAN.to_owned());
    let _unused_23 = files.insert("db/c.transactsql.sql".to_owned(), SQL_CLEAN.to_owned());
    SQLFLUFF_DIALECT_RUNS.with(|log| log.borrow_mut().clear());
    let _unused_24 = backend_for(
        "sqlfluff",
        sqlfluff_tool(SQLFLUFF_CONFIG),
        sqlfluff_dialect_fake,
    )
    .diagnose("sqlfluff", "lint", &files)
    .expect("diagnosed");
    let mut runs = SQLFLUFF_DIALECT_RUNS.with(|log| log.borrow().clone());
    runs.sort();
    let want = |dialect: &str, file: &str| (dialect.to_owned(), vec![file.to_owned()]);
    assert_eq!(
        runs,
        [
            want("ansi", "a.sql"),
            want("postgres", "b.postgresql.sql"),
            want("tsql", "c.transactsql.sql"),
        ]
    );
    SQLFLUFF_DIALECT_RUNS.with(|log| log.borrow_mut().clear());
    let tool = RealTool {
        dialect: Some("sparksql".to_owned()),
        ..sqlfluff_tool(SQLFLUFF_CONFIG)
    };
    let _unused_25 = backend_for("sqlfluff", tool, sqlfluff_dialect_fake)
        .diagnose("sqlfluff", "lint", &files)
        .expect("diagnosed");
    let sparksql_runs = SQLFLUFF_DIALECT_RUNS.with(|log| log.borrow().clone());
    assert_eq!(sparksql_runs.len(), 1);
    assert_eq!(sparksql_runs[0].0, "sparksql");
    assert_eq!(sparksql_runs[0].1.len(), 3);
}

#[test]
fn sqlfluff_refuses_a_dialect_it_does_not_know() {
    let tool = RealTool {
        dialect: Some("n1ql".to_owned()),
        ..sqlfluff_tool(SQLFLUFF_CONFIG)
    };
    let err = backend_for("sqlfluff", tool, sqlfluff_dialect_fake)
        .diagnose("sqlfluff", "lint", &single("db/a.sql", SQL_CLEAN))
        .expect_err("unknown dialect");
    assert!(err.to_string().contains("`n1ql` dialect"), "{err}");
}

#[test]
fn sqlfluff_format_refuses_a_config_the_preflight_rejects() {
    for config in [
        "[sqlfluff]\ntemplater = dbt\n",
        "[sqlfluff]\ndialect = ansi\n",
    ] {
        let backend = backend_for("sqlfluff", sqlfluff_tool(config), sqlfluff_format_fake);
        let check = backend
            .diagnose("sqlfluff", "format", &single("db/a.sql", SQL_CLEAN))
            .expect_err(config);
        assert!(check.to_string().contains("sqlfluff config"), "{check}");
        let fix = backend
            .apply_fix("sqlfluff", "db/a.sql", SQL_DIRTY, "format")
            .expect_err(config);
        assert!(fix.to_string().contains("sqlfluff config"), "{fix}");
    }
}

#[test]
fn sqlfluff_format_fix_refuses_inline_directives_that_load_files() {
    let sql = "-- sqlfluff:templater:jinja:library_path:/some/dir\nselect a,b from t\n";
    let err = backend_for(
        "sqlfluff",
        sqlfluff_tool(SQLFLUFF_CONFIG),
        sqlfluff_format_fake,
    )
    .apply_fix("sqlfluff", "db/a.sql", sql, "format")
    .expect_err("inline library_path");
    assert!(
        err.to_string().contains("inline sqlfluff directive"),
        "{err}"
    );
}

#[test]
fn sqlfluff_format_fix_rewrites_and_lint_fix_stays_check_only() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_tool(SQLFLUFF_CONFIG),
        sqlfluff_format_fake,
    );
    let fixed = backend
        .apply_fix("sqlfluff", "db/a.sql", SQL_DIRTY, "format")
        .expect("formatted");
    assert_eq!(fixed, "select a, b from t\n");
    assert_eq!(
        backend
            .apply_fix("sqlfluff", "db/a.sql", SQL_DIRTY, "lint")
            .expect("check-only"),
        SQL_DIRTY
    );
}

fn sqlfluff_nested_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    SQLFLUFF_NESTED_ARGV.with(|log| log.borrow_mut().push(words.clone()));
    fake_check(
        words.iter().any(|arg| arg == "--ignore-local-config"),
        "sqlfluff nested run must ignore local config",
    )?;
    if words[0] == "format" {
        return sqlfluff_format_fake(argv, cwd, env);
    }
    sqlfluff_fake(argv, cwd, env)
}

fn sqlfluff_nested_tool(nested: &str) -> RealTool {
    let mut tool = sqlfluff_tool(SQLFLUFF_CONFIG);
    tool.tool_files
        .push(("sql/sub/.sqlfluff".to_owned(), nested.as_bytes().to_vec()));
    tool
}

fn nested_config_args(files: &[&str]) -> Vec<Vec<String>> {
    SQLFLUFF_NESTED_ARGV.with(|log| {
        log.borrow()
            .iter()
            .filter(|args| {
                let separator = args.iter().position(|arg| arg == "--").expect("separator");
                files
                    .iter()
                    .any(|file| args[separator + 1..].iter().any(|arg| arg.ends_with(file)))
            })
            .cloned()
            .collect()
    })
}

#[test]
fn sqlfluff_nested_configs_split_the_run_by_directory() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_nested_tool("[sqlfluff]\ntemplater = placeholder\n"),
        sqlfluff_nested_fake,
    );
    let mut files = single("sql/a_nested_check.sql", SQL_DIRTY);
    let _unused_26 = files.insert(
        "sql/sub/b_nested_check.sql".to_owned(),
        SQL_CLEAN.to_owned(),
    );
    let findings = backend
        .diagnose("sqlfluff", "lint", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    let runs = nested_config_args(&["a_nested_check.sql", "b_nested_check.sql"]);
    assert_eq!(runs.len(), 2);
    let config = |args: &Vec<String>| {
        let at = args
            .iter()
            .position(|arg| arg == "--config")
            .expect("config");
        args[at + 1].clone()
    };
    assert_ne!(config(&runs[0]), config(&runs[1]));
    let merged = runs
        .iter()
        .map(config)
        .find(|path| path.contains(".dx-sqlfluff"))
        .expect("merged config");
    assert!(merged.ends_with(".sqlfluff"));
}

#[test]
fn sqlfluff_without_nested_configs_keeps_the_bound_config() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_tool(SQLFLUFF_CONFIG),
        sqlfluff_nested_fake,
    );
    let mut files = single("sql/a_plain.sql", SQL_CLEAN);
    let _unused_27 = files.insert("sql/sub/b_plain.sql".to_owned(), SQL_CLEAN.to_owned());
    let _unused_28 = backend
        .diagnose("sqlfluff", "lint", &files)
        .expect("diagnosed");
    let runs = nested_config_args(&["a_plain.sql", "b_plain.sql"]);
    assert_eq!(runs.len(), 1);
    assert!(runs[0].iter().all(|arg| !arg.contains(".dx-sqlfluff")));
}

#[test]
fn sqlfluff_refuses_a_nested_config_with_a_banned_templater() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_nested_tool("[sqlfluff]\ntemplater = python\n"),
        sqlfluff_nested_fake,
    );
    let err = backend
        .diagnose("sqlfluff", "lint", &single("sql/sub/c.sql", SQL_CLEAN))
        .expect_err("refused");
    let text = err.to_string();
    assert!(text.contains("sql/sub/.sqlfluff"), "{text}");
    assert!(text.contains("templater"), "{text}");
}

#[test]
fn sqlfluff_format_fix_uses_the_merged_config_below_a_nested_config() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_nested_tool("[sqlfluff]\ntemplater = placeholder\n"),
        sqlfluff_nested_fake,
    );
    let plain = backend
        .apply_fix("sqlfluff", "sql/a_nested_fix.sql", SQL_DIRTY, "format")
        .expect("formatted");
    let nested = backend
        .apply_fix("sqlfluff", "sql/sub/b_nested_fix.sql", SQL_DIRTY, "format")
        .expect("formatted");
    assert_eq!(plain, "select a, b from t\n");
    assert_eq!(nested, "select a, b from t\n");
    let runs = nested_config_args(&["a_nested_fix.sql", "b_nested_fix.sql"]);
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|args| args[0] == "format"));
    let merged = runs
        .iter()
        .filter(|args| args.iter().any(|arg| arg.contains(".dx-sqlfluff")))
        .count();
    assert_eq!(merged, 1);
}
