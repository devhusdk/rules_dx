use super::common::{FileFinding, ParseError, as_text, code_name};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};
use quality_manifest::kubernetes_preflight::{Document, escape};

const TOOL: &str = "kubeconform";
const FILE_URL: &str = "file://";
const ADDITIONAL: &str = "additional properties '";

#[derive(Debug, Clone, Copy)]
pub struct KubeconformTarget<'input> {
    pub documents: &'input [Document],
    pub file: &'input str,
    pub reported: &'input str,
}

fn text<'input>(value: &'input serde_json::Value, key: &str) -> Result<&'input str, ParseError> {
    match value.get(key) {
        None | Some(&serde_json::Value::Null) => Ok(""),
        Some(raw) => raw
            .as_str()
            .ok_or_else(|| ParseError::shape(TOOL, format!("{key} is not a string"))),
    }
}

fn clean(message: &str, targets: &[KubeconformTarget<'_>]) -> String {
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some((before, tail)) = rest.split_once(FILE_URL) {
        out.push_str(before);
        let end = tail
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '\'' | '"' | '#' | ','))
            .unwrap_or(tail.len());
        let (url, after) = tail.split_at_checked(end).unwrap_or((tail, ""));
        out.push_str(url.rsplit(['/', '\\']).next().unwrap_or(url));
        rest = after;
    }
    out.push_str(rest);
    for target in targets {
        if !target.reported.is_empty() && target.reported != target.file {
            out = out.replace(target.reported, target.file);
        }
    }
    out.trim().to_owned()
}

fn document<'input>(
    target: &KubeconformTarget<'input>,
    resource: &serde_json::Value,
) -> Result<Option<&'input Document>, ParseError> {
    if let [ref only] = *target.documents {
        return Ok(Some(only));
    }
    let kind = text(resource, "kind")?;
    let name = text(resource, "name")?;
    let version = text(resource, "version")?;
    let same = |field: &Option<String>, wanted: &str| field.as_deref().unwrap_or("") == wanted;
    Ok(target
        .documents
        .iter()
        .find(|doc| {
            same(&doc.kind, kind) && same(&doc.name, name) && same(&doc.api_version, version)
        })
        .or_else(|| target.documents.iter().find(|doc| same(&doc.kind, kind))))
}

fn position(document: Option<&Document>, path: &str, message: &str) -> TextPosition {
    let Some(document) = document else {
        return TextPosition::FILE;
    };
    let named = message
        .strip_prefix(ADDITIONAL)
        .and_then(|rest| rest.split_once('\''))
        .map(|(key, _)| format!("{path}/{}", escape(key)));
    let (line, column) = match named.and_then(|pointer| document.pointers.get(&pointer).copied()) {
        Some(found) => found,
        None => document.locate(path),
    };
    TextPosition { column, line }
}

fn finding(file: &str, rule: &str, message: String, start: TextPosition) -> FileFinding {
    FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: rule.to_owned(),
            message,
            severity: ToolSeverity::Error,
            start,
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    }
}

fn resource_findings(
    resource: &serde_json::Value,
    targets: &[KubeconformTarget<'_>],
    findings: &mut Vec<FileFinding>,
) -> Result<bool, ParseError> {
    if !resource.is_object() {
        return Err(ParseError::shape(TOOL, "a resource is not an object"));
    }
    let reported = text(resource, "filename")?;
    let wanted = dx_path_core::posix(std::path::Path::new(reported));
    let target = targets
        .iter()
        .find(|target| dx_path_core::posix(std::path::Path::new(target.reported)) == wanted)
        .ok_or_else(|| ParseError::UnknownFile {
            path: reported.to_owned(),
            tool: TOOL,
        })?;
    let document = document(target, resource)?;
    let start = document.map_or(TextPosition::FILE, |doc| TextPosition {
        line: doc.line,
        column: doc.column,
    });
    let message = clean(text(resource, "msg")?, targets);
    match text(resource, "status")? {
        "statusValid" | "statusSkipped" | "statusEmpty" => Ok(false),
        "statusError" => {
            let shown = if message.is_empty() {
                "kubeconform could not validate the resource".to_owned()
            } else {
                message
            };
            findings.push(finding(target.file, "error", shown, start));
            Ok(true)
        }
        "statusInvalid" => {
            let errors = resource
                .get("validationErrors")
                .filter(|raw| !raw.is_null())
                .map_or_else(
                    || Ok(Vec::new()),
                    |present| {
                        present.as_array().cloned().ok_or_else(|| {
                            ParseError::shape(TOOL, "validationErrors is not an array")
                        })
                    },
                )?;
            if errors.is_empty() {
                let shown = if message.is_empty() {
                    "the resource does not match its schema".to_owned()
                } else {
                    message
                };
                findings.push(finding(target.file, "invalid", shown, start));
            }
            for error in &errors {
                let path = text(error, "path")?;
                let detail = clean(text(error, "msg")?, targets);
                if detail.is_empty() {
                    return Err(ParseError::shape(TOOL, "validation error without msg"));
                }
                let at = position(document, path, &detail);
                let located = if path.is_empty() {
                    detail
                } else {
                    format!("{path}: {detail}")
                };
                findings.push(finding(target.file, "invalid", located, at));
            }
            Ok(true)
        }
        other => Err(ParseError::shape(TOOL, format!("unknown status {other:?}"))),
    }
}

#[inline]
pub fn parse_kubeconform(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    targets: &[KubeconformTarget<'_>],
) -> Result<Vec<FileFinding>, ParseError> {
    let stderr_text = String::from_utf8_lossy(stderr);
    let stderr_trimmed = stderr_text.trim();
    if !matches!(code, Some(0i32 | 1i32)) {
        return Err(ParseError::shape(
            TOOL,
            format!("exit {}: {stderr_trimmed}", code_name(code)),
        ));
    }
    let report = as_text(TOOL, stdout)?.trim();
    if !report.is_empty() && !report.starts_with('{') {
        return Err(ParseError::Json {
            detail: format!(
                "stdout is not JSON: {:?}",
                report.chars().take(80).collect::<String>()
            ),
            tool: TOOL,
        });
    }
    let mut findings = Vec::new();
    let mut failing = false;
    for value in serde_json::Deserializer::from_str(report).into_iter::<serde_json::Value>() {
        let parsed = value.map_err(|err| ParseError::Json {
            detail: err.to_string(),
            tool: TOOL,
        })?;
        match parsed.get("resources") {
            None => failing |= resource_findings(&parsed, targets, &mut findings)?,
            Some(listed) if listed.is_null() => {}
            Some(listed) => {
                let resources = listed
                    .as_array()
                    .ok_or_else(|| ParseError::shape(TOOL, "resources is not an array"))?;
                for resource in resources {
                    failing |= resource_findings(resource, targets, &mut findings)?;
                }
            }
        }
    }
    match (code, failing) {
        (Some(1), false) => Err(ParseError::shape(
            TOOL,
            format!("exit 1 without a failing resource: {stderr_trimmed}"),
        )),
        (Some(0), true) => Err(ParseError::shape(TOOL, "exit 0 with failing resources")),
        _ => Ok(findings),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quality_manifest::kubernetes_preflight::check_file;

    const MANIFEST: &str = "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: \"2\"\n  template:\n    spec:\n      extra: 1\n";

    const INVALID: &str = r#"{
  "resources": [
    {
      "filename": "/s/dx-kubeconform/docs/0.yaml",
      "kind": "Deployment",
      "name": "web",
      "version": "apps/v1",
      "status": "statusInvalid",
      "msg": "problem validating schema. Check JSON formatting: jsonschema: '/spec/replicas' does not validate with file:///s/k.kubeconform/core/deployment-apps-v1.json#/properties/spec/properties/replicas/type: expected integer, but got string",
      "validationErrors": [
        {"path": "/spec/replicas", "msg": "expected integer, but got string"},
        {"path": "/spec/template/spec", "msg": "additional properties 'extra' not allowed"},
        {"path": "/spec/nothing/here", "msg": "missing properties 'x'"},
        {"path": "", "msg": "missing properties 'status'"}
      ]
    }
  ]
}"#;

    fn docs() -> Vec<Document> {
        check_file("m.yaml", MANIFEST.as_bytes()).documents
    }

    fn target(documents: &[Document]) -> Vec<KubeconformTarget<'_>> {
        vec![KubeconformTarget {
            documents,
            file: "/s/k8s/m.yaml",
            reported: "/s/dx-kubeconform/docs/0.yaml",
        }]
    }

    #[test]
    fn kubeconform_clean_run_is_clean() {
        let documents = docs();
        for stdout in ["", "{\n  \"resources\": []\n}", "{\"resources\":null}"] {
            let actual = parse_kubeconform(stdout.as_bytes(), b"", Some(0i32), &target(&documents))
                .expect("parsed");
            assert!(actual.is_empty(), "{actual:?}");
        }
        let valid = r#"{"filename":"/s/dx-kubeconform/docs/0.yaml","kind":"Deployment","name":"web","version":"apps/v1","status":"statusValid","msg":""}"#;
        let actual = parse_kubeconform(valid.as_bytes(), b"", Some(0i32), &target(&documents))
            .expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn kubeconform_invalid_resources_land_on_their_lines() {
        let documents = docs();
        let findings = parse_kubeconform(INVALID.as_bytes(), b"", Some(1i32), &target(&documents))
            .expect("parsed");
        assert_eq!(findings.len(), 4);
        assert!(findings.iter().all(|entry| entry.file == "/s/k8s/m.yaml"));
        assert!(
            findings
                .iter()
                .all(|entry| entry.finding.rule_id == "invalid")
        );
        let lines: Vec<u64> = findings
            .iter()
            .map(|entry| entry.finding.start.line)
            .collect();
        assert_eq!(lines, vec![6, 9, 5, 1]);
        assert_eq!(
            findings[0].finding.message,
            "/spec/replicas: expected integer, but got string"
        );
        assert_eq!(findings[1].finding.start.column, 7);
    }

    #[test]
    fn kubeconform_errors_sit_at_the_document_start_without_scratch_paths() {
        let documents = docs();
        let error = r#"{"filename":"/s/dx-kubeconform/docs/0.yaml","kind":"Deployment","name":"web","version":"apps/v1","status":"statusError","msg":"could not find schema for Deployment at file:///s/k.kubeconform/core/deployment-apps-v1.json in /s/dx-kubeconform/docs/0.yaml"}"#;
        let findings = parse_kubeconform(error.as_bytes(), b"", Some(1i32), &target(&documents))
            .expect("parsed");
        assert_eq!(findings.len(), 1);
        let finding = &findings[0].finding;
        assert_eq!(finding.rule_id, "error");
        assert_eq!(finding.start, TextPosition { line: 1, column: 1 });
        assert_eq!(
            finding.message,
            "could not find schema for Deployment at deployment-apps-v1.json in /s/k8s/m.yaml"
        );
        assert!(!finding.message.contains("file://"));
    }

    #[test]
    fn kubeconform_picks_the_document_by_identity() {
        let document = |version: &str, kind: &str, name: &str| {
            format!("apiVersion: {version}\nkind: {kind}\nmetadata:\n  name: {name}\n")
        };
        let text = [
            document("v1", "Pod", "a"),
            document("v1", "Service", "a"),
            document("v1", "Service", "b"),
            document("v2", "Service", "b"),
        ]
        .join("---\n");
        let documents = check_file("m.yaml", text.as_bytes()).documents;
        let targets = [KubeconformTarget {
            documents: &documents,
            file: "k8s/m.yaml",
            reported: "k8s/m.yaml",
        }];
        for (version, kind, name, line) in [
            ("v1", "Pod", "a", 1),
            ("v1", "Service", "a", 6),
            ("v1", "Service", "b", 11),
            ("v2", "Service", "b", 16),
            ("v1", "Service", "generated", 6),
        ] {
            let out = serde_json::json!({
                "filename": "k8s/m.yaml",
                "kind": kind,
                "msg": "",
                "name": name,
                "status": "statusInvalid",
                "version": version,
            })
            .to_string();
            let findings =
                parse_kubeconform(out.as_bytes(), b"", Some(1i32), &targets).expect("parsed");
            let shown: Vec<_> = findings
                .iter()
                .map(|found| (found.finding.start.line, found.finding.message.as_str()))
                .collect();
            assert_eq!(
                shown,
                [(line, "the resource does not match its schema")],
                "{version} {kind} {name}"
            );
        }
    }

    #[test]
    fn kubeconform_execution_errors_are_never_clean() {
        let documents = docs();
        let targets = target(&documents);
        assert!(
            parse_kubeconform(b"", b"failed to read schema", Some(1i32), &targets)
                .err()
                .is_some()
        );
        assert!(
            parse_kubeconform(b"{\"resources\":[", b"", Some(1i32), &targets)
                .err()
                .is_some()
        );
        assert!(
            parse_kubeconform(b"oops", b"", Some(0i32), &targets)
                .err()
                .is_some()
        );
        assert!(
            parse_kubeconform(INVALID.as_bytes(), b"", Some(0i32), &targets)
                .err()
                .is_some()
        );
        assert!(
            parse_kubeconform(INVALID.as_bytes(), b"", Some(2i32), &targets)
                .err()
                .is_some()
        );
        assert!(
            parse_kubeconform(INVALID.as_bytes(), b"", None, &targets)
                .err()
                .is_some()
        );
        let unknown = INVALID.replace("docs/0.yaml", "docs/9.yaml");
        let err =
            parse_kubeconform(unknown.as_bytes(), b"", Some(1i32), &targets).expect_err("unknown");
        assert!(matches!(err, ParseError::UnknownFile { .. }), "{err}");
        let status = INVALID.replace("statusInvalid", "statusWeird");
        assert!(
            parse_kubeconform(status.as_bytes(), b"", Some(1i32), &targets)
                .err()
                .is_some()
        );
    }
}
