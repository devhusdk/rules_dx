#![deny(clippy::indexing_slicing, clippy::string_slice)]

use clap::Parser;
use core::iter;
use quality_runner::entry::{self, RunnerError};
use quality_runner::split;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(disable_help_flag = true)]
struct Cli {
    #[arg(long, allow_hyphen_values = true, overrides_with = "output")]
    output: String,
    #[arg(long, allow_hyphen_values = true, overrides_with = "request")]
    request: String,
    #[arg(long, allow_hyphen_values = true, overrides_with = "shard")]
    shard: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Cli, RunnerError> {
    Cli::try_parse_from(iter::once("quality_runner").chain(args.iter().map(String::as_str)))
        .map_err(|error| RunnerError::Args {
            message: dx_output::parse_error(&error, args),
        })
}

#[inline]
#[must_use]
pub fn run_cli(args: &[String]) -> i32 {
    dx_output::init_diagnostics(false);
    match parse_args(args).and_then(|cli| {
        entry::run_request(
            &cli.request,
            &cli.output,
            cli.shard.as_deref(),
            quality_spawn::spawn,
        )
    }) {
        Ok(()) => 0,
        Err(error) => {
            tracing::error!("quality_runner: {error}");
            1
        }
    }
}

#[inline]
pub fn run_request(
    request_path: &str,
    output: &str,
    shard: Option<&str>,
) -> Result<(), RunnerError> {
    let request = entry::read_request(request_path)?;
    let files = entry::read_sources(&request.sources)?;
    let scratch_parent = request
        .scratch_parent
        .as_deref()
        .map_or_else(env::temp_dir, PathBuf::from);
    let exec_root = env::current_dir()
        .map_err(|error| RunnerError::ExecFailed(format!("current dir: {error}")))?;
    let plan_path = format!("{output}.plan.json");
    let capture_path = format!("{output}.capture.json");
    let ran = split::plan_request(&request, Some(&files), &plan_path)
        .and_then(|()| {
            quality_exec::run_files(
                Path::new(&plan_path),
                Path::new(&capture_path),
                &exec_root,
                &scratch_parent,
            )
            .map_err(|error| RunnerError::ExecFailed(error.0))
        })
        .and_then(|()| split::parse_request(&request, &capture_path, output, shard, Some(&files)));
    drop(fs::remove_file(&plan_path));
    drop(fs::remove_file(&capture_path));
    ran
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn owned(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn a_failed_exec_keeps_its_message_and_leaves_no_scratch_or_temp_files() {
        let dir = dx_test_scratch::tempdir("split");
        let root = dir.path().to_path_buf();
        let source = root.join("docs/a.md");
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, "[b](b.md)\n").unwrap();
        let request = root.join("request.json");
        let doc = json!({
            "schema_version": 1i32,
            "producer": "//pkg:src",
            "capability": "lint",
            "scratch_parent": root.join("scratch").to_str().unwrap(),
            "stages": [{"tool": "lychee", "classes": ["markdown"], "sources": ["docs/a.md"]}],
            "sources": [{"workspace": "docs/a.md", "exec": source.to_str().unwrap()}],
            "tools": {"lychee": {"binary": "external/lychee/lychee", "files": [], "env": [], "upstream": []}},
        });
        fs::write(&request, serde_json::to_vec(&doc).unwrap()).unwrap();
        fs::create_dir_all(root.join("scratch")).unwrap();
        let output = root.join("out.pb");
        let error = run_request(
            request.to_str().unwrap(),
            output.to_str().unwrap(),
            Some("link-check"),
        )
        .expect_err("missing binary");
        let RunnerError::ExecFailed(detail) = error else {
            panic!("unexpected error: {error:?}")
        };
        assert!(!detail.is_empty() && !detail.contains("exited"), "{detail}");
        let scratch: Vec<_> = fs::read_dir(root.join("scratch")).unwrap().collect();
        assert!(scratch.is_empty(), "{scratch:?}");
        assert!(!root.join("out.pb.plan.json").exists());
        assert!(!root.join("out.pb.capture.json").exists());
    }

    #[test]
    fn cli_runs_a_request_and_reports_a_missing_one() {
        let dir = dx_test_scratch::tempdir("live-cli");
        let root = dir.path();
        let source = root.join("a.rs");
        fs::write(&source, "fn main() {}\n").unwrap();
        let log = root.join("rustc.log");
        fs::write(&log, "").unwrap();
        fs::create_dir_all(root.join("scratch")).unwrap();
        let request = root.join("request.json");
        let doc = json!({
            "schema_version": 1i32,
            "producer": "//pkg:src",
            "capability": "typecheck",
            "scratch_parent": root.join("scratch").to_str().unwrap(),
            "stages": [{"tool": "rustc", "classes": ["rust"], "sources": ["a.rs"]}],
            "sources": [{"workspace": "a.rs", "exec": source.to_str().unwrap()}],
            "tools": {"rustc": {"binary": null, "files": [], "env": [], "upstream": [log.to_str().unwrap()]}},
        });
        fs::write(&request, serde_json::to_vec(&doc).unwrap()).unwrap();
        let output = dir.path().join("out.pb");
        let run = |path: &Path| {
            run_cli(&owned(&[
                "--request",
                path.to_str().unwrap(),
                "--output",
                output.to_str().unwrap(),
            ]))
        };
        assert_eq!(run(&request), 0i32);
        assert!(output.is_file());
        assert_eq!(run(&dir.path().join("absent.json")), 1i32);
    }

    #[test]
    fn cli_takes_request_output_and_shard() {
        let cli =
            parse_args(&owned(&["--request", "r.json", "--output", "o.pb"])).expect("valid flags");
        assert_eq!(cli.request, "r.json");
        assert_eq!(cli.output, "o.pb");
        assert_eq!(cli.shard, None);
        let sharded = parse_args(&owned(&[
            "--request",
            "r.json",
            "--output",
            "o.pb",
            "--shard",
            "py",
        ]))
        .expect("valid flags");
        assert_eq!(sharded.shard.as_deref(), Some("py"));
        for argv in [
            vec!["--producer", "x"],
            vec!["--capability", "lint"],
            vec!["--stage", "a;b;c"],
            vec!["--source", "a=b"],
            vec!["--real"],
            vec!["--nope"],
            vec!["--request", "r.json"],
            vec!["--output", "o.pb"],
        ] {
            let Err(error) = parse_args(&owned(&argv)) else {
                panic!("{argv:?} must fail")
            };
            let RunnerError::Args { message } = error else {
                panic!("unexpected error: {error:?}")
            };
            assert!(!message.is_empty(), "{message}");
        }
    }
}
