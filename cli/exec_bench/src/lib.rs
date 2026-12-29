use core::iter;
use dx_bep::{TestResultRecord, collect_test_events};
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::verdict::Verdict;
use dx_exec_core::common::{
    BAZEL_NO_TESTS, BAZEL_TESTS_FAILED, Env, bazel_failure_code, check_stdout_write,
    emit_bazel_exit, emit_built, emit_event, emit_started, kept_child, operational, pre_exec,
    report_dx_error, resolve_failed, run_bazel, temp_path_not_utf8,
};
use dx_exec_core::failure::{Failure, error_event_of, report_failure, report_problems};
use dx_exec_reports::skipped_targets::skipped_notice;
use dx_http::Method;
use dx_http::github::{self, GitHub};
use dx_output::{
    BenchmarkEvent, BenchmarkResult, FinishedCounts, NoticeEvent, OutputMode, benchmark_event,
    command_finished, notice_event,
};
use dx_path::host::Os;
use dx_path::state;
use dx_plan::args::Invocation;
use dx_plan::plan::{BuildPlan, WorkflowVerb, bep_path, host_platform_key, plan_workflow};
use dx_plan::resolve::{ResolvedScope, exclude, resolve_for_test, run_label_query_file};
use dx_process::Scope;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::env::VarError;
use std::fs::{self, File};
use std::io::{self, BufReader, Read as _, Write};
use std::path::{Path, PathBuf};

const SCHEMA: &str = "dx-bench/v1";
const BENCH_FILE: &str = "dx-bench.json";
const UNZIPPED_BENCH_FILE: &str = "test.outputs/dx-bench.json";
const ARTIFACT_SUFFIX: &str = "DX_BENCH_ARTIFACT_SUFFIX";
const MAX_ARTIFACT_BYTES: u64 = 256 << 20;
const MAX_BENCH_BYTES: u64 = 16 << 20;
const ARTIFACTS_PER_PAGE: usize = 100;
const ARTIFACT_PAGES: u32 = 10;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Measurement {
    iterations: u64,
    mean: f64,
    name: String,
    stddev: f64,
    unit: String,
}

#[derive(Debug, Deserialize)]
struct BenchFile {
    results: Vec<Measurement>,
    schema: String,
}

#[derive(Debug, Serialize)]
struct TargetResults {
    label: String,
    results: Vec<Measurement>,
}

#[derive(Debug, Default)]
struct Baseline {
    rows: Vec<(Option<String>, Measurement)>,
}

#[derive(Debug, Deserialize)]
struct BaselineFile {
    #[serde(default)]
    results: Vec<Measurement>,
    schema: String,
    #[serde(default)]
    targets: Vec<TargetResultsIn>,
}

#[derive(Debug, Deserialize)]
struct TargetResultsIn {
    label: String,
    results: Vec<Measurement>,
}

impl Baseline {
    fn find(&self, label: &str, name: &str) -> Option<&Measurement> {
        self.rows
            .iter()
            .find(|entry| entry.1.name == name && entry.0.as_deref() == Some(label))
            .or_else(|| {
                self.rows
                    .iter()
                    .find(|entry| entry.1.name == name && entry.0.is_none())
            })
            .map(|entry| &entry.1)
    }

    fn parse(bytes: &[u8]) -> Result<Self, DxError> {
        let file: BaselineFile = serde_json::from_slice(bytes)
            .map_err(|error| DxError::failure(format!("invalid baseline: {error}")))?;
        if file.schema != SCHEMA {
            return Err(DxError::failure(format!(
                "invalid baseline: schema is {:?}, want {SCHEMA:?}",
                file.schema
            )));
        }
        let mut rows: Vec<(Option<String>, Measurement)> =
            file.results.into_iter().map(|row| (None, row)).collect();
        for target in file.targets {
            for row in target.results {
                rows.push((Some(target.label.clone()), row));
            }
        }
        Ok(Self { rows })
    }
}

struct Delta {
    baseline: f64,
    percent: f64,
    regression_beyond_noise: bool,
}

fn delta(row: &Measurement, base: &Measurement) -> Option<Delta> {
    if base.mean <= 0.0f64 {
        return None;
    }
    let change = row.mean - base.mean;
    let noise = 2.0f64 * row.stddev.max(base.stddev);
    Some(Delta {
        baseline: base.mean,
        percent: change / base.mean * 100.0f64,
        regression_beyond_noise: change > noise,
    })
}

fn artifact_suffix(value: Result<String, VarError>) -> Result<String, DxError> {
    match value {
        Ok(suffix) => Ok(suffix),
        Err(VarError::NotPresent) => Ok(String::new()),
        Err(error) => Err(DxError::failure(format!("{ARTIFACT_SUFFIX}: {error}"))),
    }
}

fn load_baseline(
    reference: &str,
    workspace: &Path,
    github: &GitHub,
    scratch: &Path,
) -> Result<Baseline, DxError> {
    let path = workspace.join(reference);
    if path.is_file() {
        let bytes = fs::read(&path).map_err(|error| {
            DxError::from_io(format!("cannot read {}: {error}", path.display()), &error)
        })?;
        return Baseline::parse(&bytes);
    }
    let suffix = artifact_suffix(std::env::var(ARTIFACT_SUFFIX))?;
    let bytes = download_baseline(reference, &suffix, github, scratch)?;
    Baseline::parse(&bytes)
}

fn github_json(github: &GitHub, url: &str) -> Result<Value, DxError> {
    let response = github
        .send(Method::Get, url, None)
        .map_err(|error| DxError::infra(error.to_string()))?;
    if !(200..300).contains(&response.status) {
        return Err(DxError::infra(format!(
            "GitHub answered {} for {url}: {}",
            response.status,
            response.text()
        )));
    }
    serde_json::from_slice(&response.body).map_err(|error| {
        DxError::failure(format!("GitHub sent unreadable JSON for {url}: {error}"))
    })
}

fn branch_artifact(listing: &Value, branch: &str) -> Option<u64> {
    listing
        .pointer("/artifacts")?
        .as_array()?
        .iter()
        .filter(|artifact| {
            artifact.pointer("/expired") == Some(&Value::Bool(false))
                && artifact
                    .pointer("/workflow_run/head_branch")
                    .and_then(Value::as_str)
                    == Some(branch)
                && artifact.pointer("/workflow_run/head_repository_id")
                    == artifact.pointer("/workflow_run/repository_id")
        })
        .max_by_key(|artifact| artifact.pointer("/created_at").and_then(Value::as_str))?
        .pointer("/id")?
        .as_u64()
}

fn find_artifact(github: &GitHub, listing: &str, branch: &str) -> Result<Option<u64>, DxError> {
    for page in 1..=ARTIFACT_PAGES {
        let found = github_json(github, &format!("{listing}&page={page}"))?;
        if let Some(id) = branch_artifact(&found, branch) {
            return Ok(Some(id));
        }
        let listed = found.pointer("/artifacts").and_then(Value::as_array);
        if listed.is_none_or(|artifacts| artifacts.len() < ARTIFACTS_PER_PAGE) {
            break;
        }
    }
    Ok(None)
}

fn download_baseline(
    reference: &str,
    suffix: &str,
    github: &GitHub,
    scratch: &Path,
) -> Result<Vec<u8>, DxError> {
    let platform = host_platform_key()
        .ok_or_else(|| DxError::failure("this platform has no dx-bench artifact"))?;
    let repo_error = |error: dx_http::Error| DxError::failure(error.to_string());
    let name = format!("dx-bench-{platform}{suffix}");
    let listing = github
        .repo_url(&format!(
            "/actions/artifacts?name={}&per_page={ARTIFACTS_PER_PAGE}",
            github::encode(&name)
        ))
        .map_err(repo_error)?;
    let artifact = find_artifact(github, &listing, reference)?
        .ok_or_else(|| DxError::failure(format!("no {name} artifact from branch {reference:?}")))?;
    let archive = scratch.join("baseline.zip");
    let _downloaded = github
        .download(
            &github
                .repo_url(&format!("/actions/artifacts/{artifact}/zip"))
                .map_err(repo_error)?,
            &archive,
            MAX_ARTIFACT_BYTES,
        )
        .map_err(|error| DxError::infra(error.to_string()))?;
    baseline_from_zip(&archive, &name)
}

fn baseline_from_zip(archive: &Path, name: &str) -> Result<Vec<u8>, DxError> {
    let io_error = |error: io::Error| {
        DxError::from_io(format!("cannot read the {name} artifact: {error}"), &error)
    };
    let file = File::open(archive).map_err(io_error)?;
    let mut files: Vec<String> = dx_archive::zip_names(file)
        .map_err(io_error)?
        .into_iter()
        .filter(|entry| {
            Path::new(entry)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();
    let chosen = files
        .iter()
        .find(|entry| entry.rsplit('/').next() == Some("last.json"))
        .or_else(|| files.first())
        .ok_or_else(|| DxError::failure(format!("the {name} artifact holds no json file")))?;
    dx_archive::read_zip_member(archive, chosen, MAX_BENCH_BYTES)
        .map_err(io_error)?
        .ok_or_else(|| DxError::failure(format!("the {name} artifact holds no json file")))
}

fn bench_expression(resolved: &ResolvedScope) -> String {
    exclude::tagged_query(resolved, "dx-bench", |set| format!("tests({set})"))
}

fn parse_bench_file(bytes: &[u8]) -> Result<Vec<Measurement>, DxError> {
    let file: BenchFile = serde_json::from_slice(bytes)
        .map_err(|error| DxError::failure(format!("invalid {BENCH_FILE}: {error}")))?;
    if file.schema != SCHEMA {
        return Err(DxError::failure(format!(
            "invalid {BENCH_FILE}: schema is {:?}, want {SCHEMA:?}",
            file.schema
        )));
    }
    Ok(file.results)
}

fn read_unzipped(path: &Path) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    let _read = file
        .take(MAX_BENCH_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_BENCH_BYTES {
        return Err(io::Error::other(format!(
            "{BENCH_FILE} exceeds {MAX_BENCH_BYTES} bytes"
        )));
    }
    Ok(bytes)
}

fn read_result(result: &TestResultRecord) -> Result<Vec<Measurement>, DxError> {
    let zipped = result
        .files
        .iter()
        .find(|file| file.name.ends_with("outputs.zip"));
    let unzipped = result
        .files
        .iter()
        .find(|file| file.name == UNZIPPED_BENCH_FILE);
    let read = match (zipped, unzipped) {
        (Some(archive), _) => {
            dx_archive::read_zip_member(&archive.exec_path, BENCH_FILE, MAX_BENCH_BYTES)
        }
        (None, Some(file)) => read_unzipped(&file.exec_path).map(Some),
        (None, None) => Ok(None),
    };
    let bytes = read
        .map_err(|error| DxError::infra(format!("cannot read the test outputs: {error}")))?
        .ok_or_else(|| DxError::failure(format!("{BENCH_FILE} was not written")))?;
    parse_bench_file(&bytes)
}

fn render_table(label: &str, results: &[Measurement], baseline: Option<&Baseline>) -> String {
    let mut head: Vec<String> = ["name", "mean", "stddev", "unit"]
        .map(str::to_owned)
        .to_vec();
    if baseline.is_some() {
        head.push("baseline".to_owned());
        head.push("delta %".to_owned());
    }
    let rows: Vec<Vec<String>> = results
        .iter()
        .map(|row| {
            let mut cells = vec![
                row.name.clone(),
                row.mean.to_string(),
                row.stddev.to_string(),
                row.unit.clone(),
            ];
            if let Some(known) = baseline {
                let found = known
                    .find(label, &row.name)
                    .and_then(|base| delta(row, base));
                if let Some(change) = found {
                    cells.push(change.baseline.to_string());
                    cells.push(format!("{:+.1}", change.percent));
                } else {
                    cells.push("-".to_owned());
                    cells.push("-".to_owned());
                }
            }
            cells
        })
        .collect();
    let mut widths = vec![0; head.len()];
    for row in iter::once(&head).chain(rows.iter()) {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let mut text = format!("{label}\n");
    for row in iter::once(&head).chain(rows.iter()) {
        let line: Vec<String> = row
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect();
        text.push_str(line.join("  ").trim_end());
        text.push('\n');
    }
    text
}

fn merged_document(targets: &[TargetResults]) -> Value {
    json!({"schema": SCHEMA, "targets": targets})
}

fn target_event(target: &TargetResults, baseline: Option<&Baseline>) -> BenchmarkEvent {
    BenchmarkEvent {
        results: target
            .results
            .iter()
            .map(|row| {
                let change = baseline
                    .and_then(|known| known.find(&target.label, &row.name))
                    .and_then(|base| delta(row, base));
                BenchmarkResult {
                    baseline: change.as_ref().map(|found| found.baseline),
                    delta_pct: change.as_ref().map(|found| found.percent),
                    iterations: row.iterations,
                    mean: row.mean,
                    name: row.name.clone(),
                    stddev: row.stddev,
                    unit: row.unit.clone(),
                }
            })
            .collect(),
        target: target.label.clone(),
    }
}

fn allocates_again(row: &Measurement, base: &Measurement) -> bool {
    matches!(row.unit.as_str(), "B/op" | "allocs/op") && base.mean == 0.0f64 && row.mean > 0.0f64
}

fn regressions(targets: &[TargetResults], baseline: &Baseline, limit: u32) -> Vec<String> {
    let mut found = Vec::new();
    for target in targets {
        for row in &target.results {
            let Some(base) = baseline.find(&target.label, &row.name) else {
                continue;
            };
            if allocates_again(row, base) {
                found.push(format!(
                    "{}: {} went from 0 to {}",
                    target.label, row.name, row.mean
                ));
            }
            let Some(found_delta) = delta(row, base) else {
                continue;
            };
            if found_delta.percent > f64::from(limit) && found_delta.regression_beyond_noise {
                found.push(format!(
                    "{}: {} is {:.1}% slower than the baseline",
                    target.label, row.name, found_delta.percent
                ));
            }
        }
    }
    found
}

fn uncompared(targets: &[TargetResults], baseline: &Baseline, err: &mut dyn Write) -> Vec<String> {
    let mut compared = false;
    let mut missing = false;
    for target in targets {
        for row in &target.results {
            if baseline.find(&target.label, &row.name).is_some() {
                compared = true;
            } else {
                missing = true;
                dx_output::write_stderr(
                    err,
                    format_args!("dx: no baseline for {}: {}\n", target.label, row.name),
                );
            }
        }
    }
    if compared || !missing || baseline.rows.is_empty() {
        return Vec::new();
    }
    vec!["no result has a baseline, so --max-regression compared nothing".to_owned()]
}

fn write_last(workspace: &Path, document: &Value) -> io::Result<()> {
    let dir = state::local_dir(workspace).join(state::BENCH);
    fs::create_dir_all(&dir)?;
    let mut text = serde_json::to_string_pretty(document).map_err(io::Error::other)?;
    text.push('\n');
    dx_atomic_fs::write_scratch(&dir.join("last.json"), text.as_bytes())
}

fn save_last(
    invocation: &Invocation,
    workspace: &Path,
    document: &Value,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<(), i32> {
    write_last(workspace, document).map_err(|error| {
        operational(
            invocation,
            out,
            err,
            ErrorCode::ReportFailed,
            &format!("could not write .cache/dx/bench/last.json: {error}"),
        )
    })
}

#[inline]
#[must_use]
pub fn execute_bench(invocation: &Invocation, mut env: Env<'_>) -> i32 {
    let baseline = match load_compare_baseline(invocation, &mut env) {
        Ok(baseline) => baseline,
        Err(exit) => return exit,
    };
    let (plan, bep) = match plan_bench(invocation, &mut env) {
        Ok(planned) => planned,
        Err(exit) => return exit,
    };
    let workspace = env.workspace;
    let runner = env.runner;
    let query_runner = env.query_runner;
    let out = env.out;
    let err = env.err;
    if invocation.output == OutputMode::Json
        && let Err(exit) = emit_started(invocation, out)
    {
        return exit;
    }
    if invocation.chatty()
        && let Err(exit) = check_stdout_write(writeln!(out, "{}", plan.summary))
    {
        return exit;
    }
    let bazel_code = match run_bazel(invocation, out, err, workspace, runner, &plan.argv, &[]) {
        Ok(code) => code,
        Err(exit) => {
            dx_atomic_fs::discard_file(&bep);
            return exit;
        }
    };
    let parsed = File::open(&bep)
        .map_err(|error| format!("failed to read build events: {error}"))
        .and_then(|file| {
            collect_test_events(BufReader::new(file), || {
                Some(dx_exec_test_reports::output_locations(
                    invocation,
                    workspace,
                    WorkflowVerb::Bench,
                    query_runner,
                ))
            })
            .map_err(|error| format!("invalid build events: {error}"))
        });
    dx_atomic_fs::discard_file(&bep);
    let events = match parsed {
        Ok(events) => events,
        Err(message) if bazel_code == 0i32 => {
            return operational(invocation, out, err, ErrorCode::InvalidBep, &message);
        }
        Err(_) if invocation.output == OutputMode::Json => {
            return finish(out, bazel_code, bazel_code)
                .err()
                .map_or(bazel_code, |exit| kept_child(err, bazel_code, exit));
        }
        Err(_) => return bazel_code,
    };
    if let Err(exit) = skipped_notice(invocation.output, None, out, err, &events.skipped) {
        return kept_child(err, bazel_code, exit);
    }
    let (targets, mut problems) = passed_targets(&events.results);
    let skipped = (!events.skipped.is_empty())
        .then_some("every benchmark was skipped, so the saved results are unchanged");
    if bazel_code == 0i32
        && problems.is_empty()
        && Verdict::of(targets.len(), false, skipped) == Verdict::Unchecked
    {
        problems.push("no benchmark passed, so there is no result to check".to_owned());
    }
    if let Err(exit) = show_results(invocation.output, out, &targets, baseline.as_ref()) {
        return kept_child(err, bazel_code, exit);
    }
    report_problems(err, ErrorCode::BenchResults, &problems);
    let slower = match (baseline.as_ref(), invocation.bench_regression) {
        (Some(known), Some(limit)) => regressions(&targets, known, limit),
        _ => Vec::new(),
    };
    report_problems(err, ErrorCode::BenchRegression, &slower);
    let uncompared = match (baseline.as_ref(), invocation.bench_regression) {
        (Some(known), Some(_)) if bazel_code == 0i32 => uncompared(&targets, known, err),
        _ => Vec::new(),
    };
    report_problems(err, ErrorCode::BenchCompare, &uncompared);
    let failed = !(problems.is_empty() && slower.is_empty() && uncompared.is_empty());
    let verdict = Verdict::of(targets.len(), failed, skipped);
    let code = if bazel_code == 0i32 {
        verdict.exit_code()
    } else {
        bazel_code
    };
    if let Verdict::Empty(reason) = verdict
        && code == 0i32
    {
        dx_output::write_stderr(err, format_args!("dx: {reason}\n"));
    }
    if verdict == Verdict::Passed
        && code == 0i32
        && let Err(exit) = save_last(invocation, workspace, &merged_document(&targets), out, err)
    {
        return exit;
    }
    if invocation.output != OutputMode::Json {
        return code;
    }
    match emit_problems(
        out,
        &[
            (ErrorCode::BenchResults, &problems),
            (ErrorCode::BenchRegression, &slower),
            (ErrorCode::BenchCompare, &uncompared),
        ],
        code,
    )
    .and_then(|()| finish(out, bazel_code, code))
    {
        Ok(()) => code,
        Err(exit) => kept_child(err, bazel_code, exit),
    }
}

fn show_results(
    output: OutputMode,
    out: &mut dyn Write,
    targets: &[TargetResults],
    baseline: Option<&Baseline>,
) -> Result<(), i32> {
    if output == OutputMode::Json {
        return targets.iter().try_for_each(|target| {
            emit_built(out, benchmark_event(&target_event(target, baseline)))
        });
    }
    let tables: Vec<String> = targets
        .iter()
        .map(|target| render_table(&target.label, &target.results, baseline))
        .collect();
    check_stdout_write(out.write_all(tables.join("\n").as_bytes()))
}

fn emit_problems(
    out: &mut dyn Write,
    groups: &[(ErrorCode, &[String])],
    exit: i32,
) -> Result<(), i32> {
    for &(code, problems) in groups {
        for problem in problems {
            emit_event(out, &error_event_of(&Failure::new(code, problem, exit))?)?;
        }
    }
    Ok(())
}

fn finish(out: &mut dyn Write, bazel_code: i32, code: i32) -> Result<(), i32> {
    if bazel_code != 0i32 {
        let failure = if bazel_code == BAZEL_TESTS_FAILED {
            ErrorCode::TestsFailed
        } else {
            bazel_failure_code(bazel_code)
        };
        emit_bazel_exit(
            out,
            failure,
            &format!("bazel test exited {bazel_code} (see stderr diagnostics)"),
            bazel_code,
        )?;
    }
    emit_event(out, &command_finished(code, &FinishedCounts::default()))
}

fn load_compare_baseline(
    invocation: &Invocation,
    env: &mut Env<'_>,
) -> Result<Option<Baseline>, i32> {
    let Some(reference) = invocation.bench_compare.as_ref() else {
        return Ok(None);
    };
    let workspace = env.workspace;
    if invocation.offline && !workspace.join(reference).is_file() {
        return Err(pre_exec(
            invocation.output,
            env.out,
            env.err,
            &format!(
                "--compare {reference:?} is not a file, and --offline forbids the download of a \
                 CI baseline: pass a dx-bench/v1 file or drop --offline"
            ),
        ));
    }
    let github = GitHub::from_env(dx_process::github_token(), workspace, Path::new("git"));
    let loaded = tempfile::tempdir()
        .map_err(|error| DxError::from_io(error.to_string(), &error))
        .and_then(|scratch| load_baseline(reference, workspace, &github, scratch.path()));
    match loaded {
        Ok(baseline) => Ok(Some(baseline)),
        Err(error) => {
            let compare_error = DxError::new(
                error.kind(),
                format!("cannot compare with {reference:?}: {error}"),
            );
            Err(report_dx_error(
                invocation.output,
                env.out,
                env.err,
                ErrorCode::BenchCompare,
                &compare_error,
            ))
        }
    }
}

fn plan_bench(invocation: &Invocation, env: &mut Env<'_>) -> Result<(BuildPlan, PathBuf), i32> {
    let workspace = env.workspace;
    let resolved = resolve_for_test(
        &invocation.targets,
        env.tree,
        env.query_runner,
        &invocation.bazel_startup_options,
    )
    .map_err(|error| resolve_failed(invocation.output, env.out, env.err, &error))?;
    let tests = run_label_query_file(
        &bench_expression(&resolved),
        "dx-bench tests",
        workspace,
        env.query_runner,
        &invocation.bazel_startup_options,
    )
    .map_err(|error| resolve_failed(invocation.output, env.out, env.err, &error))?;
    if tests.is_empty() {
        return Err(if resolved.targets == ["//..."] {
            no_benchmarks_in_workspace(invocation, workspace, env.out, env.err)
        } else {
            report_failure(
                invocation.output,
                env.out,
                env.err,
                &Failure::new(
                    ErrorCode::NoTests,
                    "no test tagged dx-bench matches the scope",
                    BAZEL_NO_TESTS,
                ),
            )
        });
    }
    let bep = bep_path(env.temp_dir, env.pid, env.nonce);
    let Some(bep_text) = bep.to_str().map(ToOwned::to_owned) else {
        return Err(operational(
            invocation,
            env.out,
            env.err,
            ErrorCode::UnreadableBep,
            &temp_path_not_utf8(Os::host()),
        ));
    };
    let scope = ResolvedScope {
        scope: Scope::Labels(tests.clone()),
        targets: tests,
        excluded: Vec::new(),
        kept: Vec::new(),
    };
    let plan = plan_workflow(
        WorkflowVerb::Bench,
        &scope,
        &invocation.quiet_bazel_options(),
        Some(&bep_text),
        Some(invocation.build_mode()),
        &invocation.bazel_startup_options,
    )
    .map_err(|error| pre_exec(invocation.output, env.out, env.err, &error.to_string()))?;
    Ok((plan, bep))
}

fn no_benchmarks_in_workspace(
    invocation: &Invocation,
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let document = merged_document(&[]);
    if let Err(exit) = save_last(invocation, workspace, &document, out, err) {
        return exit;
    }
    let message = "the workspace has no test tagged dx-bench";
    if invocation.output == OutputMode::Json {
        return emit_started(invocation, out)
            .and_then(|()| {
                emit_built(
                    out,
                    notice_event(&NoticeEvent::info(
                        NoticeCode::WorkspaceWithoutBenchmarks,
                        message,
                    )),
                )
            })
            .and_then(|()| finish(out, 0, 0))
            .err()
            .unwrap_or(0i32);
    }
    dx_output::write_stderr(err, format_args!("dx: {message}\n"));
    0
}

fn passed_targets(results: &[TestResultRecord]) -> (Vec<TargetResults>, Vec<String>) {
    let mut targets: Vec<TargetResults> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    for result in results
        .iter()
        .filter(|result| result.status.as_deref() == Some("PASSED"))
    {
        if targets.iter().any(|seen| seen.label == result.label) {
            continue;
        }
        match read_result(result) {
            Ok(rows) => targets.push(TargetResults {
                label: result.label.clone(),
                results: rows,
            }),
            Err(problem) => problems.push(format!("{}: {problem}", result.label)),
        }
    }
    targets.sort_by(|left, right| left.label.cmp(&right.label));
    (targets, problems)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn row(name: &str, mean: f64) -> Measurement {
        Measurement {
            name: name.to_owned(),
            unit: "ms".to_owned(),
            mean,
            stddev: 0.5,
            iterations: 10,
        }
    }

    fn passed(files: Vec<dx_bep::TestResultFile>) -> TestResultRecord {
        TestResultRecord {
            label: "//b:bench".to_owned(),
            configuration: None,
            run: 1,
            shard: 1,
            attempt: 1,
            status: Some("PASSED".to_owned()),
            cached: None,
            duration_millis: None,
            size: None,
            strategy: None,
            timeout_seconds: None,
            files,
        }
    }

    #[test]
    fn a_github_refusal_is_an_infra_failure() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let api = format!("http://{}", listener.local_addr().expect("addr"));
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = [0u8; 4096];
            drop(stream.read(&mut request));
            stream
                .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 9\r\nConnection: close\r\n\r\nforbidden")
                .expect("reply");
        });
        let github = GitHub::new(&api, Some("t".to_owned()), Path::new("."), Path::new("git"));
        let error = github_json(&github, &format!("{api}/repos/o/r/actions/runs"))
            .expect_err("a 403 is refused");
        server.join().expect("server");
        assert_eq!(error.exit_code(), 36, "{}", error.message());
        assert!(
            error.message().contains("GitHub answered 403"),
            "{}",
            error.message()
        );
    }

    #[test]
    fn an_unzipped_bench_file_is_read_directly() {
        let dir = dx_test_scratch::tempdir("dx-exec-bench-");
        let document = r#"{"schema":"dx-bench/v1","results":[{"name":"parse","unit":"ns/iter","mean":1200.0,"stddev":100.0,"iterations":0}]}"#;
        dx_atomic_fs::write_dx_file(&dir.path().join(BENCH_FILE), document.as_bytes())
            .expect("write");
        let result = passed(vec![dx_bep::TestResultFile {
            name: UNZIPPED_BENCH_FILE.to_owned(),
            exec_path: dir.path().join(BENCH_FILE),
        }]);
        let rows = read_result(&result).expect("read");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows.first().map(|row| row.name.as_str()), Some("parse"));
    }

    #[test]
    fn no_outputs_means_the_bench_file_was_not_written() {
        let error = read_result(&passed(Vec::new())).expect_err("no outputs");
        assert!(error.to_string().contains("was not written"), "{error}");
    }

    #[test]
    fn expression_matches_the_exact_tag_inside_tests() {
        let mut resolved = ResolvedScope {
            scope: Scope::Labels(vec!["//app:b".to_owned()]),
            targets: vec!["//app:b".to_owned()],
            excluded: Vec::new(),
            kept: Vec::new(),
        };
        let tag = "attr(tags, \"[\\[ ]dx-bench[,\\]]\", ";
        let manual = "attr(tags, \"[\\[ ]manual[,\\]]\", ";
        assert_eq!(
            bench_expression(&resolved),
            format!("{tag}tests(set(\"//app:b\")))")
        );
        resolved.targets = vec!["//...".to_owned()];
        resolved.excluded = vec!["//third_party/...".to_owned()];
        let wild = "(set(\"//...\") except set(\"//third_party/...\"))";
        assert_eq!(
            bench_expression(&resolved),
            format!("{tag}tests({wild})) except {manual}tests({wild}))")
        );
        resolved.targets = vec!["//app:all".to_owned(), "//app:b".to_owned()];
        resolved.excluded = Vec::new();
        assert_eq!(
            bench_expression(&resolved),
            format!(
                "{tag}tests(set(\"//app:all\" \"//app:b\"))) except ({manual}tests(set(\"//app:all\"))) except tests(set(\"//app:b\")))"
            )
        );
    }

    #[test]
    fn parse_rejects_other_schemas_and_bad_rows() {
        let good = br#"{"schema":"dx-bench/v1","results":[{"name":"a","unit":"ms","mean":1.5,"stddev":0.1,"iterations":3}]}"#;
        assert_eq!(parse_bench_file(good).expect("parse").len(), 1);
        let other = br#"{"schema":"dx-bench/v2","results":[]}"#;
        assert!(
            parse_bench_file(other)
                .unwrap_err()
                .message()
                .contains("schema")
        );
        let bad = br#"{"schema":"dx-bench/v1","results":[{"name":"a"}]}"#;
        assert!(
            parse_bench_file(bad)
                .unwrap_err()
                .message()
                .starts_with("invalid dx-bench.json")
        );
    }

    #[test]
    fn table_aligns_columns_under_the_label() {
        let text = render_table(
            "//a:b",
            &[row("parse", 1.5), row("render_long", 20.0)],
            None,
        );
        assert_eq!(
            text,
            "//a:b\nname         mean  stddev  unit\nparse        1.5   0.5     ms\nrender_long  20    0.5     ms\n"
        );
    }

    #[test]
    fn baseline_reads_merged_documents_by_label() {
        let merged = br#"{"schema":"dx-bench/v1","targets":[{"label":"//a:b","results":[{"name":"x","unit":"ms","mean":2.0,"stddev":0.1,"iterations":1}]}]}"#;
        let baseline = Baseline::parse(merged).expect("parse");
        assert!(baseline.find("//a:b", "x").is_some());
        assert!(baseline.find("//a:c", "x").is_none());
        let _unused = Baseline::parse(br#"{"schema":"other"}"#).unwrap_err();
    }

    #[test]
    fn only_a_benchmark_slower_than_its_own_baseline_is_a_regression() {
        let baseline = Baseline {
            rows: vec![
                (None, row("shared", 10.0)),
                (Some("//a:b".to_owned()), row("own", 10.0)),
                (Some("//a:b".to_owned()), row("shared", 40.0)),
                (Some("//a:b".to_owned()), row("zero", 0.0)),
                (Some("//a:c".to_owned()), row("other", 10.0)),
            ],
        };
        for (name, label, bench, mean, want) in [
            ("slower", "//a:b", "own", 15.0, Some("50.0")),
            ("at the limit", "//a:b", "own", 12.0, None),
            ("faster", "//a:b", "own", 5.0, None),
            ("new", "//a:b", "new", 90.0, None),
            ("of another target", "//a:b", "other", 90.0, None),
            ("without a baseline time", "//a:b", "zero", 90.0, None),
            ("own row first", "//a:b", "shared", 41.0, None),
            (
                "row without a target",
                "//a:d",
                "shared",
                15.0,
                Some("50.0"),
            ),
        ] {
            let targets = [TargetResults {
                label: label.to_owned(),
                results: vec![row(bench, mean)],
            }];
            let expected: Vec<String> = want
                .iter()
                .map(|percent| format!("{label}: {bench} is {percent}% slower than the baseline"))
                .collect();
            assert_eq!(regressions(&targets, &baseline, 20), expected, "{name}");
        }
    }

    #[test]
    fn an_allocation_where_the_baseline_had_none_is_a_regression() {
        for (unit, before, after, want) in [
            ("allocs/op", 0.0, 2.0, Some("//a:b: x went from 0 to 2")),
            ("B/op", 0.0, 16.0, Some("//a:b: x went from 0 to 16")),
            ("allocs/op", 0.0, 0.0, None),
            ("ns/op", 0.0, 90.0, None),
        ] {
            let measured = |mean| Measurement {
                unit: unit.to_owned(),
                stddev: 0.0,
                ..row("x", mean)
            };
            let baseline = Baseline {
                rows: vec![(None, measured(before))],
            };
            let targets = [TargetResults {
                label: "//a:b".to_owned(),
                results: vec![measured(after)],
            }];
            let expected: Vec<String> = want.iter().map(|&line| line.to_owned()).collect();
            assert_eq!(regressions(&targets, &baseline, 20), expected, "{unit}");
        }
    }

    fn artifact(id: u64, branch: &str, created: &str, expired: bool, fork: bool) -> Value {
        json!({
            "id": id,
            "created_at": created,
            "expired": expired,
            "workflow_run": {
                "head_branch": branch,
                "head_repository_id": if fork { 2 } else { 1 },
                "repository_id": 1,
            },
        })
    }

    #[test]
    fn the_baseline_artifact_is_the_newest_usable_one_of_the_branch() {
        let listing = json!({"artifacts": [
            artifact(1, "main", "2026-01-01T00:00:00Z", false, false),
            artifact(2, "main", "2026-01-03T00:00:00Z", false, false),
            artifact(3, "main", "2026-01-04T00:00:00Z", true, false),
            artifact(4, "main", "2026-01-05T00:00:00Z", false, true),
            artifact(5, "other", "2026-01-06T00:00:00Z", false, false),
        ]});
        assert_eq!(branch_artifact(&listing, "main"), Some(2));
        assert_eq!(branch_artifact(&listing, "absent"), None);
    }

    #[test]
    fn the_baseline_artifact_is_looked_for_on_later_pages() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let api = format!("http://{}", listener.local_addr().expect("addr"));
        let full =
            vec![artifact(1, "other", "2026-01-02T00:00:00Z", false, false); ARTIFACTS_PER_PAGE];
        let last = vec![artifact(7, "main", "2026-01-01T00:00:00Z", false, false)];
        let server = thread::spawn(move || {
            for artifacts in [full, last] {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut request = [0u8; 4096];
                drop(stream.read(&mut request));
                let body = json!({ "artifacts": artifacts }).to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .expect("reply");
            }
        });
        let github = GitHub::new(&api, Some("t".to_owned()), Path::new("."), Path::new("git"));
        let found = find_artifact(&github, &format!("{api}/a?name=b"), "main").expect("listed");
        server.join().expect("server");
        assert_eq!(found, Some(7));
    }

    #[test]
    fn the_baseline_artifact_name_ends_in_the_suffix_of_the_call() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let api = format!("http://{}", listener.local_addr().expect("addr"));
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = [0u8; 4096];
            let read = stream.read(&mut request).expect("request");
            let body = json!({ "artifacts": [] }).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .expect("reply");
            String::from_utf8_lossy(&request[..read]).into_owned()
        });
        let dir = dx_test_scratch::tempdir("dx-exec-bench-");
        let github =
            GitHub::new(&api, Some("t".to_owned()), dir.path(), Path::new("git")).with_repo("o/r");
        let platform = host_platform_key().expect("host platform");
        let error =
            download_baseline("main", "-second", &github, dir.path()).expect_err("no artifact");
        let request = server.join().expect("server");
        assert!(
            request.contains(&format!("name=dx-bench-{platform}-second&")),
            "{request}"
        );
        assert!(
            error.message().contains("-second artifact"),
            "{}",
            error.message()
        );
    }

    #[test]
    fn the_baseline_is_read_from_the_artifact_zip() {
        let dir = dx_test_scratch::tempdir("dx-exec-bench-");
        let archive = dir.path().join("baseline.zip");
        let mut zip = dx_archive::ZipWriter::new();
        zip.add_file("other.json", b"{\"other\":1}", 0o644)
            .expect("add");
        zip.add_file("nested/last.json", b"{\"last\":1}", 0o644)
            .expect("add");
        fs::write(&archive, zip.finish().expect("zip")).expect("write");
        assert_eq!(
            baseline_from_zip(&archive, "dx-bench-linux").expect("reads"),
            b"{\"last\":1}"
        );
    }

    #[test]
    fn an_artifact_without_json_is_refused() {
        let dir = dx_test_scratch::tempdir("dx-exec-bench-");
        let archive = dir.path().join("baseline.zip");
        let mut zip = dx_archive::ZipWriter::new();
        zip.add_file("notes.txt", b"x", 0o644).expect("add");
        fs::write(&archive, zip.finish().expect("zip")).expect("write");
        let error = baseline_from_zip(&archive, "dx-bench-linux").expect_err("no json");
        assert!(
            error.message().contains("no json file"),
            "{}",
            error.message()
        );
    }

    #[derive(Debug)]
    enum Bench {}

    impl dx_cli_testing::Cli for Bench {
        fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
            execute_bench(invocation, env)
        }
    }

    #[test]
    fn a_bench_run_without_a_result_keeps_the_saved_results() {
        let skipped = serde_json::json!({
            "id": {"targetCompleted": {"label": "//pkg:bench", "configuration": {"id": "host"}}},
            "aborted": {"reason": "SKIPPED"},
        })
        .to_string();
        let configured = serde_json::json!({
            "id": {"targetConfigured": {"label": "//pkg:bench"}},
            "configured": {"testSize": "SMALL"},
        })
        .to_string();
        for (name, events, exit, message) in [
            ("no-result", Vec::new(), 1i32, "no result to check"),
            (
                "all-skipped",
                vec![configured, skipped],
                0i32,
                "every benchmark was skipped",
            ),
        ] {
            let harness = dx_cli_testing::Harness::<Bench> {
                raw_bep: Some(events),
                ..dx_cli_testing::Harness::new(name)
            };
            harness.query.script_stdout("//pkg:bench\n");
            let last = state::local_dir(&harness.workspace)
                .join(state::BENCH)
                .join("last.json");
            fs::create_dir_all(last.parent().expect("parent")).expect("bench dir");
            fs::write(&last, "saved").expect("saved results");
            let (code, _, err) = harness.run(&["bench"]);
            assert_eq!(code, exit, "{name}: {err}");
            assert!(err.contains(message), "{name}: {err}");
            assert_eq!(fs::read_to_string(&last).expect("saved results"), "saved");
        }
    }
}
