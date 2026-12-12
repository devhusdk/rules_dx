use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, Exit, StreamOutcome, StreamSpec};
use dx_testing_exec_log as exec_log;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

const TOP: usize = 20;

fn build_argv(bazel: &str, out: &Path, name: &str, patterns: &[String]) -> Vec<String> {
    let shown = out.display();
    let mut argv = vec![
        bazel.to_owned(),
        format!("--output_base={shown}/{name}/base"),
        "build".to_owned(),
        "--lockfile_mode=error".to_owned(),
        "--skip_incompatible_explicit_targets".to_owned(),
        "--norun_validations".to_owned(),
        "--build_tag_filters=-dx-clippy-lint".to_owned(),
        "--noshow_progress".to_owned(),
        format!("--execution_log_compact_file={shown}/{name}.log"),
    ];
    let (flags, targets): (Vec<&String>, Vec<&String>) =
        patterns.iter().partition(|item| item.starts_with("--"));
    argv.extend(flags.into_iter().cloned());
    argv.push("--".to_owned());
    argv.extend(targets.into_iter().cloned());
    argv
}

fn run(argv: &[String], workspace: &Path) -> Result<(), String> {
    let (program, tail) = argv.split_first().ok_or("empty command")?;
    let spec = StreamSpec::new(
        argv.iter().map(OsString::from).collect(),
        workspace.to_path_buf(),
        EnvPolicy::Inherited { extra: Vec::new() },
        lifecycle::stream_group(),
    );
    match lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None) {
        Ok(StreamOutcome::Exited(Exit::Code(0))) => Ok(()),
        Ok(outcome) => Err(format!("`{}` ended with {outcome:?}", tail.join(" "))),
        Err(err) => Err(format!("{program}: {err}")),
    }
}

fn build(
    bazel: &str,
    out: &Path,
    name: &str,
    patterns: &[String],
    workspace: &Path,
) -> Result<(), String> {
    let start = Instant::now();
    run(&build_argv(bazel, out, name, patterns), workspace)?;
    writeln!(io::stdout(), "{name}: {}s", start.elapsed().as_secs())
        .map_err(|err| err.to_string())?;
    let base = out.join(name).join("base");
    run(
        &[
            bazel.to_owned(),
            format!("--output_base={}", base.display()),
            "shutdown".to_owned(),
        ],
        workspace,
    )?;
    if dx_process::remove_tree(&base) {
        Ok(())
    } else {
        Err(format!("cannot remove {}", base.display()))
    }
}

fn diff_mode(args: &[String], cwd: &Path) -> Result<Vec<String>, String> {
    let mut logs = Vec::new();
    let mut top = TOP;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg == "--top" {
            let value = rest.next().ok_or("--top needs a number")?;
            top = value
                .parse()
                .map_err(|err| format!("--top {value}: {err}"))?;
        } else {
            logs.push(cwd.join(arg));
        }
    }
    let (Some(first), Some(second), 2) = (logs.first(), logs.get(1), logs.len()) else {
        return Err("diff takes two execution logs".to_owned());
    };
    exec_log::diff(&parse_log(first)?, &parse_log(second)?, top)
}

fn parse_log(path: &Path) -> Result<exec_log::ExecLog, String> {
    let bytes = fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
    exec_log::ExecLog::parse(&bytes).map_err(|err| format!("{}: {err}", path.display()))
}

fn compare_logs(first: &Path, second: &Path) -> Result<Vec<String>, String> {
    let after = parse_log(second)?;
    let (hits, found) = exec_log::relocation(&parse_log(first)?, &after);
    writeln!(
        io::stdout(),
        "second build: {hits} of {} spawns were cache hits",
        after.spawn_count()
    )
    .map_err(|err| err.to_string())?;
    Ok(found)
}

fn build_twice(args: &[String]) -> Result<Vec<String>, String> {
    let mut bazel = None;
    let mut out = None;
    let mut patterns = Vec::new();
    let mut tokens = args.iter().cloned();
    while let Some(arg) = tokens.next() {
        match arg.as_str() {
            "--bazel" => bazel = tokens.next(),
            "--out" => out = tokens.next().map(PathBuf::from),
            _ => patterns.push(arg),
        }
    }
    let bazel_bin = bazel.ok_or("--bazel is required")?;
    let out_dir = out.ok_or("--out is required")?;
    if patterns.is_empty() {
        return Err("at least one pattern is required".to_owned());
    }
    let workspace = PathBuf::from(
        env::var("BUILD_WORKSPACE_DIRECTORY")
            .map_err(|error| format!("run with `bazel run`: {error}"))?,
    );
    for name in ["first", "second"] {
        build(&bazel_bin, &out_dir, name, &patterns, &workspace)?;
    }
    compare_logs(&out_dir.join("first.log"), &out_dir.join("second.log"))
}

fn relocated_mode(args: &[String], cwd: &Path) -> Result<Vec<String>, String> {
    match args {
        [first, second] if !first.starts_with("--") => {
            compare_logs(&cwd.join(first), &cwd.join(second))
        }
        _ if args.iter().any(|arg| arg == "--bazel") => build_twice(args),
        _ => Err("relocated takes two execution logs, or --bazel, --out and patterns".to_owned()),
    }
}

fn main() -> Result<(), String> {
    let argv: Vec<String> = env::args().skip(1).collect();
    let cwd = || {
        env::var_os("BUILD_WORKING_DIRECTORY").map_or_else(
            || env::current_dir().map_err(|err| err.to_string()),
            |dir| Ok(PathBuf::from(dir)),
        )
    };
    match argv.split_first().map(|(mode, rest)| (mode.as_str(), rest)) {
        Some(("diff", rest)) => {
            for line in diff_mode(rest, &cwd()?)? {
                writeln!(io::stdout(), "{line}").map_err(|err| err.to_string())?;
            }
            Ok(())
        }
        Some(("relocated", rest)) => {
            let found = relocated_mode(rest, &cwd()?)?;
            for line in &found {
                writeln!(io::stderr(), "{line}").map_err(|err| err.to_string())?;
            }
            if found.is_empty() {
                Ok(())
            } else {
                Err(format!("{} relocation problems", found.len()))
            }
        }
        _ => Err("usage: determinism_check diff|relocated ...".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CACHE_FIRST: &[u8] = include_bytes!("exec_log/fixtures/cache_first.log.zst");
    const CACHE_SECOND: &[u8] = include_bytes!("exec_log/fixtures/cache_second.log.zst");

    #[test]
    fn the_build_argv_puts_flags_before_the_patterns() {
        let argv = build_argv(
            "/b/bazel",
            Path::new("/o"),
            "first",
            &[
                "//a/...".to_owned(),
                "--platforms=//p:x".to_owned(),
                "-//a/b/...".to_owned(),
            ],
        );
        assert_eq!(
            argv,
            [
                "/b/bazel",
                "--output_base=/o/first/base",
                "build",
                "--lockfile_mode=error",
                "--skip_incompatible_explicit_targets",
                "--norun_validations",
                "--build_tag_filters=-dx-clippy-lint",
                "--noshow_progress",
                "--execution_log_compact_file=/o/first.log",
                "--platforms=//p:x",
                "--",
                "//a/...",
                "-//a/b/...",
            ]
        );
    }

    #[test]
    fn relocated_mode_fails_a_spawn_that_missed_the_cache() {
        let scratch = dx_test_scratch::scratch("relocated_mode").expect("scratch");
        let dir = scratch.path();
        fs::write(dir.join("first.zst"), CACHE_FIRST).unwrap();
        fs::write(dir.join("second.zst"), CACHE_SECOND).unwrap();
        let args = ["first.zst".to_owned(), "second.zst".to_owned()];
        let found = relocated_mode(&args, dir).unwrap();
        assert!(
            found
                .iter()
                .any(|line| line.contains("`//:changed Genrule ")
                    && line.contains("not a cache hit")),
            "{found:?}"
        );
        assert!(
            !found.iter().any(|line| line.contains("`//:same ")),
            "{found:?}"
        );
        drop(relocated_mode(&args[..1], dir).unwrap_err());
        let missing_out = ["--bazel".to_owned(), "bazel".to_owned(), "//a".to_owned()];
        assert_eq!(
            relocated_mode(&missing_out, dir).unwrap_err(),
            "--out is required"
        );
    }

    #[test]
    fn diff_mode_reads_two_logs() {
        let scratch = dx_test_scratch::scratch("diff_mode").expect("scratch");
        let dir = scratch.path();
        fs::write(dir.join("cache_first.log.zst"), CACHE_FIRST).unwrap();
        fs::write(dir.join("cache_second.log.zst"), CACHE_SECOND).unwrap();
        let args =
            |list: &[&str]| -> Vec<String> { list.iter().map(|left| (*left).to_owned()).collect() };
        let lines =
            diff_mode(&args(&["cache_first.log.zst", "cache_second.log.zst"]), dir).unwrap();
        assert!(
            lines
                .iter()
                .any(|item| item.starts_with("  input changed.txt: ")),
            "{lines:?}"
        );
        let top_lines = diff_mode(
            &args(&["--top", "1", "cache_first.log.zst", "cache_second.log.zst"]),
            dir,
        )
        .unwrap();
        assert!(
            top_lines[0].contains(" //:changed Genrule "),
            "{top_lines:?}"
        );
        assert!(
            top_lines[1].starts_with("  origin: changed.txt: "),
            "{top_lines:?}"
        );
        assert!(
            top_lines[2].starts_with("  input changed.txt: "),
            "{top_lines:?}"
        );
        assert_eq!(top_lines[3], "not remote cacheable, ran every time:");
        assert!(top_lines[4].starts_with("  Genrule: 1, "), "{top_lines:?}");
        assert_eq!(top_lines.len(), 5, "{top_lines:?}");
        drop(diff_mode(&args(&["cache_first.log.zst"]), dir).unwrap_err());
        drop(diff_mode(&args(&["--top", "x", "a", "b"]), dir).unwrap_err());
        drop(diff_mode(&args(&["missing", "cache_second.log.zst"]), dir).unwrap_err());
    }
}
