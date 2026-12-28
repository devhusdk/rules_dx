use dx_plan::resolve::QueryRunner;
use dx_process::BazelHead;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const EXTENSION_FAILED: i32 = 2;

pub fn versions(
    head: &BazelHead,
    query_runner: &dyn QueryRunner,
    root: &Path,
) -> Result<BTreeMap<String, String>, String> {
    let mut argv = head.clone().with_options(Vec::new()).argv("mod");
    argv.extend(
        [
            "graph",
            "--depth=1",
            "--output=json",
            "--check_direct_dependencies=off",
        ]
        .map(str::to_owned),
    );
    let failed = |detail: String| format!("`bazel mod graph` failed: {detail}");
    let ran = query_runner
        .run_query(&argv, root)
        .map_err(|error| failed(error.to_string()))?;
    let stderr = || failed(String::from_utf8_lossy(&ran.stderr).trim().to_owned());
    if ran.code != Some(0i32) && ran.code != Some(EXTENSION_FAILED) {
        return Err(stderr());
    }
    let modules = dependencies(&ran.stdout).map_err(|detail| match ran.code {
        Some(0i32) => failed(detail),
        _ => stderr(),
    })?;
    Ok(modules
        .iter()
        .filter_map(|module| {
            let text = |key| module.get(key).and_then(Value::as_str).map(str::to_owned);
            Some((text("name")?, text("version")?))
        })
        .collect())
}

fn dependencies(stdout: &[u8]) -> Result<Vec<Value>, String> {
    let mut graph: Value = serde_json::from_slice(stdout).map_err(|error| error.to_string())?;
    match graph.get_mut("dependencies").map(Value::take) {
        Some(Value::Array(modules)) => Ok(modules),
        _ => Err("it lists no dependencies".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::versions;
    use dx_plan::resolve::{QueryResult, QueryRunner};
    use dx_process::BazelHead;
    use std::io;
    use std::path::Path;

    struct Ran(i32, &'static str);

    impl QueryRunner for Ran {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Ok(QueryResult {
                code: Some(self.0),
                stderr: b"ERROR: it broke".to_vec(),
                stdout: self.1.as_bytes().to_vec(),
            })
        }
    }

    #[test]
    fn a_failed_extension_keeps_the_graph_and_any_other_failure_does_not() {
        const GRAPH: &str = r#"{"dependencies": [{"name": "platforms", "version": "1.0.0"}]}"#;
        let read = |ran: Ran| versions(&BazelHead::default(), &ran, Path::new("/workspace"));
        for code in [0, 2] {
            let found = read(Ran(code, GRAPH)).expect("a graph");
            assert_eq!(found.get("platforms").map(String::as_str), Some("1.0.0"));
        }
        for ran in [Ran(1, GRAPH), Ran(2, ""), Ran(2, "{}")] {
            let error = read(ran).expect_err("no graph");
            assert!(error.contains("it broke"), "{error}");
        }
    }
}
