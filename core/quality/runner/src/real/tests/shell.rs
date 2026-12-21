use super::*;
use std::fs;

static SHFMT_BUDGET_SPAWNS: SpawnLog = SpawnLog::new();
static SHFMT_FALLBACK_SPAWNS: SpawnLog = SpawnLog::new();

fn partial_shfmt(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let files = file_args(argv, "sh");
    SHFMT_FALLBACK_SPAWNS.record(&files);
    let mut broken = false;
    for file in &files {
        if fs::read_to_string(file)?.contains("BROKEN") {
            broken = true;
            break;
        }
    }
    for file in &files {
        let bytes = fs::read(file)?;
        let written = if broken {
            b"PARTIAL\n".to_vec()
        } else {
            trimmed(&bytes)
        };
        fs::write(file, written)?;
    }
    ok_output(i32::from(broken), String::new())
}

fn sh_stage(count: usize, pad: usize) -> (crate::StageSpec, BTreeMap<String, String>) {
    let mut current = BTreeMap::new();
    for index in 0..count {
        let _prev = current.insert(
            format!("bin/s{index:04}{}.sh", "s".repeat(pad)),
            "echo  \n".to_owned(),
        );
    }
    let refs: Vec<&str> = current.keys().map(String::as_str).collect();
    (stage("shfmt", &["shell"], &refs), current)
}

#[test]
fn batch_fix_failure_falls_back_to_single_files() {
    SHFMT_FALLBACK_SPAWNS.reset();
    let (spec, mut current) = sh_stage(4, 0);
    let broken = spec.source_paths[2].clone();
    let _prev = current.insert(broken.clone(), "BROKEN  \n".to_owned());
    let backend = backend_for("shfmt", plain_tool(), partial_shfmt);
    let known = BTreeSet::new();
    let mut session = real_fix::FixSession::new(&backend, "format", &known);
    let fixed = session
        .fix(0, &spec, &current, &spec.source_paths)
        .expect("fallback fixes");
    session.close().expect("session closes");
    let names: Vec<String> = (0..4).map(|index| format!("s{index:04}.sh")).collect();
    let mut want = vec![names.clone()];
    want.extend(names.into_iter().map(|name| vec![name]));
    assert_eq!(
        SHFMT_FALLBACK_SPAWNS.spawns(),
        want,
        "the failed batch is retried one file per spawn"
    );
    for (path, text) in &fixed {
        let expected = if *path == broken {
            "BROKEN  \n"
        } else {
            "echo\n"
        };
        assert_eq!(text, expected, "{path}");
    }
    assert_eq!(fixed.len(), 4);
}

fn budget_shfmt(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    SHFMT_BUDGET_SPAWNS.record(&file_args(argv, "sh"));
    assert_within_budget(argv);
    partial_shfmt(argv, cwd, env)
}

#[test]
fn large_fix_selection_splits_within_argv_budget() {
    SHFMT_BUDGET_SPAWNS.reset();
    let (spec, current) = sh_stage(300, 120);
    let backend = backend_for("shfmt", plain_tool(), budget_shfmt);
    let known = BTreeSet::new();
    let mut session = real_fix::FixSession::new(&backend, "format", &known);
    let fixed = session
        .fix(0, &spec, &current, &spec.source_paths)
        .expect("batches fix");
    session.close().expect("session closes");
    let spawns = SHFMT_BUDGET_SPAWNS.spawns();
    assert!(
        1 < spawns.len() && spawns.len() < spec.source_paths.len(),
        "the files share batches that each fit the argv budget: {spawns:?}"
    );
    let names: Vec<String> = spawns.concat();
    let want: Vec<String> = spec
        .source_paths
        .iter()
        .map(|path| path.rsplit('/').next().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(names, want, "each file goes to exactly one batch");
    assert_eq!(fixed.len(), 300);
    assert!(fixed.values().all(|text| text == "echo\n"));
}
