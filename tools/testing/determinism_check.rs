#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use dx_testing_exec_log as exec_log;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

const TOP: usize = 20;

fn entry_points(workspace: &Path) -> Result<Vec<String>, String> {
    let mut names = BTreeSet::new();
    let dirs = fs::read_dir(workspace).map_err(|err| format!("{}: {err}", workspace.display()))?;
    for dir in dirs {
        let path = dir.map_err(|err| err.to_string())?.path().join("lang.json");
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let json: serde_json::Value =
            serde_json::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
        let list = json
            .get("entry_points")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| format!("{}: entry_points is not a list", path.display()))?;
        names.extend(list.iter().filter_map(|n| n.as_str().map(str::to_owned)));
    }
    Ok(names.into_iter().collect())
}

fn kinds_query(names: &[String]) -> String {
    let joined = names.join("|");
    format!("kind('^({joined}|_({joined})_forward) rule$', //...) except attr(tags, manual, //...)")
}

fn entry_point_kind(kind: &str) -> &str {
    kind.strip_prefix('_')
        .and_then(|key| key.strip_suffix("_forward"))
        .unwrap_or(kind)
}

fn label_kinds(output: &str) -> Vec<(String, String)> {
    output
        .lines()
        .filter_map(|line| {
            let (rule, label) = line.rsplit_once(' ')?;
            let kind = entry_point_kind(rule.strip_suffix(" rule")?);
            Some((label.to_owned(), kind.to_owned()))
        })
        .collect()
}

fn unbuilt_kinds(
    names: &[String],
    labels: &[(String, String)],
    compatible: &BTreeSet<String>,
) -> (Vec<String>, Vec<String>) {
    let matched: BTreeSet<&str> = labels.iter().map(|pair| pair.1.as_str()).collect();
    let built: BTreeSet<&str> = labels
        .iter()
        .filter(|pair| compatible.contains(&pair.0))
        .map(|pair| pair.1.as_str())
        .collect();
    let unmatched = names
        .iter()
        .filter(|n| !matched.contains(n.as_str()))
        .cloned()
        .collect();
    let incompatible = names
        .iter()
        .filter(|n| matched.contains(n.as_str()) && !built.contains(n.as_str()))
        .cloned()
        .collect();
    (unmatched, incompatible)
}

const fn compatible_expr() -> &'static str {
    "str(target.label) if 'IncompatiblePlatformProvider' not in (providers(target) or {}) else ''"
}

fn main_repo_label(label: &str) -> &str {
    label.strip_prefix("@@").unwrap_or(label)
}

fn one_per_kind(labels: &[(String, String)], compatible: &BTreeSet<String>) -> Vec<String> {
    let mut picked = BTreeMap::new();
    let mut sorted: Vec<_> = labels.iter().collect();
    sorted.sort();
    for pair in sorted {
        let (label, kind) = (&pair.0, &pair.1);
        if compatible.contains(label) {
            let _: &mut _ = picked.entry(kind.as_str()).or_insert_with(|| label.clone());
        }
    }
    let targets: BTreeSet<String> = picked.into_values().collect();
    targets.into_iter().collect()
}

fn capture(argv: &[String], workspace: &Path) -> Result<String, String> {
    let (program, tail) = argv.split_first().ok_or("empty command")?;
    let output = Command::new(program)
        .args(tail)
        .current_dir(workspace)
        .output()
        .map_err(|err| format!("{program}: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{}` exited with {}: {}",
            tail.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn kind_targets(bazel: &str, out: &Path, workspace: &Path) -> Result<Vec<String>, String> {
    let names = entry_points(workspace)?;
    let labels = label_kinds(&capture(
        &[
            bazel.to_owned(),
            "query".to_owned(),
            "--lockfile_mode=error".to_owned(),
            "--output=label_kind".to_owned(),
            "--noshow_progress".to_owned(),
            kinds_query(&names),
        ],
        workspace,
    )?);
    fs::create_dir_all(out).map_err(|err| format!("{}: {err}", out.display()))?;
    let set = out.join("kinds.cquery");
    let expr = labels
        .iter()
        .map(|pair| pair.0.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    fs::write(&set, format!("set({expr})")).map_err(|err| format!("{}: {err}", set.display()))?;
    let listing = capture(
        &[
            bazel.to_owned(),
            "cquery".to_owned(),
            "--lockfile_mode=error".to_owned(),
            "--output=starlark".to_owned(),
            format!("--starlark:expr={}", compatible_expr()),
            "--noshow_progress".to_owned(),
            format!("--query_file={}", set.display()),
        ],
        workspace,
    )?;
    let compatible = listing
        .lines()
        .filter(|item| !item.is_empty())
        .map(|item| main_repo_label(item).to_owned())
        .collect();
    let (unmatched, incompatible) = unbuilt_kinds(&names, &labels, &compatible);
    if !unmatched.is_empty() {
        writeln!(
            io::stderr(),
            "kinds with no non-manual target: {}",
            unmatched.join(" ")
        )
        .map_err(|err| err.to_string())?;
    }
    if !incompatible.is_empty() {
        writeln!(
            io::stderr(),
            "kinds with no Linux-compatible target: {}",
            incompatible.join(" ")
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(one_per_kind(&labels, &compatible))
}

fn build_argv(bazel: &str, out: &Path, name: &str, patterns: &[String]) -> Vec<String> {
    let shown = out.display();
    let mut argv = vec![
        bazel.to_owned(),
        format!("--output_base={shown}/{name}/base"),
        "build".to_owned(),
        "--lockfile_mode=error".to_owned(),
        "--skip_incompatible_explicit_targets".to_owned(),
        "--disk_cache=".to_owned(),
        "--remote_cache=".to_owned(),
        "--experimental_remote_downloader=".to_owned(),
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

fn compare(first: &[u8], second: &[u8]) -> Result<Vec<String>, String> {
    Ok(exec_log::problems(
        &exec_log::read(first)?,
        &exec_log::read(second)?,
    ))
}

fn run(argv: &[String], workspace: &Path) -> Result<(), String> {
    let (program, tail) = argv.split_first().ok_or("empty command")?;
    let status = Command::new(program)
        .args(tail)
        .current_dir(workspace)
        .status()
        .map_err(|err| format!("{program}: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{}` exited with {status}", tail.join(" ")))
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
    let parse = |path: &PathBuf| {
        let bytes = fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
        exec_log::ExecLog::parse(&bytes).map_err(|err| format!("{}: {err}", path.display()))
    };
    exec_log::diff(&parse(first)?, &parse(second)?, top)
}

fn relocated_mode(args: &[String], cwd: &Path) -> Result<Vec<String>, String> {
    let [first, second] = args else {
        return Err("relocated takes two execution logs".to_owned());
    };
    let parse = |name: &String| {
        let path = cwd.join(name);
        let bytes = fs::read(&path).map_err(|err| format!("{}: {err}", path.display()))?;
        exec_log::ExecLog::parse(&bytes).map_err(|err| format!("{}: {err}", path.display()))
    };
    let after = parse(second)?;
    let (hits, found) = exec_log::relocation(&parse(first)?, &after);
    writeln!(
        io::stdout(),
        "second build: {hits} of {} spawns were cache hits",
        after.spawn_count()
    )
    .map_err(|err| err.to_string())?;
    Ok(found)
}

fn family(label: &str) -> &str {
    let path = label.strip_prefix("//").unwrap_or(label);
    path.split(['/', ':']).next().unwrap_or(path)
}

fn shard(targets: &[String], index: usize, count: usize) -> Vec<String> {
    let families: BTreeSet<&str> = targets.iter().map(|item| family(item)).collect();
    let keep: BTreeSet<&str> = families
        .into_iter()
        .enumerate()
        .filter(|entry| entry.0.checked_rem(count) == Some(index))
        .map(|entry| entry.1)
        .collect();
    targets
        .iter()
        .filter(|item| keep.contains(family(item)))
        .cloned()
        .collect()
}

fn parse_shard(arg: &str) -> Result<(usize, usize), String> {
    let bad = || format!("--shard {arg}: want i/n with i < n");
    let (index, count) = arg.split_once('/').ok_or_else(bad)?;
    let first: usize = index.parse().map_err(|err| format!("{}: {err}", bad()))?;
    let total: usize = count.parse().map_err(|err| format!("{}: {err}", bad()))?;
    if first < total {
        Ok((first, total))
    } else {
        Err(bad())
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
            return Ok(());
        }
        Some(("relocated", rest)) => {
            let found = relocated_mode(rest, &cwd()?)?;
            for line in &found {
                writeln!(io::stderr(), "{line}").map_err(|err| err.to_string())?;
            }
            return if found.is_empty() {
                Ok(())
            } else {
                Err(format!("{} relocation problems", found.len()))
            };
        }
        _ => {}
    }
    let mut bazel = None;
    let mut out = None;
    let mut patterns = Vec::new();
    let mut kinds = false;
    let mut part = (0, 1);
    let mut tokens = argv.into_iter();
    while let Some(arg) = tokens.next() {
        match arg.as_str() {
            "--bazel" => bazel = tokens.next(),
            "--out" => out = tokens.next().map(PathBuf::from),
            "--kinds" => kinds = true,
            "--shard" => part = parse_shard(&tokens.next().unwrap_or_default())?,
            _ => patterns.push(arg),
        }
    }
    let bazel_bin = bazel.ok_or("--bazel is required")?;
    let out_dir = out.ok_or("--out is required")?;
    let workspace = PathBuf::from(
        env::var("BUILD_WORKSPACE_DIRECTORY")
            .map_err(|error| format!("run with `bazel run`: {error}"))?,
    );
    if kinds {
        let targets = shard(
            &kind_targets(&bazel_bin, &out_dir, &workspace)?,
            part.0,
            part.1,
        );
        writeln!(io::stdout(), "kinds: {} targets", targets.len())
            .map_err(|err| err.to_string())?;
        patterns.extend(targets);
    }
    if patterns.is_empty() {
        return Err("at least one pattern or --kinds is required".to_owned());
    }
    for name in ["first", "second"] {
        build(&bazel_bin, &out_dir, name, &patterns, &workspace)?;
    }
    let read = |name: &str| {
        let path = out_dir.join(format!("{name}.log"));
        fs::read(&path).map_err(|err| format!("{}: {err}", path.display()))
    };
    let found = compare(&read("first")?, &read("second")?)?;
    for line in &found {
        writeln!(io::stderr(), "{line}").map_err(|err| err.to_string())?;
    }
    if found.is_empty() {
        Ok(())
    } else {
        Err(format!("{} nondeterministic actions", found.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &[u8] = include_bytes!("exec_log/fixtures/first.log.zst");
    const SECOND: &[u8] = include_bytes!("exec_log/fixtures/second.log.zst");
    const CACHE_FIRST: &[u8] = include_bytes!("exec_log/fixtures/cache_first.log.zst");
    const CACHE_SECOND: &[u8] = include_bytes!("exec_log/fixtures/cache_second.log.zst");

    #[test]
    fn the_kinds_query_matches_the_rule_kinds_and_skips_manual_targets() {
        let names = ["a_rule".to_owned(), "b_rule".to_owned()];
        assert_eq!(
            kinds_query(&names),
            "kind('^(a_rule|b_rule|_(a_rule|b_rule)_forward) rule$', //...) except attr(tags, manual, //...)"
        );
    }

    #[test]
    fn a_forward_rule_class_counts_as_its_entry_point_kind() {
        let labels = label_kinds("_a_bin_forward rule //x:a\n_b_lib rule //y:b\nc rule //z:c\n");
        assert_eq!(
            labels,
            [
                ("//x:a".to_owned(), "a_bin".to_owned()),
                ("//y:b".to_owned(), "_b_lib".to_owned()),
                ("//z:c".to_owned(), "c".to_owned()),
            ]
        );
    }

    #[test]
    fn kinds_without_a_target_or_a_compatible_target_are_reported() {
        let names = ["a", "b", "c"].map(str::to_owned);
        let labels = label_kinds("a rule //x:a\nb rule //y:b\n");
        let compatible = std::iter::once("//x:a".to_owned()).collect();
        assert_eq!(
            unbuilt_kinds(&names, &labels, &compatible),
            (vec!["c".to_owned()], vec!["b".to_owned()])
        );
    }

    #[test]
    fn the_entry_points_are_read_from_each_lang_json() {
        let scratch = dx_test_scratch::scratch("determinism_kinds").unwrap();
        let dir = scratch.path();
        for (lang, names) in [("x", "[\"b\", \"a\"]"), ("y", "[\"a\", \"c\"]")] {
            fs::create_dir_all(dir.join(lang)).unwrap();
            fs::write(
                dir.join(lang).join("lang.json"),
                format!("{{\"entry_points\": {names}}}"),
            )
            .unwrap();
        }
        assert_eq!(entry_points(dir).unwrap(), ["a", "b", "c"]);
    }

    #[test]
    fn the_first_compatible_label_of_each_kind_is_picked() {
        let labels = label_kinds(
            "b_rule rule //z:b\na_rule rule //y:a2\na_rule rule //x:a1\nb_rule rule //w:b\nc_rule rule //v:c\n",
        );
        let compatible = ["//x:a1", "//y:a2", "//z:b"]
            .map(str::to_owned)
            .into_iter()
            .collect();
        assert_eq!(one_per_kind(&labels, &compatible), ["//x:a1", "//z:b"]);
    }

    #[test]
    fn a_shard_keeps_whole_top_level_packages() {
        let targets = ["//a/x:1", "//b:2", "//a:3", "//c/y/z:4", "//d:5"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(shard(&targets, 0, 2), ["//a/x:1", "//a:3", "//c/y/z:4"]);
        assert_eq!(shard(&targets, 1, 2), ["//b:2", "//d:5"]);
        assert_eq!(shard(&targets, 0, 1), targets);
    }

    #[test]
    fn the_shard_argument_is_index_over_count() {
        assert_eq!(parse_shard("1/3"), Ok((1, 3)));
        drop(parse_shard("3/3").unwrap_err());
        drop(parse_shard("1").unwrap_err());
        drop(parse_shard("").unwrap_err());
    }

    #[test]
    fn the_cquery_label_loses_the_main_repo_prefix() {
        assert_eq!(main_repo_label("@@//x:a"), "//x:a");
        assert_eq!(main_repo_label("//x:a"), "//x:a");
    }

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
                "--disk_cache=",
                "--remote_cache=",
                "--experimental_remote_downloader=",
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
    fn the_stamped_action_is_reported() {
        let found = compare(FIRST, SECOND).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("//:stamped"));
    }

    #[test]
    fn relocated_mode_fails_a_spawn_that_missed_the_cache() {
        let dir = PathBuf::from(env::var("TEST_TMPDIR").unwrap());
        fs::write(dir.join("first.zst"), CACHE_FIRST).unwrap();
        fs::write(dir.join("second.zst"), CACHE_SECOND).unwrap();
        let args = ["first.zst".to_owned(), "second.zst".to_owned()];
        let found = relocated_mode(&args, &dir).unwrap();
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
        drop(relocated_mode(&args[..1], &dir).unwrap_err());
    }

    #[test]
    fn diff_mode_reads_two_logs() {
        let dir = PathBuf::from(env::var("TEST_TMPDIR").unwrap());
        fs::write(dir.join("cache_first.log.zst"), CACHE_FIRST).unwrap();
        fs::write(dir.join("cache_second.log.zst"), CACHE_SECOND).unwrap();
        let args =
            |list: &[&str]| -> Vec<String> { list.iter().map(|left| (*left).to_owned()).collect() };
        let lines = diff_mode(
            &args(&["cache_first.log.zst", "cache_second.log.zst"]),
            &dir,
        )
        .unwrap();
        assert!(
            lines
                .iter()
                .any(|item| item.starts_with("  input changed.txt: ")),
            "{lines:?}"
        );
        let top_lines = diff_mode(
            &args(&["--top", "1", "cache_first.log.zst", "cache_second.log.zst"]),
            &dir,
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
        drop(diff_mode(&args(&["cache_first.log.zst"]), &dir).unwrap_err());
        drop(diff_mode(&args(&["--top", "x", "a", "b"]), &dir).unwrap_err());
        drop(diff_mode(&args(&["missing", "cache_second.log.zst"]), &dir).unwrap_err());
    }
}
