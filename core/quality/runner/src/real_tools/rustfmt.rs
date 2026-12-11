use super::super::real_fixtures::*;
use super::super::*;
use super::shared::{SpawnLog, file_args, ok_output, trimmed};
use core::fmt::Write as _;
use quality_result::proto::Convergence;

static RUSTFMT_SESSION_LOG: SpawnLog = std::sync::Mutex::new(Vec::new());

fn multi_rustfmt(log: &SpawnLog, argv: &[OsString], cwd: &Path) -> io::Result<ChildOutput> {
    let files = file_args(argv, "rs");
    let check = argv.iter().any(|arg| arg == "--check");
    log.lock()
        .map_err(|_poisoned| io::Error::other("spawn log is poisoned"))?
        .push((check, cwd.to_path_buf(), files.len()));
    let mut stdout = String::new();
    for file in &files {
        let bytes = std::fs::read(file)?;
        let fixed = trimmed(&bytes);
        if fixed != bytes {
            if check {
                write!(stdout, "Diff in {}:1:\n-x  \n+x\n", file.display())
                    .map_err(io::Error::other)?;
            } else {
                std::fs::write(file, fixed)?;
            }
        }
    }
    ok_output(i32::from(!stdout.is_empty()), stdout)
}

fn session_rustfmt(
    argv: &[OsString],
    cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    multi_rustfmt(&RUSTFMT_SESSION_LOG, argv, cwd)
}

#[test]
fn rustfmt_fix_spawns_once_per_stage_per_round_in_one_scratch() {
    let names: Vec<String> = (0_usize..20)
        .map(|index| format!("src/m{index:02}.rs"))
        .collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let stages = vec![stage("rustfmt", &["rust"], &refs)];
    let files: Vec<crate::FileInput> = names
        .iter()
        .enumerate()
        .map(|(index, name)| file(name, if index == 7 { "x  \n" } else { "x\n" }))
        .collect();
    let backend = backend_for("rustfmt", rustfmt_tool(), session_rustfmt);
    let result = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect("pipeline runs");
    assert_eq!(result.convergence, Convergence::Stable as i32);
    assert_eq!(result.replacements.len(), 1);
    let log = RUSTFMT_SESSION_LOG.lock().expect("log").clone();
    let shape: Vec<(bool, usize)> = log
        .iter()
        .map(|entry| {
            let check = &entry.0;
            let count = &entry.2;
            (*check, *count)
        })
        .collect();
    assert_eq!(shape, vec![(true, 20), (false, 20), (false, 1), (true, 20)]);
    assert_eq!(log[1].1, log[2].1, "fix spawns share one scratch");
    assert_ne!(log[0].1, log[1].1, "diagnose keeps its own scratch");
}

fn never_spawns(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Err(io::Error::other(format!("unexpected spawn: {argv:?}")))
}

fn assert_keeps_without_scratch(tool_id: &str, tool: RealTool, capability: &str) {
    let parent = dx_test_scratch::scratch("dx-quality-").expect("scratch parent");
    let backend = RealBackend {
        tools: BTreeMap::from([(tool_id.to_owned(), tool)]),
        scratch_parent: parent.path().to_path_buf(),
        scratch_roots: RefCell::default(),
        replay: None,
        spawn: never_spawns,
        applied_clippy: RefCell::default(),
        argv_limit: commands::windows_argv_limit,
        shard: String::new(),
        unsafe_fixes: false,
        last_stderr: RefCell::default(),
    };
    let spec = stage(tool_id, &["any"], &["a.txt", "b.txt"]);
    let current = BTreeMap::from([
        ("a.txt".to_owned(), "a  \n".to_owned()),
        ("b.txt".to_owned(), "b  \n".to_owned()),
    ]);
    let known = BTreeSet::new();
    let mut session = real_fix::FixSession::new(&backend, capability, &known);
    let fixed = session
        .fix(0, &spec, &current, &spec.source_paths)
        .expect("kept");
    session.close().expect("session closes");
    assert_eq!(fixed, current, "{tool_id} keeps its input");
    let left = std::fs::read_dir(parent.path())
        .expect("list parent")
        .count();
    assert_eq!(left, 0, "{tool_id} made no scratch");
}

#[test]
fn diagnose_only_stage_makes_no_fix_spawn() {
    assert_keeps_without_scratch("vale", plain_tool(), "lint");
    assert_keeps_without_scratch("shfmt", plain_tool(), "typecheck");
}

#[test]
fn format_only_tool_outside_format_makes_no_scratch() {
    assert_keeps_without_scratch("prettier", plain_tool(), "lint");
    let backend = backend_for("graphql_eslint", plain_tool(), never_spawns);
    let known = BTreeSet::new();
    let mut session = real_fix::FixSession::new(&backend, "lint", &known);
    let spec = stage("graphql_eslint", &["graphql"], &["a.graphql"]);
    let current = single("a.graphql", "type A\n");
    let err = session
        .fix(0, &spec, &current, &spec.source_paths)
        .expect_err("config is required");
    assert!(err.to_string().contains("invariant"), "{err}");
}
