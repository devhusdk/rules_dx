#[cfg(test)]
mod tests {
    use input_validation::hosts;
    use serde_json::{Map, Value, json};

    fn workflow() -> Value {
        ci_workflow::document(".github/workflows/evidence.yml").unwrap()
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
        let expected: Map<String, Value> = hosts()
            .iter()
            .map(|&(platform, _)| {
                let output = format!("${{{{ steps.result.outputs.{platform} }}}}");
                (platform.to_owned(), Value::String(output))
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
        let mut outputs: Vec<String> = hosts()
            .iter()
            .map(|&(platform, _)| format!("needs.evidence.outputs.{platform}"))
            .collect();
        outputs.sort_unstable();
        assert_eq!(handed, outputs);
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
