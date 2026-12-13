use core::time::Duration;
use std::path::Path;
use std::process::Command;

use dx_process_core::capture::run_captured_with_input;
use serde_json::{Value, json};

use crate::StoreError;

pub(crate) fn helper_headers(
    helper: &Path,
    uri: &str,
    workspace: &Path,
    timeout: Duration,
) -> Result<Vec<(String, String)>, StoreError> {
    let failed = |reason: String| StoreError::Credentials {
        helper: helper.display().to_string(),
        reason,
    };
    let request = json!({ "uri": uri }).to_string();
    let mut command = Command::new(helper);
    let _command = command.arg("get").current_dir(workspace);
    let captured = run_captured_with_input(&mut command, Some(request.as_bytes()), timeout)
        .map_err(|error| failed(error.to_string()))?;
    if !captured.success() {
        return Err(failed(captured.code.map_or_else(
            || "stopped by a signal".to_owned(),
            |code| format!("exited with code {code}"),
        )));
    }
    let reply: Value = serde_json::from_slice(&captured.stdout)
        .map_err(|_error| failed("printed no JSON object".to_owned()))?;
    let Some(headers) = reply.get("headers") else {
        return Ok(Vec::new());
    };
    let Some(headers) = headers.as_object() else {
        return Err(failed("printed headers that are not an object".to_owned()));
    };
    let mut pairs = Vec::new();
    for (name, values) in headers {
        let Some(values) = values.as_array() else {
            return Err(failed(format!(
                "printed header {name} without a list of values"
            )));
        };
        for value in values {
            let Some(value) = value.as_str() else {
                return Err(failed(format!(
                    "printed a value of header {name} that is not a string"
                )));
            };
            pairs.push((name.clone(), value.to_owned()));
        }
    }
    Ok(pairs)
}
