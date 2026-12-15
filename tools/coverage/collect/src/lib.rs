extern crate alloc;

pub mod apple;
pub mod apple_post;
mod collect;
mod gcov;
mod linemap;

use core::time::Duration;
use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_process_core::capture::{Captured, run_captured};

const TOOL_TIMEOUT: Duration = Duration::from_mins(30);

macro_rules! debug_log {
    ($($arg:tt)*) => {
        if env::var("VERBOSE_COVERAGE").is_ok() {
            warn(&format!($($arg)*));
        }
    };
}

type Merger<'merger> = &'merger dyn Fn(&Path, &[PathBuf], &Path) -> Result<(), String>;

struct Context {
    coverage_dir: PathBuf,
    execroot: PathBuf,
    runfiles_dir: Option<PathBuf>,
}

impl Context {
    fn kept_file(&self, source: &str) -> Option<PathBuf> {
        let in_execroot = collect::resolve(&self.execroot, source);
        if in_execroot.exists() {
            return Some(in_execroot);
        }
        let key = gcov::runfiles_key(source, &env::var("TEST_WORKSPACE").ok()?)?;
        let in_runfiles = self.runfiles_dir.as_ref()?.join(key);
        in_runfiles.exists().then_some(in_runfiles)
    }

    fn manifest_objects(&self) -> Result<Vec<PathBuf>, String> {
        let Ok(manifest) = env::var("COVERAGE_MANIFEST") else {
            return Ok(Vec::new());
        };
        self.objects_in(&manifest)
    }

    fn objects_in(&self, manifest: &str) -> Result<Vec<PathBuf>, String> {
        let text = read_text(&collect::resolve(&self.execroot, manifest))?;
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut objects: Vec<PathBuf> = Vec::new();
        for list in collect::runtime_object_lists(&text) {
            let list_text = read_text(&collect::resolve(&self.execroot, &list))?;
            for line in collect::object_lines(&list_text) {
                let Some(object) = self.object(&line) else {
                    debug_log!("Skipping missing object {line}");
                    continue;
                };
                if seen.insert(object.clone()) {
                    objects.push(object);
                }
            }
        }
        Ok(objects)
    }

    fn object(&self, line: &str) -> Option<PathBuf> {
        let in_execroot = collect::resolve(&self.execroot, line);
        if in_execroot.exists() {
            return Some(in_execroot);
        }
        let runfiles = self.runfiles_dir.as_ref()?;
        let in_runfiles = runfiles.join(env::var("TEST_WORKSPACE").ok()?).join(line);
        in_runfiles.exists().then_some(in_runfiles)
    }

    fn test_binary(&self) -> Result<PathBuf, String> {
        let binary = match env::var("DX_COVERAGE_TEST_BINARY") {
            Ok(binary) => binary,
            Err(_) => required("TEST_BINARY")?,
        };
        Ok(if let Some(ref runfiles) = self.runfiles_dir {
            let in_runfiles = runfiles.join(required("TEST_WORKSPACE")?).join(&binary);
            if in_runfiles.exists() {
                return Ok(in_runfiles);
            }
            let configuration: PathBuf = runfiles
                .strip_prefix(&self.execroot)
                .unwrap_or(runfiles)
                .components()
                .take(3)
                .collect();
            self.execroot.join(configuration).join(binary)
        } else {
            let relative = self
                .coverage_dir
                .strip_prefix(&self.execroot)
                .unwrap_or(&self.coverage_dir);
            let config: PathBuf = relative.components().take(2).collect();
            self.execroot.join(config).join("bin").join(binary)
        })
    }

    fn tool(&self, path: &str) -> PathBuf {
        let in_execroot = self.execroot.join(path);
        match self.runfiles_dir {
            Some(ref runfiles) if !in_execroot.exists() => {
                debug_log!("Tool not in execroot, falling back to runfiles: {path}");
                runfiles.join(path)
            }
            _ => in_execroot,
        }
    }
}

// LCOV_EXCL_START - reason: process orchestration over env and external llvm tools, covered by native_coverage_test, issue: 3460
fn collect_all() -> Result<(), String> {
    let coverage_dir = PathBuf::from(required("COVERAGE_DIR")?);
    let execroot = PathBuf::from(required("ROOT")?);
    let runfiles_dir = env::var("RUNFILES_DIR").ok().map(|dir| {
        let path = PathBuf::from(dir);
        if path.is_absolute() {
            path
        } else {
            execroot.join(path)
        }
    });
    let ctx = Context {
        coverage_dir,
        execroot,
        runfiles_dir,
    };
    let output = ctx.coverage_dir.join("coverage.dat");
    if let Ok(reported_text) = env::var("COVERAGE_OUTPUT_FILE") {
        let reported = collect::resolve(&ctx.execroot, &reported_text);
        let written = fs::metadata(&reported).is_ok_and(|meta| meta.len() > 0);
        if let Some(kept) =
            collect::preserved_report(&reported, &ctx.coverage_dir).filter(|_| written)
        {
            let _bytes = fs::copy(&reported, &kept)
                .map_err(|error| format!("cannot keep the test report: {error}"))?;
        }
    }

    if let Ok(gcov_tool) = env::var("GCOV") {
        let report = collect_gcov(&ctx, &gcov_tool)?;
        return fs::write(&output, report).map_err(|error| format!("cannot write report: {error}"));
    }

    let mut profraw: Vec<PathBuf> = fs::read_dir(&ctx.coverage_dir)
        .map_err(|error| format!("cannot list COVERAGE_DIR: {error}"))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "profraw"))
        .collect();
    profraw.sort();
    if profraw.is_empty() {
        warn(&format!(
            "dx coverage collector: no .profraw files in {}; writing an empty report",
            ctx.coverage_dir.display()
        ));
        return fs::write(&output, "").map_err(|error| format!("cannot write report: {error}"));
    }

    let profdata = ctx.tool(&required("LLVM_PROFDATA")?);
    let cov = ctx.tool(&required("LLVM_COV")?);
    let mut objects = ctx.manifest_objects()?;
    if env::var("RUST_LLVM_COV").is_ok()
        || env::var("DX_COVERAGE_CLANG_OBJECTS").as_deref() == Ok("test_binary")
    {
        let binary = ctx.test_binary()?;
        if !objects.contains(&binary) {
            objects.push(binary);
        }
    }

    let merged = ctx.coverage_dir.join("_dx_merged.profdata");
    let fallback = match (env::var("DX_CC_LLVM_PROFDATA"), env::var("DX_CC_LLVM_COV")) {
        (Ok(cc_profdata), Ok(cc_cov)) => Some((ctx.tool(&cc_profdata), ctx.tool(&cc_cov))),
        _ => None,
    };
    let chosen_cov = merge_with_fallback((&profdata, &cov), fallback, &profraw, &merged)?;
    let report = if objects.is_empty() {
        warn("dx coverage collector: no instrumented objects to export; writing an empty report");
        String::new()
    } else {
        export(&ctx, &chosen_cov, &objects, &merged)?
    };

    debug_log!("Writing output to {}", output.display());
    fs::write(&output, report).map_err(|error| format!("cannot write report: {error}"))?;
    remove_scratch(&merged);
    Ok(())
}
// LCOV_EXCL_STOP

// LCOV_EXCL_START - reason: process orchestration over env and the gcc gcov tool, issue: 5889
fn collect_gcov(ctx: &Context, gcov: &str) -> Result<String, String> {
    let manifest = match env::var("COVERAGE_MANIFEST") {
        Ok(path) => read_text(&collect::resolve(&ctx.execroot, &path))?,
        Err(_) => String::new(),
    };
    let notes = gcov::gcno_by_key(&manifest);
    let workspace = env::var("TEST_WORKSPACE").unwrap_or_default();
    let gcdas = gcov::gcda_files(&ctx.coverage_dir);
    let tool = ctx.tool(gcov);
    let mut report = gcov::Report::new();
    for gcda in gcdas {
        let Some(key) = gcov::object_key(&gcda.to_string_lossy()) else {
            continue;
        };
        let listed = notes.get(&key).or_else(|| {
            let runfiles = gcov::runfiles_key(&key, &workspace)?;
            notes.get(&runfiles)
        });
        let Some(note) = listed.and_then(|name| ctx.object(name)) else {
            debug_log!("No .gcno for {}", gcda.display());
            continue;
        };
        let dir = gcda.parent().unwrap_or(&ctx.coverage_dir);
        let copied = gcda.with_extension("gcno");
        let _bytes = fs::copy(&note, &copied)
            .map_err(|error| format!("cannot copy {}: {error}", note.display()))?;
        let out = run_tool(
            Command::new(&tool)
                .args(gcov::gcov_args(dir, &gcda))
                .current_dir(&ctx.execroot)
                .env_remove("COVERAGE_DIR"),
            &tool,
        )?;
        if !out.success() {
            return Err(format!(
                "gcov failed:\n{}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        if let Some(problem) = gcov::gcov_problem(&String::from_utf8_lossy(&out.stderr)) {
            return Err(format!("gcov rejected {}: {problem}", gcda.display()));
        }
        gcov::add_gcov_json(&mut report, &String::from_utf8_lossy(&out.stdout))?;
    }
    Ok(gcov::render(&report))
}

// LCOV_EXCL_STOP

fn export(
    ctx: &Context,
    cov: &Path,
    objects: &[PathBuf],
    profile: &Path,
) -> Result<String, String> {
    let mut cmd = Command::new(cov);
    let _builder = cmd.args(collect::export_args(profile, &ctx.execroot, objects));
    debug_log!("Spawning {cmd:#?}");
    let out = run_tool(&mut cmd, cov)?;
    if !out.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("no coverage data found") {
            let listed: Vec<String> = objects
                .iter()
                .map(|object| object.display().to_string())
                .collect();
            warn(&format!(
                "dx coverage collector: llvm-cov found no coverage data in {}",
                listed.join(", ")
            ));
            return Ok(String::new());
        }
        return Err(format!("llvm-cov export failed:\n{stderr}"));
    }
    let report = String::from_utf8(out.stdout)
        .map_err(|error| format!("llvm-cov export wrote non-UTF-8: {error}"))?;
    let rewritten = collect::rewrite_paths(&report, &ctx.execroot);
    let remapped = linemap::remap(&rewritten, &|source| ctx.kept_file(source));
    for source in remapped.lines().filter(|line| line.starts_with("SF:")) {
        debug_log!("{source}");
    }
    Ok(remapped)
}

pub(crate) fn run_tool(command: &mut Command, tool: &Path) -> Result<Captured, String> {
    run_captured(command, TOOL_TIMEOUT)
        .map_err(|error| format!("cannot run {}: {error}", tool.display()))
}

fn merge(profdata: &Path, inputs: &[PathBuf], output: &Path) -> Result<(), String> {
    let mut cmd = Command::new(profdata);
    let _builder = cmd
        .arg("merge")
        .arg("--sparse")
        .args(inputs)
        .arg("--output")
        .arg(output);
    debug_log!("Spawning {cmd:#?}");
    let out = run_tool(&mut cmd, profdata)?;
    if out.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

fn merge_using(
    merge: Merger<'_>,
    primary: (&Path, &Path),
    fallback: Option<(PathBuf, PathBuf)>,
    inputs: &[PathBuf],
    output: &Path,
) -> Result<PathBuf, String> {
    let (profdata, cov) = primary;
    match (merge(profdata, inputs, output), fallback) {
        (Ok(()), _) => Ok(cov.to_path_buf()),
        (Err(stderr), None) => Err(format!(
            "llvm-profdata merge failed ({}):\n{stderr}",
            profdata.display()
        )),
        (Err(stderr), Some((cc_profdata, cc_cov))) => {
            merge(&cc_profdata, inputs, output).map_err(|cc_stderr| {
                format!(
                    "llvm-profdata merge failed ({}):\n{stderr}\nllvm-profdata merge failed ({}):\n{cc_stderr}",
                    profdata.display(),
                    cc_profdata.display()
                )
            })?;
            Ok(cc_cov)
        }
    }
}

fn merge_with_fallback(
    primary: (&Path, &Path),
    fallback: Option<(PathBuf, PathBuf)>,
    inputs: &[PathBuf],
    output: &Path,
) -> Result<PathBuf, String> {
    merge_using(&merge, primary, fallback, inputs, output)
}

fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

#[inline]
pub fn remove_scratch(path: &Path) {
    let removed = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => warn(&format!(
            "dx coverage collector: cannot remove {}: {error}",
            path.display()
        )),
        _ => {}
    }
}

fn required(name: &str) -> Result<String, String> {
    env::var(name).map_err(|error| format!("{name} is not set: {error}"))
}

// LCOV_EXCL_START - reason: process orchestration over env and external llvm tools, covered by native_coverage_test, issue: 3460
#[inline]
#[must_use]
pub fn run_process(_args: Vec<String>) -> i32 {
    match collect_all() {
        Ok(()) => 0,
        Err(message) => {
            warn(&format!("dx coverage collector: {message}"));
            1
        }
    }
}
// LCOV_EXCL_STOP

pub(crate) fn warn(message: &str) {
    writeln!(io::stderr(), "{message}").unwrap_or_default();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runner(path: &Path, _: &[PathBuf], _: &Path) -> Result<(), String> {
        match path.to_str() {
            Some("ok") => Ok(()),
            Some("bad") => Err("version mismatch".to_owned()),
            Some("worse") => Err("cc broke".to_owned()),
            other => Err(format!("unknown tool {other:?}")),
        }
    }

    #[test]
    fn merge_uses_primary_when_it_succeeds() {
        let ok = PathBuf::from("ok");
        let bad = PathBuf::from("bad");
        let picked = merge_using(
            &runner,
            (&ok, Path::new("primary_cov")),
            Some((bad, PathBuf::from("cc_cov"))),
            &[],
            Path::new("out"),
        );
        assert_eq!(picked, Ok(PathBuf::from("primary_cov")));
    }

    #[test]
    fn merge_falls_back_to_cc_tools_when_primary_fails() {
        let bad = PathBuf::from("bad");
        let ok = PathBuf::from("ok");
        let picked = merge_using(
            &runner,
            (&bad, Path::new("primary_cov")),
            Some((ok, PathBuf::from("cc_cov"))),
            &[],
            Path::new("out"),
        );
        assert_eq!(picked, Ok(PathBuf::from("cc_cov")));
    }

    #[test]
    fn merge_reports_primary_failure_without_fallback() {
        let bad = PathBuf::from("bad");
        let err = merge_using(
            &runner,
            (&bad, Path::new("cov")),
            None,
            &[],
            Path::new("out"),
        )
        .unwrap_err();
        assert!(err.contains("version mismatch"), "{err}");
    }

    #[test]
    fn merge_reports_both_failures_when_fallback_fails() {
        let bad = PathBuf::from("bad");
        let worse = PathBuf::from("worse");
        let err = merge_using(
            &runner,
            (&bad, Path::new("cov")),
            Some((worse, PathBuf::from("cc_cov"))),
            &[],
            Path::new("out"),
        )
        .unwrap_err();
        assert!(
            err.contains("version mismatch") && err.contains("cc broke"),
            "{err}"
        );
    }

    #[test]
    fn manifest_objects_keep_the_first_of_each_object_in_list_order() {
        let scratch = dx_test_scratch::tempdir("dx-collect-objects-");
        let root = scratch.path();
        for object in ["a.o", "b.o", "c.o"] {
            fs::write(root.join(object), "").unwrap();
        }
        fs::write(
            root.join("x_runtime_objects_list.txt"),
            "b.o\na.o\ngone.o\n",
        )
        .unwrap();
        fs::write(root.join("y_runtime_objects_list.txt"), "a.o\nc.o\nb.o\n").unwrap();
        fs::write(
            root.join("manifest.txt"),
            "x_runtime_objects_list.txt\nsrc.c\ny_runtime_objects_list.txt\n",
        )
        .unwrap();
        let ctx = Context {
            coverage_dir: root.to_path_buf(),
            execroot: root.to_path_buf(),
            runfiles_dir: None,
        };
        assert_eq!(
            ctx.objects_in("manifest.txt").unwrap(),
            ["b.o", "a.o", "c.o"].map(|object| root.join(object))
        );
    }

    #[test]
    fn remove_scratch_removes_a_file() {
        let scratch = dx_test_scratch::tempdir("dx-collect-file-");
        let file = scratch.path().join("merged.profdata");
        fs::write(&file, "data").unwrap();
        remove_scratch(&file);
        assert!(!file.exists());
    }

    #[test]
    fn remove_scratch_removes_a_directory_tree() {
        let scratch = dx_test_scratch::tempdir("dx-collect-tree-");
        let dir = scratch.path().join("profile");
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("nested").join("a.profraw"), "data").unwrap();
        remove_scratch(&dir);
        assert!(!dir.exists());
    }

    #[test]
    fn remove_scratch_ignores_a_missing_path() {
        let scratch = dx_test_scratch::tempdir("dx-collect-missing-");
        let missing = scratch.path().join("absent");
        remove_scratch(&missing);
        assert!(!missing.exists());
    }
}
