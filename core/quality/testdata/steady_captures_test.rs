use dx_testing::read_runfiles;
use serde_json::Value;
use std::collections::BTreeSet;

fn words(name: &str) -> BTreeSet<String> {
    std::env::var(name)
        .expect(name)
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

fn planned_tools(plan: &str) -> Vec<String> {
    let json: Value = serde_json::from_str(&read_runfiles(plan)).expect(plan);
    json["stages"]
        .as_array()
        .expect(plan)
        .iter()
        .map(|stage| stage["tool"].as_str().expect(plan).to_owned())
        .collect()
}

#[test]
fn the_steady_capture_tests_run_every_tool_with_a_capture() {
    let run: BTreeSet<String> = words("PLANS")
        .iter()
        .flat_map(|plan| planned_tools(plan))
        .collect();
    let missing: Vec<_> = words("CAPTURED_TOOLS").difference(&run).cloned().collect();
    assert_eq!(
        missing,
        Vec::<String>::new(),
        "add a dirty source for these tools to steady_sources/families.bzl"
    );
}
