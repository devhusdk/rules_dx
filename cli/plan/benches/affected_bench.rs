use core::cell::Cell;
use core::hint::black_box;
use core::time::Duration;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use dx_adopt::{ChangeKind, GitChange};
use dx_plan::plan::registry::all_aspect_labels;
use dx_plan::resolve::{
    CachedInfo, Comparison, ModuleInputCache, PersistentGraphQuery, QueryResult, QueryRunner,
    resolve_affected,
};
use dx_testing::cli::{graph_rule, graph_rule_of_kind, graph_stdout};

const CHANGED: usize = 7;
const PACKAGES: usize = 200;
const ROUNDS: u32 = 20;

struct CountingQuery {
    calls: Cell<usize>,
    graph: Vec<u8>,
    infos: Cell<usize>,
    output_base: Vec<u8>,
}

impl QueryRunner for CountingQuery {
    fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
        None
    }

    fn run_info(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.infos.set(self.infos.get().saturating_add(1));
        Ok(QueryResult {
            code: Some(0),
            stdout: self.output_base.clone(),
            stderr: Vec::new(),
        })
    }

    fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.calls.set(self.calls.get().saturating_add(1));
        Ok(QueryResult {
            code: Some(0),
            stdout: self.graph.clone(),
            stderr: Vec::new(),
        })
    }
}

fn graph() -> Vec<u8> {
    let mut lines = Vec::with_capacity(PACKAGES.saturating_mul(2));
    for n in 0..PACKAGES {
        let lib = format!("//pkg_{n}:lib");
        lines.push(graph_rule(&lib, &[&format!("//pkg_{n}:lib.txt")], &[]));
        lines.push(graph_rule_of_kind(
            &format!("//pkg_{n}:lib_test"),
            "sh_test",
            &[&lib],
            &[],
        ));
    }
    graph_stdout(&lines).into_bytes()
}

fn workspace(root: &Path) -> Result<(), String> {
    dx_test_scratch::write(root, "MODULE.bazel", "module(name = \"bench\")\n")?;
    for n in 0..PACKAGES {
        dx_test_scratch::write(root, &format!("pkg_{n}/BUILD.bazel"), "")?;
        dx_test_scratch::write(root, &format!("pkg_{n}/lib.txt"), "x\n")?;
    }
    Ok(())
}

fn select(root: &Path, bazel: &CountingQuery) -> Result<Vec<String>, String> {
    let changes = [GitChange {
        path: format!("pkg_{CHANGED}/lib.txt"),
        from: None,
        kind: ChangeKind::Modified,
    }];
    let info = CachedInfo::new(bazel);
    let runner = PersistentGraphQuery::new(&info);
    let aspects = all_aspect_labels();
    let comparison = Comparison {
        changes: changes.to_vec(),
        ..Comparison::default()
    };
    let mut selection = resolve_affected(
        &comparison,
        &runner,
        &[],
        &aspects,
        None,
        &ModuleInputCache::new(root),
    )
    .map_err(|error| error.to_string())?;
    let graph = selection
        .graph
        .take()
        .ok_or("the affected selection kept no rule graph")?;
    Ok(graph.affected_tests(selection.scopes(), &graph.affected(selection.scopes())))
}

fn timed_select(
    root: &Path,
    bazel: &CountingQuery,
    queries: usize,
    infos: usize,
) -> Result<Duration, String> {
    let (before, infos_before) = (bazel.calls.get(), bazel.infos.get());
    let start = Instant::now();
    let tests = black_box(select(root, bazel)?);
    let elapsed = start.elapsed();
    let ran = bazel.calls.get().saturating_sub(before);
    if ran != queries {
        return Err(format!("expected {queries} Bazel queries, ran {ran}"));
    }
    let asked = bazel.infos.get().saturating_sub(infos_before);
    if asked != infos {
        return Err(format!("expected {infos} bazel info calls, ran {asked}"));
    }
    let want = [format!("//pkg_{CHANGED}:lib_test")];
    if tests != want {
        return Err(format!("expected tests {want:?}, got {tests:?}"));
    }
    Ok(elapsed)
}

fn report(name: &str, per_iter: Duration) {
    drop(writeln!(
        io::stdout(),
        "test {name} ... bench: {} ns/iter (+/- 0)",
        per_iter.as_nanos()
    ));
}

fn run() -> Result<(), String> {
    let scratch = dx_test_scratch::scratch("dx-affected-bench-")?;
    let root = scratch.path();
    workspace(root)?;
    let output_base = dx_test_scratch::scratch("dx-affected-bench-output-base-")?;
    dx_test_scratch::write(output_base.path(), "external/repo+/MODULE.bazel", "")?;
    dx_test_scratch::write(output_base.path(), "external/@repo+.marker", "abc\n")?;
    let bazel = CountingQuery {
        calls: Cell::new(0),
        graph: graph(),
        infos: Cell::new(0),
        output_base: format!(
            "output_base: {base}\nexecution_root: {base}/execroot/_main\n",
            base = output_base.path().display()
        )
        .into_bytes(),
    };
    report("affected_tests_cold", timed_select(root, &bazel, 1, 1)?);

    let mut warm = Duration::ZERO;
    for _ in 0..ROUNDS {
        warm = warm.saturating_add(timed_select(root, &bazel, 0, 1)?);
    }
    report(
        "affected_tests_warm",
        warm.checked_div(ROUNDS).ok_or("ROUNDS must be non-zero")?,
    );

    dx_test_scratch::write(root, "pkg_0/BUILD.bazel", "# edit\n")?;
    report(
        "affected_tests_build_edit",
        timed_select(root, &bazel, 1, 1)?,
    );
    let _settled: Duration = timed_select(root, &bazel, 0, 1)?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            drop(writeln!(io::stderr(), "affected_bench: {error}"));
            ExitCode::FAILURE
        }
    }
}
