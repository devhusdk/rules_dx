#![deny(clippy::indexing_slicing, clippy::string_slice)]

use quality_parse::action::{ParseInputs, parse_request};
use quality_parse::entry::{RunnerError, read_sources};
use quality_runner::entry;
use quality_runner::split;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[inline]
#[must_use]
pub fn run_cli(args: &[String]) -> i32 {
    dx_output::init_diagnostics(false);
    quality_worker::main_with("quality_runner", run_args, args)
}

fn run_args(args: &[String]) -> Result<(), String> {
    for invocation in entry::invocations(args, &["--output", "--shard"])? {
        entry::run_request(
            &invocation.request,
            invocation.flags.required("--output")?,
            invocation.flags.optional("--shard"),
            quality_spawn::spawn,
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[inline]
pub fn run_request(
    request_path: &str,
    output: &str,
    shard: Option<&str>,
) -> Result<(), RunnerError> {
    let request = entry::read_request(request_path)?;
    let files = read_sources(&request.sources)?;
    let scratch_parent = request
        .scratch_parent
        .as_deref()
        .map_or_else(env::temp_dir, PathBuf::from);
    let exec_root = env::current_dir()
        .map_err(|error| RunnerError::ExecFailed(format!("current dir: {error}")))?;
    let plan_path = format!("{output}.plan.json");
    let parse_plan_path = format!("{output}.parse-plan.json");
    let capture_path = format!("{output}.capture.json");
    let outputs = split::PlanOutputs {
        parse_plan: &parse_plan_path,
        plan: &plan_path,
    };
    let inputs = ParseInputs {
        capture: &capture_path,
        parse_plan: &parse_plan_path,
        scratch_parent: &scratch_parent,
    };
    let ran = split::plan_request(&request, Some(&files), &outputs)
        .and_then(|()| {
            quality_exec::run_files(
                Path::new(&plan_path),
                Path::new(&capture_path),
                &exec_root,
                &scratch_parent,
            )
            .map_err(|error| RunnerError::ExecFailed(error.0))
        })
        .and_then(|()| parse_request(&inputs, output, shard, Some(&files)));
    drop(fs::remove_file(&plan_path));
    drop(fs::remove_file(&parse_plan_path));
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
        assert!(!root.join("out.pb.parse-plan.json").exists());
        assert!(!root.join("out.pb.capture.json").exists());
    }

    #[test]
    fn cli_runs_a_request_and_reports_an_unreadable_source() {
        let dir = dx_test_scratch::tempdir("live-cli");
        let root = dir.path();
        let source = root.join("a.rs");
        fs::write(&source, "fn main() {}\n").unwrap();
        let log = root.join("rustc.log");
        fs::write(&log, "").unwrap();
        fs::create_dir_all(root.join("scratch")).unwrap();
        let output = root.join("out.pb");
        let run = |exec: &Path| {
            let doc = json!({
                "schema_version": 1i32,
                "producer": "//pkg:src",
                "capability": "typecheck",
                "scratch_parent": root.join("scratch").to_str().unwrap(),
                "stages": [{"tool": "rustc", "classes": ["rust"], "sources": ["a.rs"]}],
                "sources": [{"workspace": "a.rs", "exec": exec.to_str().unwrap()}],
                "tools": {"rustc": {"binary": null, "files": [], "env": [], "upstream": [log.to_str().unwrap()]}},
            });
            run_cli(&owned(&[
                "--output",
                output.to_str().unwrap(),
                &format!("--json={doc}"),
            ]))
        };
        assert_eq!(run(&source), 0i32);
        assert!(output.is_file());
        assert_eq!(run(&root.join("absent.rs")), 1i32);
    }

    #[test]
    fn run_args_rejects_a_malformed_param_file() {
        for argv in [
            vec!["--request", "r.json"],
            vec!["--nope"],
            vec!["--output"],
            vec!["--json={}"],
            vec!["--output", "o.pb", "--line=x"],
            vec!["--output", "o.pb", "--output", "p.pb"],
            vec!["--output", "o.pb", "--json={not json"],
        ] {
            let error = run_args(&owned(&argv)).expect_err("a malformed param file fails");
            assert!(!error.is_empty(), "{argv:?}");
        }
    }
}
