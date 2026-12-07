//! Checks that a pull request, a push to a branch and the merge queue run only the `check` job of `ci.yml` and the `docs` job of `docs.yml`.

#[cfg(test)]
mod tests {
    use serde_json::Value;

    const EXPECTED: [&str; 2] = [
        ".github/workflows/ci.yml:check",
        ".github/workflows/docs.yml:docs",
    ];

    fn runs_on_changes(triggers: &Value) -> bool {
        // A push of tags only is not a change to a branch.
        triggers.get("pull_request").is_some()
            || triggers.get("merge_group").is_some()
            || triggers
                .get("push")
                .is_some_and(|push| push.get("branches").is_some() || push.is_null())
    }

    #[test]
    fn changes_run_one_check_job_and_one_docs_job() {
        let mut found = Vec::new();
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            let triggers = ci_workflow::triggers(&path).expect("workflow has triggers");
            if !runs_on_changes(&triggers) {
                continue;
            }
            for (job, _) in ci_workflow::jobs_of(&document) {
                found.push(format!("{path}:{job}"));
            }
        }
        found.sort();
        assert_eq!(found, EXPECTED);
    }
}
