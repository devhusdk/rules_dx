use std::path::Path;

use dx_sarif::{Invocation, Location, SarifResult};

use super::common::{FileFinding, ParseError};
use super::sarif::{read_sarif, sarif_findings};
use crate::ColumnEncoding;

const MISSING_CLASSES: &str = "Classes needed for analysis were missing: [";

const UNKNOWN_TYPE: &str = "<bottom>";

const GENERATED_COMPONENTS: [&str; 3] = ["bazel-out", "external", "jmh_generated"];

const OTHER_LANGUAGE_EXTENSIONS: [&str; 3] = ["groovy", "kt", "scala"];

fn file_name(path: &str) -> Option<&str> {
    Path::new(path).file_name()?.to_str()
}

fn package_relative(uri: &str, files: &[&str]) -> Option<String> {
    if uri.starts_with('/') || uri.contains(':') || uri.split('/').any(|part| part == "..") {
        return None;
    }
    let suffix = format!("/{uri}");
    let spelled = |file: &&str| file.replace('\\', "/");
    if files
        .iter()
        .any(|file| spelled(file) == uri || spelled(file).ends_with(&suffix))
    {
        return None;
    }
    let name = uri.rsplit('/').next()?;
    let mut hits = files.iter().filter(|file| file_name(file) == Some(name));
    let hit = hits.next()?;
    hits.next().is_none().then(|| (*hit).to_owned())
}

fn relocate(locations: Option<&mut Vec<Location>>, files: &[&str]) {
    for location in locations.into_iter().flatten() {
        let Some(artifact) = location
            .physical_location
            .as_mut()
            .and_then(|physical| physical.artifact_location.as_mut())
        else {
            continue;
        };
        if artifact.uri_base_id.is_some() {
            continue;
        }
        if let Some(file) = artifact
            .uri
            .as_deref()
            .and_then(|uri| package_relative(uri, files))
        {
            artifact.uri = Some(file);
        }
    }
}

fn outside_checked_source(result: &SarifResult, files: &[&str]) -> bool {
    let uris: Vec<&str> = result
        .locations
        .iter()
        .flatten()
        .filter_map(|location| {
            location
                .physical_location
                .as_ref()?
                .artifact_location
                .as_ref()?
                .uri
                .as_deref()
        })
        .collect();
    !uris.is_empty()
        && uris.iter().all(|uri| {
            let spelled = uri.replace('\\', "/");
            let generated = spelled
                .split('/')
                .any(|part| GENERATED_COMPONENTS.contains(&part));
            let other_language = Path::new(&spelled)
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| OTHER_LANGUAGE_EXTENSIONS.contains(&extension));
            let name = spelled.rsplit('/').next().unwrap_or(&spelled);
            (generated || other_language) && !files.iter().any(|file| file_name(file) == Some(name))
        })
}

fn known_missing(text: &str) -> Option<String> {
    let classes = text.strip_prefix(MISSING_CLASSES)?.strip_suffix(']')?;
    let known: Vec<&str> = classes
        .split(", ")
        .filter(|class| *class != UNKNOWN_TYPE)
        .collect();
    Some(if known.is_empty() {
        String::new()
    } else {
        format!("{MISSING_CLASSES}{}]", known.join(", "))
    })
}

fn drop_unknown_type(invocation: &mut Invocation) {
    let Some(notes) = invocation.tool_configuration_notifications.as_mut() else {
        return;
    };
    let before = notes.len();
    notes.retain_mut(|note| {
        let Some(known) = note.message.text.as_deref().and_then(known_missing) else {
            return true;
        };
        let keep = !known.is_empty();
        note.message.text = Some(known);
        keep
    });
    if notes.len() < before
        && notes.is_empty()
        && invocation
            .tool_execution_notifications
            .as_ref()
            .is_none_or(Vec::is_empty)
        && invocation.process_start_failure_message.is_none()
    {
        invocation.execution_successful = true;
    }
}

#[inline]
pub fn parse_spotbugs(
    stdout: &[u8],
    mut code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut log = read_sarif("spotbugs", stdout)?;
    for run in &mut log.runs {
        run.invocations
            .iter_mut()
            .flatten()
            .for_each(drop_unknown_type);
        for result in run.results.iter_mut().flatten() {
            relocate(result.locations.as_mut(), files);
            relocate(result.related_locations.as_mut(), files);
        }
        if let Some(results) = run.results.as_mut() {
            let before = results.len();
            results.retain(|result| !outside_checked_source(result, files));
            if before > 0 && results.is_empty() {
                code = Some(0i32);
            }
        }
    }
    sarif_findings("spotbugs", &log, code, files, ColumnEncoding::Utf16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Place;

    const SARIF: &str = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"SpotBugs"}},"results":[{"ruleId":"NP_NULL_ON_SOME_PATH","level":"warning","message":{"text":"Possible null pointer dereference."},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/Dirty.java"},"region":{"startLine":5,"startColumn":5,"endLine":5,"endColumn":9}}}]}]}]}"#;

    const PACKAGED: &str = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"SpotBugs"}},"results":[{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"dx/a/Dirty.java"},"region":{"startLine":5}}}]}]}]}"#;

    #[test]
    fn spotbugs_reports_sarif_ranges() {
        let findings =
            parse_spotbugs(SARIF.as_bytes(), Some(0i32), &["/s/Dirty.java"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].finding.rule_id, "NP_NULL_ON_SOME_PATH");
        let clean_json =
            r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"SpotBugs"}},"results":[]}]}"#;
        let clean =
            parse_spotbugs(clean_json.as_bytes(), Some(0i32), &["/s/Dirty.java"]).expect("clean");
        assert!(clean.is_empty(), "{clean:?}");
        let missing = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"SpotBugs"}},"results":[],"invocations":[{"executionSuccessful":false,"toolConfigurationNotifications":[{"level":"error","message":{"text":"Classes needed for analysis were missing: [example.Dependency]"}}]}]}]}"#;
        let err = parse_spotbugs(missing.as_bytes(), Some(0i32), &["/s/Dirty.java"])
            .expect_err("incomplete");
        assert!(err.to_string().contains("example.Dependency"), "{err}");
        assert!(
            parse_spotbugs(b"not json", Some(1i32), &["/s/Dirty.java"])
                .err()
                .is_some()
        );
    }

    fn missing_classes(classes: &str, execution: &str) -> String {
        SARIF.replace(
            r#""results":"#,
            &format!(
                r#""invocations":[{{"exitCode":2,"executionSuccessful":false,"toolConfigurationNotifications":[{{"level":"error","message":{{"text":"Classes needed for analysis were missing: [{classes}]"}}}}],"toolExecutionNotifications":[{execution}]}}],"results":"#
            ),
        )
    }

    #[test]
    fn the_type_that_spotbugs_does_not_know_is_no_missing_class() {
        let parse = |classes: &str, execution: &str| {
            parse_spotbugs(
                missing_classes(classes, execution).as_bytes(),
                Some(0i32),
                &["/s/Dirty.java"],
            )
        };
        let findings = parse("<bottom>", "").expect("complete");
        assert_eq!(findings.len(), 1);
        for (classes, execution, want) in [
            ("a.B, <bottom>, c.D", "", "missing: [a.B, c.D]"),
            (
                "<bottom>",
                r#"{"level":"error","message":{"text":"detector failed"}}"#,
                "detector failed",
            ),
            (
                "<bottom>",
                r#"{"level":"warning","message":{"text":"w"}}"#,
                "not successful",
            ),
        ] {
            let err = parse(classes, execution).expect_err(want).to_string();
            assert!(err.contains(want), "{err}");
        }
    }

    #[test]
    fn a_class_level_finding_without_a_region_is_on_the_whole_file() {
        let classwide = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"SpotBugs"}},"results":[{"ruleId":"SE_NO_SERIALVERSIONID","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/Dirty.java"}}}]}]}]}"#;
        let findings =
            parse_spotbugs(classwide.as_bytes(), Some(0i32), &["/s/Dirty.java"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "/s/Dirty.java");
        assert_eq!(findings[0].finding.place(), Place::File);
    }

    fn sarif_at(uri: &str) -> String {
        format!(
            r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"SpotBugs"}}}},"results":[{{"ruleId":"R","message":{{"text":"m"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"{uri}"}},"region":{{"startLine":5}}}}}}]}}]}}]}}"#
        )
    }

    #[test]
    fn a_finding_in_a_generated_output_directory_is_dropped() {
        for uri in [
            "bench/jmh_generated/Sum_jmhType_B1.java",
            "bazel-out/k8/bin/G.java",
        ] {
            let findings = parse_spotbugs(sarif_at(uri).as_bytes(), Some(0i32), &["/s/Dirty.java"])
                .expect("parsed");
            assert!(findings.is_empty(), "{uri}: {findings:?}");
        }
    }

    #[test]
    fn a_finding_in_a_class_of_another_language_in_the_same_jar_is_dropped() {
        for uri in [
            "bench/Encoder.kt",
            "bench/Spec.scala",
            "bench/Script.groovy",
        ] {
            let findings = parse_spotbugs(sarif_at(uri).as_bytes(), Some(1i32), &["/s/Dirty.java"])
                .expect("parsed");
            assert!(findings.is_empty(), "{uri}: {findings:?}");
        }
    }

    #[test]
    fn a_finding_in_any_other_unmatched_file_is_still_unknown() {
        let err = parse_spotbugs(
            sarif_at("bench/Other.java").as_bytes(),
            Some(0i32),
            &["/s/Dirty.java"],
        )
        .expect_err("unknown file");
        assert!(matches!(err, ParseError::UnknownFile { .. }), "{err}");
        let lookalike = parse_spotbugs(
            sarif_at("externals/Other.java").as_bytes(),
            Some(0i32),
            &["/s/Dirty.java"],
        )
        .expect_err("unknown file");
        assert!(
            matches!(lookalike, ParseError::UnknownFile { .. }),
            "{lookalike}"
        );
    }

    #[test]
    fn a_package_relative_uri_resolves_to_the_checked_file_outside_the_package_dir() {
        let findings = parse_spotbugs(PACKAGED.as_bytes(), Some(0i32), &["/s/tests/Dirty.java"])
            .expect("parsed");
        assert_eq!(findings[0].file, "/s/tests/Dirty.java");
        let packaged = parse_spotbugs(
            PACKAGED.as_bytes(),
            Some(0i32),
            &["/s/tests/Dirty.java", "/s/src/dx/a/Dirty.java"],
        )
        .expect("packaged");
        assert_eq!(packaged[0].file, "/s/src/dx/a/Dirty.java");
        let err = parse_spotbugs(
            PACKAGED.as_bytes(),
            Some(0i32),
            &["/s/one/Dirty.java", "/s/two/Dirty.java"],
        )
        .expect_err("ambiguous");
        assert!(matches!(err, ParseError::UnknownFile { .. }), "{err}");
    }
}
