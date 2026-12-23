use crate::real::tool_env::{scrub, sort_json};
use quality_exec_schema::{scrubbed, sorted_json};

const TWO_RUNS: &[(&str, &str, &str)] = &[
    (
        "asciidoctor",
        "<div id=\"footer-text\">\nLast updated 2026-12-23 00:16:43 UTC\n</div>\n",
        "<div id=\"footer-text\">\nLast updated 2026-12-23 00:20:28 UTC\n</div>\n",
    ),
    (
        "biome",
        r#"{"summary":{"changed":0,"duration":1002521,"scannerDuration":81},"diagnostics":[]}"#,
        r#"{"summary":{"changed":0,"duration":988017,"scannerDuration":102},"diagnostics":[]}"#,
    ),
    (
        "cfn_lint",
        "        \"Id\": \"3e3933eb-91c8-7cd8-8bd0-158acf1c934e\",\n        \"Level\": \"Error\",\n",
        "        \"Id\": \"6e91ce87-02d6-2470-97ee-4545d26af6c5\",\n        \"Level\": \"Error\",\n",
    ),
    (
        "checkmake",
        "2026/12/07 06:56:21 Running rule 'minphony'...\n2026/12/07 06:56:21 Running rule 'maxbodylength'...\n",
        "2026/12/07 06:58:02 Running rule 'maxbodylength'...\n2026/12/07 06:58:03 Running rule 'minphony'...\n",
    ),
    (
        "container_structure_test",
        "time=\"2026-12-07T06:56:22Z\" level=fatal msg=\"FAIL\"\n",
        "time=\"2026-12-07T06:58:04Z\" level=fatal msg=\"FAIL\"\n",
    ),
    (
        "csharpier",
        "Checked 1 files in 253ms.\n",
        "Checked 1 files in 1223ms.\n",
    ),
    (
        "dart",
        "Formatted 1 file (1 changed) in 0.01 seconds.\n",
        "Formatted 1 file (1 changed) in 0.24 seconds.\n",
    ),
    (
        "dialyzer",
        "  Proceeding with analysis...\nbad.erl:5:1: Function f/0 has no local return\n done in 0m0.34s\n",
        "  Proceeding with analysis...\nbad.erl:5:1: Function f/0 has no local return\n done in 1m12.62s\n",
    ),
    (
        "luals",
        r#"{"file:///s/a.lua":[{"code":"global-element","range":{"start":{"line":5}}},{"code":"missing-global-doc","range":{"start":{"line":6}}}]}"#,
        r#"{"file:///s/a.lua":[{"code":"missing-global-doc","range":{"start":{"line":6}}},{"code":"global-element","range":{"start":{"line":5}}}]}"#,
    ),
    (
        "lychee",
        r#"{"duration":{"secs": 0, "nanos": 1200},"success_map":{"a.md":[{"url":"x"},{"url":"y"}]}}"#,
        r#"{"duration":{"secs": 1, "nanos": 77},"success_map":{"a.md":[{"url":"y"},{"url":"x"}]}}"#,
    ),
    (
        "redocly",
        "a.yaml: validated in 20ms\n",
        "a.yaml: validated in 118ms\n",
    ),
    (
        "sqlfluff",
        r#"[{"filepath": "a.sql", "violations": [], "timings": {"templating": 0.00029067300056340173, "AM03": 3.6470000850385986e-06}}]"#,
        r#"[{"filepath": "a.sql", "violations": [], "timings": {"templating": 0.0003361270000823424, "AM03": 4.1e-06}}]"#,
    ),
    (
        "taplo",
        "ERROR taplo:format_files: the file is not properly formatted path=\"a.toml\"\nERROR operation failed error=some files were not properly formatted\n",
        "ERROR taplo:format_files: the file is not properly formatted path=\"a.toml\"\n",
    ),
    (
        "terraform",
        "{\"@level\":\"info\",\"@timestamp\":\"2026-12-23T00:16:46.820222Z\",\"type\":\"version\"}\n",
        "{\"@level\":\"info\",\"@timestamp\":\"2026-12-23T00:20:30.5548Z\",\"type\":\"version\"}\n",
    ),
    (
        "trivy_config",
        "  \"ReportID\": \"01a24f49-f182\",\n  \"CreatedAt\": \"2026-12-07T06:56:22.1Z\",\n",
        "  \"ReportID\": \"77c0d1e2-0b13\",\n  \"CreatedAt\": \"2026-12-07T06:58:04.25Z\",\n",
    ),
    (
        "trivy_image_config",
        "  \"ReportID\": \"01a24f49-f182\",\n  \"CreatedAt\": \"2026-12-07T06:56:22.1Z\",\n",
        "  \"ReportID\": \"77c0d1e2-0b13\",\n  \"CreatedAt\": \"2026-12-07T06:58:04.25Z\",\n",
    ),
];

fn captured(tool_id: &str, output: &str) -> String {
    let fixed = scrubbed(output.as_bytes(), &scrub(tool_id));
    let kept = if sort_json(tool_id) {
        sorted_json(&fixed)
    } else {
        fixed
    };
    String::from_utf8(kept).expect("text")
}

#[test]
fn two_runs_of_a_tool_leave_one_capture() {
    for &(tool_id, first, second) in TWO_RUNS {
        assert_ne!(first, second, "{tool_id}");
        assert_eq!(
            captured(tool_id, first),
            captured(tool_id, second),
            "{tool_id}"
        );
    }
}

#[test]
fn a_taplo_failure_other_than_the_summary_stays_in_the_capture() {
    let output = "ERROR operation failed error=failed to load the schema\n";
    assert_eq!(captured("taplo", output), output);
}
