use quality_parse::action::{ParseInputs, parse_request};
use quality_plan_types::entry::{RunnerError, read_sources};
use quality_real_tools::REAL_TOOLS;
use quality_request::entry::read_request;
use quality_request::request::RealRequest;
use quality_runner::split;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[inline]
pub fn run_request(
    request_path: &str,
    output: &str,
    shard: Option<&str>,
) -> Result<(), RunnerError> {
    run(&read_request(request_path, REAL_TOOLS)?, output, shard)
}

#[inline]
pub fn run(request: &RealRequest, output: &str, shard: Option<&str>) -> Result<(), RunnerError> {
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
    let ran = split::plan_request(request, Some(&files), &outputs)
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
}
