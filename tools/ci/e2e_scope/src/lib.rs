#![deny(clippy::indexing_slicing, clippy::string_slice)]

use serde_json::Value;

/// Decides from the `--output=json` events of `dx build --affected //:module_srcs` whether the e2e consumer
/// must run. The consumer reads rules_dx through `local_path_override`, so it needs a run when the changes
/// reach a file the module ships, select every target, or touch `e2e/`, which `.bazelignore` hides from Bazel.
pub fn needed(events: &str) -> Result<bool, String> {
    for line in events.lines().filter(|line| !line.trim().is_empty()) {
        let event: Value =
            serde_json::from_str(line).map_err(|error| format!("not a dx JSON event: {error}"))?;
        if event.get("event").and_then(Value::as_str) != Some("command_started") {
            continue;
        }
        let Some(affected) = event.get("affected") else {
            return Err("command_started has no affected plan; run dx with --affected".to_owned());
        };
        let list = |key: &str| {
            affected
                .get(key)
                .and_then(Value::as_array)
                .ok_or_else(|| format!("affected.{key} is not a list"))
        };
        let whole_repo = affected
            .get("whole_repo")
            .and_then(Value::as_bool)
            .ok_or("affected.whole_repo is not a boolean")?;
        let targets = list("targets")?;
        let e2e = list("changed_files")?
            .iter()
            .any(|file| file.as_str().is_some_and(|path| path.starts_with("e2e/")));
        return Ok(whole_repo || !targets.is_empty() || e2e);
    }
    Err("no command_started event".to_owned())
}
