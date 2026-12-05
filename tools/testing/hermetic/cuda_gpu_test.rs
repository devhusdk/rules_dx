//! Reads and judges the GPU facts line that the CUDA test prints.

use dx_testing::serde_json::Value;

fn parse_facts(log: &str) -> Result<Value, String> {
    let line = log
        .lines()
        .find_map(|line| line.trim().strip_prefix("dx-gpu-facts: "))
        .ok_or_else(|| "no dx-gpu-facts line in the test log".to_owned())?;
    serde_json::from_str(line).map_err(|error| format!("facts are not JSON: {error}"))
}

fn verdict(facts: &Value) -> Result<(), String> {
    if facts["schema"] != "dx.cuda.gpu_facts.v1" {
        return Err(format!("unexpected facts schema: {facts}"));
    }
    if facts["status"] != "pass" {
        return Err(format!("the GPU test did not pass: {facts}"));
    }
    if facts["device"].is_null() {
        return Err(format!("facts name no device: {facts}"));
    }
    let checks: &[Value] = facts["checks"].as_array().map_or(&[], Vec::as_slice);
    if checks.is_empty() || checks.iter().any(|check| check["ok"] != true) {
        return Err(format!("facts hold a failed or missing check: {facts}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_testing::serde_json::json;

    fn line(facts: &Value) -> String {
        format!("noise\ndx-gpu-facts: {facts}\n")
    }

    fn passing() -> Value {
        json!({
            "schema": "dx.cuda.gpu_facts.v1",
            "status": "pass",
            "device": {"name": "gpu"},
            "checks": [{"name": "vector_add", "ok": true}],
        })
    }

    #[test]
    fn facts_are_read_from_the_log_line() {
        assert_eq!(parse_facts(&line(&passing())), Ok(passing()));
    }

    #[test]
    fn a_log_without_facts_or_with_bad_json_is_rejected() {
        assert_eq!(
            parse_facts("nothing"),
            Err("no dx-gpu-facts line in the test log".to_owned())
        );
        assert!(
            parse_facts("dx-gpu-facts: {")
                .unwrap_err()
                .starts_with("facts are not JSON"),
            "bad JSON is named as such"
        );
    }

    #[test]
    fn only_a_passing_run_on_a_device_is_accepted() {
        assert_eq!(verdict(&passing()), Ok(()));
        let mut unavailable = passing();
        unavailable["status"] = json!("unavailable");
        assert_ne!(verdict(&unavailable), Ok(()));
        let mut no_device = passing();
        no_device["device"] = Value::Null;
        assert_ne!(verdict(&no_device), Ok(()));
        let mut no_checks = passing();
        no_checks["checks"] = json!([]);
        assert_ne!(verdict(&no_checks), Ok(()));
        let mut failed_check = passing();
        failed_check["checks"][0]["ok"] = json!(false);
        assert_ne!(verdict(&failed_check), Ok(()));
        let mut other_schema = passing();
        other_schema["schema"] = json!("other");
        assert_ne!(verdict(&other_schema), Ok(()));
    }
}
