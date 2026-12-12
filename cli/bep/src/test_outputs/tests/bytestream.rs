use core::cell::Cell;
use std::path::Path;

use serde_json::Value;

use super::{
    bep, out_uri, outputs, test_result, test_result_with_identity, test_summary, want_path,
};
use crate::OutputLocations;

#[test]
fn bytestream_test_outputs_resolve_through_the_workspace_fallback() {
    use std::path::Path;
    let ws = Path::new("/ws");
    let stream = [test_result(
        "//cli/bep:dx_bep_test",
        &[
            ("test.xml", "bytestream://remote.buildbuddy.io/blobs/abc/10"),
            (
                "test.lcov",
                "bytestream://remote.buildbuddy.io/blobs/def/20",
            ),
            (
                "test.outputs__outputs.zip",
                "bytestream://remote.buildbuddy.io/blobs/ghi/30",
            ),
        ],
    )]
    .join("\n");
    let locations = OutputLocations::new(ws);
    let got = outputs(bep(&stream), || Some(locations.clone())).expect("workspace root");
    assert_eq!(got.len(), 3);
    assert_eq!(
        got[2].exec_path,
        want_path(
            "/ws",
            &[
                "bazel-testlogs",
                "cli/bep",
                "dx_bep_test",
                "test.outputs",
                "outputs.zip"
            ]
        )
    );
    assert_eq!(
        got[1].exec_path,
        want_path(
            "/ws",
            &["bazel-testlogs", "cli/bep", "dx_bep_test", "coverage.dat"]
        )
    );
    assert_eq!(got[1].name, "test.lcov");
    assert_eq!(
        got[0].exec_path,
        want_path(
            "/ws",
            &["bazel-testlogs", "cli/bep", "dx_bep_test", "test.xml"]
        )
    );
}

#[test]
fn bytestream_retried_attempt_outputs_zip_resolves_under_test_attempts() {
    use std::path::Path;
    let zip = [(
        "test.outputs__outputs.zip",
        "bytestream://remote.buildbuddy.io/blobs/abc/10",
    )];
    let stream = [
        test_result_with_identity("//a:t", 1, 1, 1, &zip),
        test_result_with_identity("//a:t", 1, 1, 2, &zip),
    ]
    .join("\n");
    let locations = OutputLocations::new(Path::new("/ws"));
    let got = outputs(bep(&stream), || Some(locations.clone())).expect("collect");
    assert_eq!(got.len(), 2);
    assert_eq!(
        got[0].exec_path,
        want_path(
            "/ws",
            &[
                "bazel-testlogs",
                "a",
                "t",
                "test_attempts",
                "attempt_1.outputs",
                "outputs.zip"
            ]
        )
    );
    assert_eq!(
        got[1].exec_path,
        want_path(
            "/ws",
            &["bazel-testlogs", "a", "t", "test.outputs", "outputs.zip"]
        )
    );
}

#[test]
fn bytestream_test_outputs_resolve_from_reported_roots() {
    use std::path::Path;
    let mut locations = OutputLocations::new(Path::new("/ws"));
    locations.apply_bazel_info(
        b"bazel-testlogs: /out/k8-fastbuild/testlogs\nexecution_root: /out/execroot\n",
    );
    let stream = [
        test_summary("//a:t", Some(3)),
        test_result_with_identity(
            "//a:t",
            2,
            3,
            2,
            &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/abc/10")],
        ),
        test_result_with_identity(
            "//a:t",
            2,
            3,
            1,
            &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/def/20")],
        ),
        test_result_with_identity(
            "@@dep+//pkg:t",
            1,
            1,
            1,
            &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/ghi/30")],
        ),
    ]
    .join("\n");
    let got = outputs(bep(&stream), || Some(locations.clone())).expect("reported roots");
    assert_eq!(got.len(), 3);
    assert_eq!(
        got[0].exec_path,
        want_path(
            "/out/k8-fastbuild/testlogs",
            &[
                "a",
                "t",
                "shard_3_of_3_run_2_of_2",
                "test_attempts",
                "attempt_1.xml"
            ]
        ),
        "a superseded attempt reads its own file"
    );
    assert_eq!(
        got[1].exec_path,
        want_path(
            "/out/k8-fastbuild/testlogs",
            &["a", "t", "shard_3_of_3_run_2_of_2", "test.xml"]
        ),
        "the final attempt reads the canonical file"
    );
    assert_eq!(
        got[2].exec_path,
        want_path(
            "/out/k8-fastbuild/testlogs",
            &["external", "dep+", "pkg", "t", "test.xml"]
        )
    );
    assert_ne!(got[0].exec_path, got[1].exec_path);
}

#[test]
fn bytestream_path_prefix_is_the_testlogs_root_under_the_execution_root() {
    use std::path::Path;
    let mut locations = OutputLocations::new(Path::new("/ws"));
    locations.apply_bazel_info(
        b"bazel-testlogs: /out/k8-fastbuild/testlogs\nexecution_root: /out/execroot\n",
    );
    let stream = [r#"{"id":{"testResult":{"label":"//a:t","run":1,"shard":1,"attempt":1}},"testResult":{"status":"PASSED","testActionOutput":[{"name":"test.xml","uri":"bytestream://remote.buildbuddy.io/blobs/abc/10","pathPrefix":["bazel-out","k8-fastbuild","testlogs"]}]}}"#.to_owned()]
    .join("\n");
    let prefixed = outputs(bep(&stream), || Some(locations.clone())).expect("path prefix");
    assert_eq!(
        prefixed[0].exec_path,
        want_path(
            "/out/execroot",
            &[
                "bazel-out",
                "k8-fastbuild",
                "testlogs",
                "a",
                "t",
                "test.xml"
            ]
        ),
        "path prefixes are execution-root relative"
    );
    let mut workspace_only = OutputLocations::new(Path::new("/ws"));
    workspace_only.apply_bazel_info(b"bazel-testlogs: /out/k8-fastbuild/testlogs\n");
    let unprefixed_stream = [r#"{"id":{"testResult":{"label":"//a:t","run":1,"shard":1,"attempt":1}},"testResult":{"status":"PASSED","testActionOutput":[{"name":"test.xml","uri":"bytestream://remote.buildbuddy.io/blobs/abc/10","pathPrefix":["bazel-out","k8-fastbuild","testlogs","a","t"]}]}}"#.to_owned()]
    .join("\n");
    let unprefixed =
        outputs(bep(&unprefixed_stream), || Some(workspace_only.clone())).expect("no execroot");
    assert_eq!(
        unprefixed[0].exec_path,
        want_path("/out/k8-fastbuild/testlogs", &["a", "t", "test.xml"]),
        "without an execution root the testlogs root still resolves"
    );
}

fn configuration_event(id: &str, mnemonic: &str) -> String {
    serde_json::json!({
        "id": {"configuration": {"id": id}},
        "configuration": {"mnemonic": mnemonic, "platformName": "k8"},
    })
    .to_string()
}

fn configured_result(label: &str, config: &str, run: u32, output: &Value) -> String {
    serde_json::json!({
        "id": {"testResult": {
            "label": label,
            "run": run,
            "shard": 1,
            "attempt": 1,
            "configuration": {"id": config},
        }},
        "testResult": {"status": "PASSED", "testActionOutput": [output]},
    })
    .to_string()
}

fn bytestream_xml() -> Value {
    serde_json::json!({
        "name": "test.xml",
        "uri": "bytestream://remote.buildbuddy.io/blobs/abc/25",
    })
}

fn configuration_locations() -> OutputLocations {
    let mut locations = OutputLocations::new(Path::new("/ws"));
    locations.apply_bazel_info(
        b"bazel-testlogs: /out/k8-fastbuild/testlogs\nexecution_root: /out/execroot\noutput_path: /out\n",
    );
    locations
}

#[test]
fn bytestream_test_outputs_resolve_under_the_configuration_mnemonic() {
    let locations = configuration_locations();
    let stream = [
        configuration_event("cfgST", "k8-fastbuild-ST-2c5af747e1f8"),
        configured_result("//a:t", "cfgST", 1, &bytestream_xml()),
        configured_result("//b:t", "cfgLate", 1, &bytestream_xml()),
        configured_result("//c:t", "cfgUnknown", 1, &bytestream_xml()),
        configured_result("//d:t", "cfgTop", 1, &bytestream_xml()),
        configuration_event("cfgLate", "k8-opt-ST-0123456789ab"),
        configuration_event("cfgTop", "k8-fastbuild"),
    ]
    .join("\n");
    let got = outputs(bep(&stream), || Some(locations.clone())).expect("configuration");
    let paths: Vec<_> = got.iter().map(|file| file.exec_path.clone()).collect();
    assert_eq!(
        paths,
        vec![
            want_path(
                "/out",
                &[
                    "k8-fastbuild-ST-2c5af747e1f8",
                    "testlogs",
                    "a",
                    "t",
                    "test.xml"
                ]
            ),
            want_path(
                "/out",
                &["k8-opt-ST-0123456789ab", "testlogs", "b", "t", "test.xml"]
            ),
            want_path("/out/k8-fastbuild/testlogs", &["c", "t", "test.xml"]),
            want_path("/out", &["k8-fastbuild", "testlogs", "d", "t", "test.xml"]),
        ],
        "each result reads its own configuration's testlogs, and an unknown one falls back"
    );
}

#[test]
fn bytestream_configuration_mnemonic_keeps_the_run_layout() {
    let locations = configuration_locations();
    let mut stream = vec![configuration_event("cfgST", "k8-fastbuild-ST-x")];
    for run in 1..=5 {
        stream.push(configured_result("//a:t", "cfgST", run, &bytestream_xml()));
    }
    let got = outputs(bep(&stream.join("\n")), || Some(locations.clone())).expect("runs");
    assert_eq!(got.len(), 5);
    for (index, file) in got.iter().enumerate() {
        let run_dir = format!("run_{}_of_5", index + 1);
        assert_eq!(
            file.exec_path,
            want_path(
                "/out",
                &[
                    "k8-fastbuild-ST-x",
                    "testlogs",
                    "a",
                    "t",
                    &run_dir,
                    "test.xml"
                ]
            )
        );
    }
}

#[test]
fn bytestream_path_prefix_wins_over_the_configuration_mnemonic() {
    let locations = configuration_locations();
    let output = serde_json::json!({
        "name": "test.xml",
        "uri": "bytestream://remote.buildbuddy.io/blobs/abc/25",
        "pathPrefix": ["bazel-out", "k8-fastbuild-ST-y", "testlogs"],
    });
    let stream = [
        configuration_event("cfgST", "k8-fastbuild-ST-x"),
        configured_result("//a:t", "cfgST", 1, &output),
    ]
    .join("\n");
    let got = outputs(bep(&stream), || Some(locations.clone())).expect("prefix");
    assert_eq!(
        got[0].exec_path,
        want_path(
            "/out/execroot",
            &[
                "bazel-out",
                "k8-fastbuild-ST-y",
                "testlogs",
                "a",
                "t",
                "test.xml"
            ]
        )
    );
}

fn prefixed_xml(prefix: &[&str]) -> Value {
    serde_json::json!({
        "name": "test.xml",
        "uri": "bytestream://remote.buildbuddy.io/blobs/abc/25",
        "pathPrefix": prefix,
    })
}

#[test]
fn bytestream_path_prefix_keeps_the_shard_layout() {
    let locations = configuration_locations();
    let prefix = ["bazel-out", "k8-fastbuild-ST-y", "testlogs"];
    let stream = [
        test_summary("//a:t", Some(2)),
        configured_result("//a:t", "cfgST", 1, &prefixed_xml(&prefix)),
    ]
    .join("\n");
    let got = outputs(bep(&stream), || Some(locations.clone())).expect("shards");
    assert_eq!(
        got[0].exec_path,
        want_path(
            "/out/execroot",
            &[
                "bazel-out",
                "k8-fastbuild-ST-y",
                "testlogs",
                "a",
                "t",
                "shard_1_of_2",
                "test.xml"
            ]
        )
    );
}

#[test]
fn bytestream_path_prefix_keeps_the_external_repository_layout() {
    let locations = configuration_locations();
    let prefix = ["bazel-out", "k8-fastbuild", "testlogs"];
    let stream = configured_result("@@repo//p:t", "cfgTop", 1, &prefixed_xml(&prefix));
    let got = outputs(bep(&stream), || Some(locations.clone())).expect("external");
    assert_eq!(
        got[0].exec_path,
        want_path(
            "/out/execroot",
            &[
                "bazel-out",
                "k8-fastbuild",
                "testlogs",
                "external",
                "repo",
                "p",
                "t",
                "test.xml"
            ]
        )
    );
}

#[test]
fn bytestream_path_prefix_naming_the_repository_skips_the_external_segments() {
    let locations = configuration_locations();
    let prefix = ["bazel-out", "k8-fastbuild", "testlogs", "repo"];
    let stream = configured_result("@@repo//p:t", "cfgTop", 1, &prefixed_xml(&prefix));
    let got = outputs(bep(&stream), || Some(locations.clone())).expect("sibling");
    assert_eq!(
        got[0].exec_path,
        want_path(
            "/out/execroot",
            &[
                "bazel-out",
                "k8-fastbuild",
                "testlogs",
                "repo",
                "p",
                "t",
                "test.xml"
            ]
        )
    );
}

#[test]
fn bytestream_path_prefix_with_a_parent_segment_falls_back_to_the_configuration() {
    let locations = configuration_locations();
    let prefix = ["bazel-out", "..", "testlogs"];
    let stream = [
        configuration_event("cfgST", "k8-fastbuild-ST-x"),
        configured_result("//a:t", "cfgST", 1, &prefixed_xml(&prefix)),
    ]
    .join("\n");
    let got = outputs(bep(&stream), || Some(locations.clone())).expect("fallback");
    assert_eq!(
        got[0].exec_path,
        want_path(
            "/out",
            &["k8-fastbuild-ST-x", "testlogs", "a", "t", "test.xml"]
        )
    );
}

#[test]
fn outputs_skip_the_roots_lookup_for_file_uris() {
    let calls = Cell::new(0u32);
    let stream = [test_result(
        "//a:t",
        &[("test.xml", out_uri("testlogs/a/t/test.xml").as_str())],
    )]
    .join("\n");
    let got = outputs(bep(&stream), || {
        // LCOV_EXCL_START - reason: must never run for file URIs, issue: 8104
        calls.set(calls.get() + 1);
        None
    })
    // LCOV_EXCL_STOP - reason: end never-run closure, issue: 8104
    .expect("file outputs");
    assert_eq!(got.len(), 1);
    assert_eq!(calls.get(), 0);
}

#[test]
fn bytestream_test_outputs_look_up_roots_once() {
    use std::path::Path;
    let calls = Cell::new(0u32);
    let uri = "bytestream://remote.buildbuddy.io/blobs/abc/10";
    let stream = [
        test_result_with_identity("//a:t", 1, 1, 1, &[("test.xml", uri)]),
        test_result_with_identity("//a:t", 1, 2, 1, &[("test.xml", uri)]),
    ]
    .join("\n");
    let got = outputs(bep(&stream), || {
        calls.set(calls.get() + 1);
        Some(OutputLocations::new(Path::new("/ws")))
    })
    .expect("bytestream outputs");
    assert_eq!(got.len(), 2);
    assert_eq!(calls.get(), 1);
}

#[test]
fn bytestream_test_outputs_without_roots_name_label_and_identity() {
    let stream = [test_result_with_identity(
        "//a:t",
        2,
        3,
        1,
        &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/abc/10")],
    )]
    .join("\n");
    let err = outputs(bep(&stream), || None).expect_err("no roots must fail");
    let message = err.to_string();
    assert!(message.contains("//a:t"), "{message}");
    assert!(message.contains("run 2"), "{message}");
    assert!(message.contains("shard 3"), "{message}");
    assert!(message.contains("attempt 1"), "{message}");
    assert!(message.contains("test.xml"), "{message}");
}

#[test]
fn shard_counts_shape_paths_even_when_one_shard_reports() {
    use std::path::Path;
    let mut locations = OutputLocations::new(Path::new("/ws"));
    locations.apply_bazel_info(b"bazel-testlogs: /out/testlogs\n");
    let stream = [
        test_summary("//a:t", Some(3)),
        test_result_with_identity(
            "//a:t",
            1,
            2,
            1,
            &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/abc/10")],
        ),
    ]
    .join("\n");
    let summary_got = outputs(bep(&stream), || Some(locations.clone())).expect("summary");
    assert_eq!(
        summary_got[0].exec_path,
        want_path("/out/testlogs", &["a", "t", "shard_2_of_3", "test.xml"]),
        "testSummary.shardCount supplies the shard total"
    );
    let run_stream = [
        test_result_with_identity(
            "//a:t",
            1,
            1,
            1,
            &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/abc/10")],
        ),
        test_result_with_identity(
            "//a:t",
            3,
            1,
            1,
            &[("test.xml", "bytestream://remote.buildbuddy.io/blobs/def/20")],
        ),
    ]
    .join("\n");
    let run_got = outputs(bep(&run_stream), || Some(locations.clone())).expect("runs");
    assert_eq!(
        run_got[1].exec_path,
        want_path("/out/testlogs", &["a", "t", "run_3_of_3", "test.xml"]),
        "the highest reported run is the run total"
    );
}
