use super::{encode_event, encode_stream};
use build_event_stream_proto::analysis_cache_service_metadata_status_proto::devtools_blaze_proto::TopLevelTargetsMatchStatus;
use build_event_stream_proto::build_event_stream::{
    BuildEvent, TestStatus, build_event, build_event_id,
};
use prost::Message as _;
use serde_json::json;

fn decode(frame: &[u8]) -> BuildEvent {
    BuildEvent::decode_length_delimited(frame).expect("frame")
}

#[test]
fn json_names_enums_and_well_known_types_encode() {
    let event = decode(
        &encode_event(&json!({
            "id": {"testResult": {"label": "//a:t", "run": 2i32, "configuration": {"id": "cfg"}}},
            "children": [{"buildFinished": {}}],
            "lastMessage": true,
            "testResult": {
                "status": "FLAKY",
                "testAttemptDuration": "1.5s",
                "testAttemptStart": "2024-05-01T10:00:00.25Z",
                "testActionOutput": [{"name": "test.xml", "uri": "file:///x", "pathPrefix": ["bazel-out"]}],
                "executionInfo": {"strategy": "linux-sandbox"},
            },
        }))
        .expect("encode"),
    );
    let Some(build_event_id::Id::TestResult(id)) = event.id.and_then(|id| id.id) else {
        panic!("test result id");
    };
    assert_eq!((id.label.as_str(), id.run), ("//a:t", 2i32));
    assert_eq!(
        id.configuration.map(|config| config.id).as_deref(),
        Some("cfg")
    );
    assert!(event.last_message);
    assert!(matches!(
        event.children.first().and_then(|child| child.id.as_ref()),
        Some(build_event_id::Id::BuildFinished(_))
    ));
    let Some(build_event::Payload::TestResult(result)) = event.payload else {
        panic!("test result payload");
    };
    assert_eq!(result.status(), TestStatus::Flaky);
    let duration = result.test_attempt_duration.expect("duration");
    assert_eq!((duration.seconds, duration.nanos), (1i64, 500_000_000i32));
    let start = result.test_attempt_start.expect("start");
    assert_eq!(
        (start.seconds, start.nanos),
        (1_714_557_600i64, 250_000_000i32)
    );
    assert_eq!(
        result
            .test_action_output
            .first()
            .map(|file| file.path_prefix.clone()),
        Some(vec!["bazel-out".to_owned()])
    );
}

#[test]
fn string_int64_and_maps_encode() {
    let event = decode(
        &encode_event(&json!({
            "id": {"configuration": {"id": "cfg"}},
            "configuration": {"mnemonic": "k8-fastbuild", "makeVariable": {"TARGET_CPU": "k8"}},
        }))
        .expect("encode"),
    );
    let Some(build_event::Payload::Configuration(configuration)) = event.payload else {
        panic!("configuration payload");
    };
    assert_eq!(
        configuration
            .make_variable
            .get("TARGET_CPU")
            .map(String::as_str),
        Some("k8")
    );
    let metrics_event = decode(
        &encode_event(&json!({
            "id": {"buildMetrics": {}},
            "buildMetrics": {"memoryMetrics": {"peakPostGcHeapSize": "123"}, "timingMetrics": {"wallTimeInMs": 7i32}},
        }))
        .expect("encode"),
    );
    let Some(build_event::Payload::BuildMetrics(metrics)) = metrics_event.payload else {
        panic!("metrics payload");
    };
    assert_eq!(
        metrics
            .memory_metrics
            .map(|memory| memory.peak_post_gc_heap_size),
        Some(123)
    );
    assert_eq!(
        metrics.timing_metrics.map(|timing| timing.wall_time_in_ms),
        Some(7)
    );
}

#[test]
fn enums_of_imported_packages_encode() {
    let event = decode(
        &encode_event(&json!({
            "id": {"buildMetrics": {}},
            "buildMetrics": {"remoteAnalysisCacheStatistics": {"metadataLookupResult": "MATCH_STATUS_NO_MATCH"}},
        }))
        .expect("encode"),
    );
    let Some(build_event::Payload::BuildMetrics(metrics)) = event.payload else {
        panic!("metrics payload");
    };
    assert_eq!(
        metrics
            .remote_analysis_cache_statistics
            .map(|statistics| statistics.metadata_lookup_result()),
        Some(TopLevelTargetsMatchStatus::MatchStatusNoMatch)
    );
}

#[test]
fn unknown_fields_and_values_are_errors() {
    let field = encode_event(&json!({"id": {"started": {}}, "nope": 1i32})).unwrap_err();
    assert!(field.contains("unknown field \"nope\""), "{field}");
    let value = encode_event(
        &json!({"id": {"testSummary": {}}, "testSummary": {"overallStatus": "GREEN"}}),
    )
    .unwrap_err();
    assert!(value.contains("GREEN"), "{value}");
}

#[test]
fn streams_frame_each_line() {
    let stream = encode_stream(
        "{\"id\": {\"started\": {}}}\n\n{\"id\": {\"buildFinished\": {}}, \"lastMessage\": true}\n",
    )
    .expect("stream");
    let mut rest = stream.as_slice();
    let first = BuildEvent::decode_length_delimited(&mut rest).expect("first");
    let last = BuildEvent::decode_length_delimited(&mut rest).expect("last");
    assert_eq!(rest, [0u8; 0]);
    assert!(!first.last_message && last.last_message);
    assert!(encode_stream("{").unwrap_err().starts_with("line 1:"));
}
