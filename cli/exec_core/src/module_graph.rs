use dx_plan::resolve::QueryRunner;
use dx_process::BazelHead;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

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
    if ran.code != Some(0i32) {
        return Err(failed(
            String::from_utf8_lossy(&ran.stderr).trim().to_owned(),
        ));
    }
    let graph: Value =
        serde_json::from_slice(&ran.stdout).map_err(|error| failed(error.to_string()))?;
    let modules = graph
        .get("dependencies")
        .and_then(Value::as_array)
        .ok_or_else(|| failed("it lists no dependencies".to_owned()))?;
    Ok(modules
        .iter()
        .filter_map(|module| {
            let text = |key| module.get(key).and_then(Value::as_str).map(str::to_owned);
            Some((text("name")?, text("version")?))
        })
        .collect())
}
