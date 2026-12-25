#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    fn workflow() -> Value {
        ci_workflow::document(".github/workflows/evidence.yml").unwrap()
    }

    fn keyed_group(group: &str) -> (&str, &str, Vec<&str>) {
        let expression = group
            .strip_prefix("evidence-${{ github.ref }}-${{ ")
            .and_then(|rest| rest.strip_suffix(" }}"))
            .unwrap_or_else(|| panic!("the group is keyed on the ref and one expression: {group}"));
        let (key, fallback) = expression
            .split_once(" || ")
            .unwrap_or_else(|| panic!("the key falls back to the raw inputs: {group}"));
        let (placeholders, raw) = fallback
            .strip_prefix("format('")
            .and_then(|rest| rest.strip_suffix(")"))
            .and_then(|call| call.split_once("', "))
            .unwrap_or_else(|| panic!("the fallback is one format call: {group}"));
        (key, placeholders, raw.split(", ").collect())
    }

    #[test]
    fn the_only_trigger_is_workflow_dispatch() {
        let workflow = workflow();
        let on = workflow
            .get("on")
            .and_then(Value::as_object)
            .expect("evidence.yml has an on map");
        assert_eq!(on.keys().collect::<Vec<_>>(), ["workflow_dispatch"]);
    }

    #[test]
    fn only_the_status_jobs_hold_statuses_write() {
        let workflow = workflow();
        assert_eq!(
            workflow["jobs"]["pending"]["permissions"],
            json!({"contents": "read", "statuses": "write"})
        );
        assert_eq!(
            workflow["jobs"]["finish"]["permissions"],
            json!({"contents": "read", "statuses": "write"})
        );
        assert_eq!(
            workflow["jobs"]["evidence"]["permissions"],
            json!({"contents": "read"})
        );
        assert_eq!(workflow["permissions"], json!({"contents": "read"}));
    }

    #[test]
    fn finish_always_runs_after_the_evidence_job() {
        let workflow = workflow();
        let finish = &workflow["jobs"]["finish"];
        assert_eq!(finish["needs"], json!(["pending", "evidence"]));
        let condition = finish["if"].as_str().expect("finish has an if");
        assert!(condition.contains("always()"), "{condition}");
        assert!(workflow["jobs"]["pending"].get("needs").is_none());
    }

    #[test]
    fn every_platform_hands_its_result_to_the_final_status() {
        let workflow = workflow();
        let evidence = &workflow["jobs"]["evidence"];
        let runners = evidence["runs-on"].as_str().expect("runs-on");
        let (map, _) = runners
            .strip_prefix("${{ fromJSON('")
            .and_then(|rest| rest.split_once("')"))
            .expect("runs-on maps each platform to a runner");
        let platforms: Value = serde_json::from_str(map).expect("the runner map is JSON");
        let platforms = platforms.as_object().expect("the runner map is an object");
        let expected: Map<String, Value> = platforms
            .keys()
            .map(|platform| {
                let output = format!("${{{{ steps.result.outputs.{platform} }}}}");
                (platform.clone(), Value::String(output))
            })
            .collect();
        assert_eq!(evidence["outputs"], Value::Object(expected));

        let last = evidence["steps"]
            .as_array()
            .and_then(|steps| steps.last())
            .expect("evidence has steps");
        assert_eq!(last["id"], "result");
        assert_eq!(last["if"], "${{ always() }}");
        assert_eq!(last["env"]["DX_RESULT"], "${{ job.status }}");

        let post = workflow["jobs"]["finish"]["steps"]
            .as_array()
            .and_then(|steps| steps.last())
            .expect("finish has steps");
        let mut handed: Vec<&str> = post["env"]["DX_RESULTS"]
            .as_str()
            .expect("the final status gets the results")
            .split(" ${{ ")
            .map(|part| part.trim_start_matches("${{ ").trim_end_matches(" }}"))
            .collect();
        handed.sort_unstable();
        let mut outputs: Vec<String> = platforms
            .keys()
            .map(|platform| format!("needs.evidence.outputs.{platform}"))
            .collect();
        outputs.sort_unstable();
        assert_eq!(handed, outputs);
    }

    #[test]
    fn a_set_concurrency_key_replaces_the_raw_inputs_in_the_group() {
        let workflow = workflow();
        let group = workflow["concurrency"]["group"]
            .as_str()
            .expect("evidence.yml has a concurrency group");
        let (key, placeholders, mut raw) = keyed_group(group);
        assert_eq!(key, "inputs.concurrency_key", "{group}");
        let numbered: Vec<String> = (0..raw.len()).map(|slot| format!("{{{slot}}}")).collect();
        assert_eq!(placeholders, numbered.join("-"), "{group}");
        raw.sort_unstable();
        let inputs = workflow["on"]["workflow_dispatch"]["inputs"]
            .as_object()
            .expect("evidence.yml has dispatch inputs");
        let mut every_other: Vec<String> = inputs
            .keys()
            .filter(|name| *name != "concurrency_key")
            .map(|name| format!("inputs.{name}"))
            .collect();
        every_other.sort_unstable();
        assert_eq!(
            raw, every_other,
            "without a key the group holds each other input once"
        );
        assert_eq!(
            workflow["on"]["workflow_dispatch"]["inputs"]["concurrency_key"]["default"],
            ""
        );
    }

    #[test]
    fn only_the_evidence_job_receives_secrets() {
        let workflow = workflow();
        assert!(
            workflow
                .get("env")
                .is_none_or(|env| !env.to_string().contains("secrets."))
        );
        for job in ["pending", "finish"] {
            let job_env = workflow["jobs"][job].get("env");
            assert!(
                job_env.is_none_or(|env| !env.to_string().contains("secrets.")),
                "{job} has secrets in env"
            );
            for step in workflow["jobs"][job]["steps"].as_array().expect("steps") {
                assert!(
                    step.get("env")
                        .is_none_or(|env| !env.to_string().contains("secrets.")),
                    "{job} step has secrets in env"
                );
            }
        }
        assert!(workflow["jobs"]["evidence"]["env"]["BUILDBUDDY_API_KEY"].is_string());
    }
}
