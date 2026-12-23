use dx_testing::resolve_runfiles;
use quality_result::decode_validated;
use std::collections::BTreeSet;
use std::fs;

fn words(name: &str) -> BTreeSet<String> {
    std::env::var(name)
        .expect(name)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn tools_with_findings(path: &str) -> Vec<String> {
    let bytes = fs::read(resolve_runfiles(path)).expect(path);
    let result = decode_validated(&bytes).expect(path);
    let rewriter = match result.stages.as_slice() {
        [stage] if !result.replacements.is_empty() => Some(stage.tool_id.clone()),
        _ => None,
    };
    result
        .initial_diagnostics
        .into_iter()
        .chain(result.terminal_diagnostics)
        .map(|diagnostic| diagnostic.tool_id)
        .chain(rewriter)
        .collect()
}

#[test]
fn every_tool_with_a_capture_finds_something_in_a_steady_capture_target() {
    let found: BTreeSet<String> = words("RESULTS")
        .iter()
        .flat_map(|path| tools_with_findings(path))
        .collect();
    let silent: Vec<_> = words("CAPTURED_TOOLS")
        .difference(&found)
        .cloned()
        .collect();
    assert_eq!(
        silent,
        Vec::<String>::new(),
        "add a source with a finding for these tools to steady_sources/families.bzl"
    );
}
