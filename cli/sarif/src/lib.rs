extern crate alloc;

use alloc::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sarif {
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub runs: Vec<Run>,
    pub version: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invocations: Option<Vec<Invocation>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_uri_base_ids: Option<BTreeMap<String, ArtifactLocation>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results: Option<Vec<SarifResult>>,
    pub tool: Tool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub driver: ToolComponent,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolComponent {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules: Option<Vec<ReportingDescriptor>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportingDescriptor {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invocation {
    pub execution_successful: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_start_failure_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_configuration_notifications: Option<Vec<Notification>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_execution_notifications: Option<Vec<Notification>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    pub message: Message,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SarifResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixes: Option<Vec<Fix>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<ResultLevel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locations: Option<Vec<Location>>,
    pub message: Message,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial_fingerprints: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related_locations: Option<Vec<Location>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule_index: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suppressions: Option<Vec<Suppression>>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ResultLevel {
    Error,
    None,
    Note,
    Warning,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suppression {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physical_location: Option<PhysicalLocation>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalLocation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artifact_location: Option<ArtifactLocation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<Region>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactLocation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri_base_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_column: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_line: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_column: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_line: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fix {
    pub artifact_changes: Vec<ArtifactChange>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactChange {
    pub artifact_location: ArtifactLocation,
    pub replacements: Vec<Replacement>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replacement {
    pub deleted_region: Region,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inserted_content: Option<ArtifactContent>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactContent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY_FIELD: &str = concat!(
        r#"{"$schema":"https://json.schemastore.org/sarif-2.1.0.json","runs":[{"#,
        r#""columnKind":"utf16CodeUnits","#,
        r#""invocations":[{"executionSuccessful":false,"processStartFailureMessage":"no binary","#,
        r#""toolConfigurationNotifications":[{"level":"warning","message":{"text":"c"}}],"#,
        r#""toolExecutionNotifications":[{"level":"error","message":{"text":"e"}}]}],"#,
        r#""originalUriBaseIds":{"ROOT":{"uri":"file:///src/"}},"#,
        r#""results":[{"#,
        r#""fixes":[{"artifactChanges":[{"artifactLocation":{"uri":"a.py"},"#,
        r#""replacements":[{"deletedRegion":{"startLine":1},"insertedContent":{"text":"y"}}]}]}],"#,
        r#""level":"error","#,
        r#""locations":[{"physicalLocation":{"artifactLocation":{"uri":"a.py","uriBaseId":"ROOT"},"#,
        r#""region":{"endColumn":4,"endLine":3,"startColumn":2,"startLine":1}}}],"#,
        r#""message":{"text":"m"},"#,
        r#""partialFingerprints":{"dx/v1":"f"},"#,
        r#""relatedLocations":[{"id":0,"message":{"text":"r"},"#,
        r#""physicalLocation":{"artifactLocation":{"uri":"b.py"}}}],"#,
        r#""ruleId":"R","ruleIndex":0,"#,
        r#""suppressions":[{"kind":"inSource","status":"accepted"}]}],"#,
        r#""tool":{"driver":{"name":"t","rules":[{"id":"R"}]}}}],"version":"2.1.0"}"#,
    );

    fn with_result(result: &str) -> String {
        with_run(&format!(
            r#"{{"tool":{{"driver":{{"name":"t"}}}},"results":[{result}]}}"#
        ))
    }

    fn with_run(run: &str) -> String {
        format!(r#"{{"version":"2.1.0","runs":[{run}]}}"#)
    }

    #[test]
    fn a_log_with_every_field_is_written_as_it_was_read() {
        let log: Sarif = serde_json::from_str(EVERY_FIELD).expect("read");
        assert_eq!(serde_json::to_string(&log).expect("written"), EVERY_FIELD);
    }

    #[test]
    fn absent_fields_stay_absent() {
        for log in [
            r#"{"runs":[],"version":"2.1.0"}"#,
            r#"{"runs":[{"tool":{"driver":{"name":"t"}}}],"version":"2.1.0"}"#,
            r#"{"runs":[{"results":[{"message":{}}],"tool":{"driver":{"name":"t"}}}],"version":"2.1.0"}"#,
        ] {
            let read: Sarif = serde_json::from_str(log).expect("read");
            assert_eq!(serde_json::to_string(&read).expect("written"), log);
        }
    }

    #[test]
    fn every_result_level_is_read() {
        for (text, level) in [
            ("error", ResultLevel::Error),
            ("none", ResultLevel::None),
            ("note", ResultLevel::Note),
            ("warning", ResultLevel::Warning),
        ] {
            let log = with_result(&format!(r#"{{"level":"{text}","message":{{}}}}"#));
            let read: Sarif = serde_json::from_str(&log).expect("read");
            let results = read.runs[0].results.as_ref().expect("results");
            assert_eq!(results[0].level, Some(level));
        }
    }

    #[test]
    fn a_property_dx_does_not_use_is_skipped() {
        let log = with_run(
            r#"{"tool":{"driver":{"name":"t","version":"1"}},"artifacts":[],"results":[{"message":{"text":"m"},"properties":{"p":1}}]}"#,
        );
        let read: Sarif = serde_json::from_str(&log).expect("read");
        let results = read.runs[0].results.as_ref().expect("results");
        assert_eq!(results[0].message.text.as_deref(), Some("m"));
    }

    #[test]
    fn a_malformed_log_is_rejected() {
        for log in [
            String::new(),
            "[]".to_owned(),
            r#"{"version":"2.1.0","runs":["#.to_owned(),
            r#"{"version":"2.1.0"}"#.to_owned(),
            r#"{"runs":[]}"#.to_owned(),
            r#"{"version":2.1,"runs":[]}"#.to_owned(),
            r#"{"version":"2.1.0","runs":{}}"#.to_owned(),
            with_run("{}"),
            with_run(r#"{"tool":{}}"#),
            with_run(r#"{"tool":{"driver":{}}}"#),
            with_run(r#"{"tool":{"driver":{"name":"t","rules":[{}]}}}"#),
            with_run(r#"{"tool":{"driver":{"name":"t"}},"columnKind":1}"#),
            with_run(r#"{"tool":{"driver":{"name":"t"}},"invocations":[{}]}"#),
            with_run(
                r#"{"tool":{"driver":{"name":"t"}},"invocations":[{"executionSuccessful":true,"toolExecutionNotifications":[{"level":"error"}]}]}"#,
            ),
            with_run(r#"{"tool":{"driver":{"name":"t"}},"originalUriBaseIds":{"ROOT":"/src"}}"#),
            with_result("{}"),
            with_result(r#"{"message":"m"}"#),
            with_result(r#"{"message":{},"level":"fatal"}"#),
            with_result(r#"{"message":{},"ruleId":1}"#),
            with_result(r#"{"message":{},"ruleIndex":"0"}"#),
            with_result(r#"{"message":{},"suppressions":[{"status":"accepted"}]}"#),
            with_result(r#"{"message":{},"locations":{}}"#),
            with_result(
                r#"{"message":{},"locations":[{"physicalLocation":{"region":{"startLine":"1"}}}]}"#,
            ),
            with_result(
                r#"{"message":{},"locations":[{"physicalLocation":{"region":{"startLine":1.5}}}]}"#,
            ),
            with_result(
                r#"{"message":{},"locations":[{"physicalLocation":{"artifactLocation":{"uri":1}}}]}"#,
            ),
            with_result(r#"{"message":{},"fixes":[{}]}"#),
            with_result(r#"{"message":{},"fixes":[{"artifactChanges":[{"replacements":[]}]}]}"#),
            with_result(
                r#"{"message":{},"fixes":[{"artifactChanges":[{"artifactLocation":{},"replacements":[{}]}]}]}"#,
            ),
        ] {
            drop(serde_json::from_str::<Sarif>(&log).expect_err(&log));
        }
    }
}
