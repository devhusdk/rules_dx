#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    fn workflow() -> Value {
        ci_workflow::document(".github/workflows/evidence.yml").unwrap()
    }

    fn run_text(workflow: &Value, job: &str) -> String {
        workflow["jobs"][job]["steps"]
            .as_array()
            .unwrap_or_else(|| panic!("job {job} has steps"))
            .iter()
            .filter_map(|step| step["run"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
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
            json!({"statuses": "write"})
        );
        assert_eq!(
            workflow["jobs"]["finish"]["permissions"],
            json!({"actions": "read", "statuses": "write"})
        );
        assert_eq!(
            workflow["jobs"]["evidence"]["permissions"],
            json!({"contents": "write"})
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
    fn statuses_use_the_commit_context_and_run_url() {
        let workflow = workflow();
        for job in ["pending", "finish"] {
            let text = run_text(&workflow, job);
            assert!(
                text.contains("context=evidence/$platform/$task/$scope$DX_STATUS_SUFFIX\""),
                "{job}"
            );
            assert!(text.contains("statuses/$GITHUB_SHA"), "{job}");
            assert!(text.contains("actions/runs/$GITHUB_RUN_ID"), "{job}");
            assert!(!text.contains("${{"), "{job} puts an expression in run");
            assert!(text.contains("set -o pipefail"), "{job}");
            assert!(!text.contains("|| true"), "{job} swallows a failed post");
        }
    }

    #[test]
    fn the_matrix_job_name_matches_what_finish_reads() {
        let workflow = workflow();
        assert_eq!(
            workflow["jobs"]["evidence"]["name"],
            "evidence (${{ matrix.platform }})"
        );
        assert!(run_text(&workflow, "finish").contains(r#""evidence ($platform)""#));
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
    fn git_bash_keeps_a_double_slash_scope() {
        let workflow = workflow();
        let excluded = workflow["env"]["MSYS2_ENV_CONV_EXCL"]
            .as_str()
            .expect("evidence.yml sets MSYS2_ENV_CONV_EXCL");
        assert!(
            excluded.split(';').any(|name| name == "DX_SCOPE"),
            "{excluded}"
        );
    }

    #[test]
    fn the_comment_dispatch_passes_a_fixed_length_concurrency_key() {
        let script = ci_workflow::scripts(".github/workflows/comment-command.yml", "evidence")
            .expect("comment-command.yml has an evidence job");
        let hash = r#"concurrency_key=$(printf '%s\n' "${args[@]}" | sha256sum | cut -c1-64)"#;
        assert!(script.contains(hash), "{script}");
        assert!(script.contains(r#"flags+=(-f "concurrency_key=$concurrency_key")"#));
    }

    #[test]
    fn the_comment_dispatch_splits_tokens_without_globbing() {
        let script = ci_workflow::scripts(".github/workflows/comment-command.yml", "evidence")
            .expect("comment-command.yml has an evidence job");
        let split = script
            .find("for token in ${line#/evidence}; do")
            .expect("the dispatch splits the comment line");
        let noglob = script.find("set -f\n").expect("globbing is off");
        let glob = script.find("set +f\n").expect("globbing is restored");
        assert!(noglob < split && split < glob, "{script}");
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
