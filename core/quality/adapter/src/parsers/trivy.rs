use super::common::{ParseError, as_text, code_name};
use crate::ToolSeverity;
use serde_json::Value;

pub(super) fn text<'input>(
    tool: &'static str,
    value: &'input Value,
    key: &str,
) -> Result<&'input str, ParseError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| ParseError::shape(tool, format!("missing {key}")))
}

pub(super) fn severity(tool: &'static str, entry: &Value) -> Result<ToolSeverity, ParseError> {
    match text(tool, entry, "Severity")? {
        "CRITICAL" | "HIGH" => Ok(ToolSeverity::Error),
        "MEDIUM" => Ok(ToolSeverity::Warning),
        "LOW" | "UNKNOWN" => Ok(ToolSeverity::Info),
        other => Err(ParseError::shape(
            tool,
            format!("unknown severity {other:?}"),
        )),
    }
}

pub(super) fn entries<'input>(
    tool: &'static str,
    value: &'input Value,
    key: &str,
) -> Result<Option<&'input [Value]>, ParseError> {
    match value.get(key) {
        None | Some(&Value::Null) => Ok(None),
        Some(list) => list
            .as_array()
            .map(|entries| Some(entries.as_slice()))
            .ok_or_else(|| ParseError::shape(tool, format!("{key} is not an array"))),
    }
}

pub(super) fn report(
    tool: &'static str,
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
) -> Result<Value, ParseError> {
    if code != Some(0i32) {
        return Err(ParseError::shape(
            tool,
            format!(
                "exit {}: {}",
                code_name(code),
                String::from_utf8_lossy(stderr).trim()
            ),
        ));
    }
    serde_json::from_str(as_text(tool, stdout)?.trim()).map_err(|err| ParseError::Json {
        detail: err.to_string(),
        tool,
    })
}
