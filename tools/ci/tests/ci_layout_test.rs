#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use ci_workflow::{Outcome, string_of, truthy};
    use serde_json::{Value, json};

    const CI: &str = ".github/workflows/ci.yml";
    const TESTED_MERGE: &str = ".github/workflows/tested-merge.yml";
    const PUBLISH: &str = ".github/workflows/publish-updates.yml";
    const ROUND: &str = ".github/workflows/tested-merge-round.yml";
    const OFF: &str = "tools/ci/ci_workflow/off.json";
    const EXPECTED: &[&str] = &[
        ".github/workflows/docs.yml:docs",
        ".github/workflows/prebuilt-pins.yml:attested",
    ];

    fn runs_on_changes(triggers: &Value) -> bool {
        triggers.get("pull_request").is_some()
            || triggers.get("pull_request_target").is_some()
            || triggers.get("merge_group").is_some()
            || triggers.get("push").is_some_and(pushes_branches)
    }

    fn pushes_branches(push: &Value) -> bool {
        let names = |keys: [&str; 2]| keys.iter().any(|key| push.get(key).is_some());
        names(["branches", "branches-ignore"]) || !names(["tags", "tags-ignore"])
    }

    fn triggers_of(yaml: &str) -> Value {
        ci_workflow::parse("in-memory triggers", yaml).expect("triggers parse")
    }

    #[test]
    fn changes_run_only_the_docs_and_the_check_of_the_prebuilt_pins() {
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

    #[test]
    fn push_and_target_triggers_count() {
        for yaml in [
            "push:",
            "push:\n  branches: [main]",
            "push:\n  paths: [docs/**]",
            "push:\n  branches: [main]\n  paths: [docs/**]",
            "push:\n  branches-ignore: [wip]",
            "pull_request_target:",
            "pull_request:",
            "merge_group:",
        ] {
            assert!(runs_on_changes(&triggers_of(yaml)), "{yaml} must count");
        }
    }

    #[test]
    fn other_triggers_do_not_count() {
        for yaml in [
            "push:\n  tags: ['v*']",
            "push:\n  tags-ignore: ['v*']",
            "schedule:\n  - cron: '0 0 * * *'",
            "workflow_dispatch:",
            "workflow_call:",
        ] {
            assert!(
                !runs_on_changes(&triggers_of(yaml)),
                "{yaml} must not count"
            );
        }
    }

    fn text_at<'job>(job: &'job Value, pointer: &str) -> &'job str {
        job.pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("job has no string at {pointer}"))
    }

    #[test]
    fn main_requires_the_aggregate_job_of_the_users_workflow() {
        let ruleset: Value =
            serde_json::from_str(&dx_testing::read(&dx_testing::env_file("DX_MAIN_RULESET")))
                .expect("the ruleset parses");
        let required: Vec<String> = ruleset
            .get("rules")
            .and_then(Value::as_array)
            .expect("rules")
            .iter()
            .filter_map(|rule| rule.pointer("/parameters/required_status_checks"))
            .flat_map(|checks| checks.as_array().expect("a list of checks"))
            .map(|check| text_at(check, "/context").to_owned())
            .collect();
        let dx = ci_workflow::job(CI, "dx").expect("dx job");
        let users = ci_workflow::called_workflow(&dx).expect("dx calls a workflow");
        let aggregate = ci_workflow::job(users, "dx-ci").expect("dx-ci job");
        assert_eq!(required, [format!("dx / {}", text_at(&aggregate, "/name"))]);
    }

    #[test]
    fn a_commit_counts_as_checked_by_the_aggregate_job_of_the_users_workflow() {
        let ruleset_check = format!("dx / {}", {
            let dx = ci_workflow::job(CI, "dx").expect("dx job");
            let users = ci_workflow::called_workflow(&dx).expect("dx calls a workflow");
            let aggregate = ci_workflow::job(users, "dx-ci").expect("dx-ci job");
            text_at(&aggregate, "/name").to_owned()
        });
        let asked: Vec<String> = ci_workflow::steps(CI, "changed")
            .expect("steps")
            .iter()
            .filter_map(|step| step.pointer("/env/DX_FULL_CHECK").and_then(Value::as_str))
            .map(ToOwned::to_owned)
            .collect();
        assert_eq!(asked, [ruleset_check]);
    }

    #[test]
    fn an_update_is_checked_on_every_host_the_users_workflow_can_start_on() {
        let started = ci_workflow::triggers(CI).expect("the triggers");
        let offered = started["workflow_dispatch"]["inputs"]["platform"]["options"].clone();
        let update = ci_workflow::job(ROUND, "check").expect("check job");
        let update_hosts = evaluate(text_at(&update, "/strategy/matrix/platform"), &[]);
        assert_eq!(update_hosts, offered);
    }

    #[test]
    fn the_commit_that_was_checked_is_the_commit_that_is_merged() {
        let context = [
            ("inputs.sha", "pushed"),
            ("needs.check.result", "failure"),
            ("needs.prepare.outputs.main", "base"),
            ("needs.prepare.outputs.sha", "tested"),
        ];
        let found = |job: &str, pointer: &str| -> Vec<Value> {
            ci_workflow::steps(ROUND, job)
                .expect("steps")
                .iter()
                .filter_map(|step| step.pointer(pointer).and_then(Value::as_str))
                .map(|text| evaluate(text, &context))
                .collect()
        };
        assert_eq!(found("prepare", "/env/EXPECTED"), ["pushed"]);
        assert_eq!(found("check", "/with/ref"), ["tested"]);
        assert_eq!(found("merge", "/with/ref"), Vec::<Value>::new());
        assert_eq!(found("merge", "/env/SHA"), ["tested"]);
        assert_eq!(found("merge", "/env/MAIN"), ["base"]);
        assert_eq!(found("merge", "/env/RESULT"), ["failure"]);
        let round = ci_workflow::workflow_call(ROUND).expect("the inputs and outputs");
        assert_eq!(
            evaluate(
                text_at(&round, "/outputs/sha/value"),
                &[("jobs.prepare.outputs.sha", "tested")]
            ),
            "tested"
        );
        let publish = ci_workflow::job(PUBLISH, "merge").expect("merge job");
        assert_eq!(
            evaluate(
                text_at(&publish, "/with/sha"),
                &[("matrix.update.sha", "pushed")]
            ),
            "pushed"
        );
    }

    fn uses_any(job: &Value, actions: &[&str]) -> bool {
        ci_workflow::steps_of(job).iter().any(|step| {
            step["uses"]
                .as_str()
                .is_some_and(|uses| actions.iter().any(|action| uses.starts_with(action)))
        })
    }

    fn names_app_secret(value: &Value) -> bool {
        match *value {
            Value::String(ref text) => text.contains("secrets.DX_UPDATE_APP_"),
            Value::Array(ref items) => items.iter().any(names_app_secret),
            Value::Object(ref fields) => fields.values().any(names_app_secret),
            Value::Null | Value::Bool(_) | Value::Number(_) => false,
        }
    }

    #[test]
    fn no_prebuilt_job_runs_code_of_the_branch_where_it_can_read_the_app_key() {
        const PATH: &str = ".github/workflows/prebuilt.yml";
        let document = ci_workflow::document(PATH).expect("workflow parses");
        assert!(!names_app_secret(&document["env"]));
        let mut on_branch = 0;
        let mut with_key = 0;
        for (job, body) in ci_workflow::jobs_of(&document) {
            let steps = ci_workflow::steps_of(body);
            let refs: Vec<&Value> = steps
                .iter()
                .map(|step| &step["with"])
                .filter(|with| with.get("ref").is_some())
                .collect();
            if refs.iter().any(|with| with.get("path").is_none()) {
                on_branch += 1;
                assert!(!names_app_secret(body), "{job} can read the App's key");
                assert!(body.get("environment").is_none(), "{job}");
            }
            if !names_app_secret(body) {
                continue;
            }
            with_key += 1;
            assert_eq!(body["environment"], "update-app", "{job}");
            for with in refs {
                let path = text_at(with, "/path");
                for step in steps {
                    let runs_there = ["/uses", "/working-directory"].iter().any(|key| {
                        step.pointer(key)
                            .and_then(Value::as_str)
                            .is_some_and(|at| at.trim_start_matches("./").starts_with(path))
                    });
                    assert!(!runs_there, "{job} runs code of the branch: {step}");
                }
            }
        }
        let landing = &document["jobs"]["landing"];
        assert!(!names_app_secret(landing), "landing runs merged code");
        assert!(landing.get("environment").is_none());
        assert_eq!(
            *granted(&document, landing),
            serde_json::json!({"contents": "read"})
        );
        assert!(on_branch > 0, "no job builds the branch");
        assert!(with_key > 0, "no job holds the App's key");
    }

    #[test]
    fn the_prebuilt_files_are_attested_before_they_are_public_by_a_job_that_runs_no_code() {
        const PATH: &str = ".github/workflows/prebuilt.yml";
        let document = ci_workflow::document(PATH).expect("workflow parses");
        let mut signers = Vec::new();
        for (job, body) in ci_workflow::jobs_of(&document) {
            if granted(&document, body)["id-token"] != "write" {
                continue;
            }
            for step in ci_workflow::steps_of(body) {
                let uses = text_at(step, "/uses");
                assert!(
                    ["actions/attest@", "actions/download-artifact@"]
                        .iter()
                        .any(|action| uses.starts_with(action)),
                    "{job}: {step}"
                );
            }
            signers.push(job);
        }
        assert_eq!(signers, ["attest"]);
        let needs = &document["jobs"]["publish"]["needs"];
        assert!(
            needs
                .as_array()
                .is_some_and(|needs| needs.contains(&Value::from("attest")))
        );
    }

    #[test]
    fn the_digests_that_are_attested_and_published_come_from_a_job_that_runs_the_code_of_main() {
        const PATH: &str = ".github/workflows/prebuilt.yml";
        for reader in ["attest", "publish"] {
            let job = ci_workflow::job(PATH, reader).expect("a job that reads the digests");
            let (signed, named): (Vec<&Value>, Vec<&Value>) = ci_workflow::steps_of(&job)
                .iter()
                .filter(|step| {
                    step["uses"]
                        .as_str()
                        .is_some_and(|uses| uses.starts_with("actions/download-artifact@"))
                })
                .map(|step| &step["with"])
                .partition(|with| with.get("artifact-ids").is_some());
            let [list] = signed[..] else {
                panic!("{reader} must download the one signed list by its ID: {signed:?}");
            };
            assert_eq!(
                list["artifact-ids"], "${{ needs.check.outputs.sums }}",
                "{reader}"
            );
            assert!(
                reader != "attest" || named.is_empty(),
                "{reader}: {named:?}"
            );
            let kept = Path::new(text_at(list, "/path"));
            for with in named {
                let path = Path::new(text_at(with, "/path"));
                assert!(
                    !kept.starts_with(path) && !path.starts_with(kept),
                    "{reader} can replace the signed list: {with}"
                );
            }
            assert!(
                job["needs"]
                    .as_array()
                    .is_some_and(|needs| needs.contains(&Value::from("check"))),
                "{reader}"
            );
        }
        let check = ci_workflow::job(PATH, "check").expect("check job");
        assert_eq!(
            check["outputs"]["sums"],
            "${{ steps.sums.outputs.artifact-id }}"
        );
        let steps = ci_workflow::steps_of(&check);
        let upload = steps
            .iter()
            .find(|step| step["id"] == "sums")
            .expect("the step that uploads the digests");
        assert!(text_at(upload, "/uses").starts_with("actions/upload-artifact@"));
        let checkouts: Vec<&Value> = steps
            .iter()
            .filter(|step| {
                step["uses"]
                    .as_str()
                    .is_some_and(|uses| uses.starts_with("actions/checkout@"))
            })
            .collect();
        assert_eq!(checkouts.len(), 1);
        assert!(checkouts[0]["with"].get("ref").is_none());
    }

    #[test]
    fn the_prebuilt_cleanup_holds_the_app_key_only_when_it_is_told_to_delete() {
        const PATH: &str = ".github/workflows/prebuilt-clean.yml";
        let triggers = ci_workflow::triggers(PATH).expect("workflow has triggers");
        assert_eq!(
            triggers["workflow_dispatch"]["inputs"]["delete"]["default"],
            false
        );
        let job = ci_workflow::job(PATH, "clean").expect("clean job");
        assert_eq!(job["environment"], "update-app");
        let keyed: Vec<&Value> = ci_workflow::steps_of(&job)
            .iter()
            .filter(|step| names_app_secret(step))
            .collect();
        assert_eq!(keyed.len(), 1);
        let publish =
            ci_workflow::job(".github/workflows/prebuilt.yml", "publish").expect("publish job");
        let publishing = text_at(&publish, "/concurrency/group");
        for (delete, deletes) in [("", false), ("true", true)] {
            let context = [("inputs.delete", delete), ("github.run_id", "1")];
            assert_eq!(
                truthy(&evaluate(text_at(keyed[0], "/if"), &context)),
                deletes
            );
            let group = interpolate(text_at(&job, "/concurrency/group"), &context);
            assert_ne!(group, publishing, "a cleanup can cancel a waiting publish");
        }
    }

    #[test]
    fn the_prebuilt_downloads_take_no_artifact_that_the_builds_do_not_name() {
        for (path, builder, readers) in [
            (
                ".github/workflows/prebuilt.yml",
                "build",
                &["gather", "check", "publish"][..],
            ),
            (
                ".github/workflows/prebuilt-rebuild.yml",
                "prebuilt",
                &["prebuilt-verify"],
            ),
        ] {
            let build = ci_workflow::job(path, builder).expect("a build job");
            let matrix = &build["strategy"]["matrix"];
            let every_tool = [("needs.preflight.outputs.platforms", "")];
            let platforms = evaluate(text_at(matrix, "/platform"), &every_tool);
            let named: Vec<&str> = ci_workflow::steps_of(&build)
                .iter()
                .filter_map(|step| step["with"]["name"].as_str())
                .collect();
            let mut uploaded = BTreeSet::new();
            for set in matrix["build"].as_array().expect("builds") {
                for platform in platforms.as_array().expect("platforms") {
                    let context = [
                        ("matrix.build", set.as_str().expect("a build")),
                        ("matrix.platform", platform.as_str().expect("a platform")),
                    ];
                    uploaded.extend(named.iter().map(|name| interpolate(name, &context)));
                }
            }
            assert!(!uploaded.is_empty(), "{path}");
            for reader in readers {
                let job = ci_workflow::job(path, reader).expect("a job that downloads");
                let downloaded: Vec<String> = ci_workflow::steps_of(&job)
                    .iter()
                    .filter_map(|step| step["with"]["pattern"].as_str())
                    .flat_map(|pattern| {
                        let (stem, listed) = pattern
                            .strip_suffix('}')
                            .and_then(|open| open.split_once('{'))
                            .expect("a pattern that lists its names");
                        listed
                            .split(',')
                            .map(move |platform| format!("{stem}{platform}"))
                    })
                    .collect();
                assert_eq!(downloaded.len(), uploaded.len(), "{path} {reader}");
                assert_eq!(
                    downloaded.into_iter().collect::<BTreeSet<_>>(),
                    uploaded,
                    "{path} {reader}"
                );
            }
        }
    }

    #[test]
    fn a_job_that_runs_an_update_holds_no_token_that_can_write() {
        let mut runners = Vec::new();
        let mut writers = Vec::new();
        for path in [
            ".github/workflows/dx-update.yml",
            ".github/workflows/lock-refresh.yml",
            PUBLISH,
            TESTED_MERGE,
            ROUND,
        ] {
            let document = ci_workflow::document(path).expect("workflow parses");
            for (job, body) in ci_workflow::jobs_of(&document) {
                let grants = granted(&document, body).as_object().expect("permissions");
                assert!(
                    grants.values().all(|grant| level(grant) < 2),
                    "{path} {job} can write with the token of the run"
                );
                let name = format!("{path} {job}");
                if uses_any(
                    body,
                    &[
                        "./.github/actions/setup-bazel",
                        "./.github/actions/setup-check",
                    ],
                ) {
                    runners.push(name);
                } else if body.get("uses").is_none() && names_app_secret(body) {
                    writers.push(name);
                }
                assert!(
                    !uses_any(body, &["./.github/actions/setup-"]) || !names_app_secret(body),
                    "{path} {job} runs an update and can read the App's key"
                );
            }
        }
        assert_eq!(
            runners,
            [
                ".github/workflows/dx-update.yml build",
                ".github/workflows/lock-refresh.yml build",
                ".github/workflows/tested-merge-round.yml check",
            ]
        );
        assert_eq!(
            writers,
            [
                ".github/workflows/publish-updates.yml publish",
                ".github/workflows/tested-merge-round.yml merge",
                ".github/workflows/tested-merge-round.yml prepare",
            ]
        );
    }

    fn reads_a_credential(value: &Value) -> bool {
        match *value {
            Value::String(ref text) => text.split("${{").skip(1).any(|rest| {
                let expression = rest.split("}}").next().unwrap_or(rest).to_lowercase();
                expression
                    .split(|symbol: char| {
                        !symbol.is_ascii_alphanumeric() && !matches!(symbol, '.' | '_' | '-')
                    })
                    .any(|word| {
                        matches!(word, "secrets" | "github" | "github.token")
                            || word.starts_with("secrets.")
                    })
            }),
            Value::Array(ref items) => items.iter().any(reads_a_credential),
            Value::Object(ref fields) => {
                fields.contains_key("secrets") || fields.values().any(reads_a_credential)
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => false,
        }
    }

    fn only_reads(grants: &Value) -> bool {
        match *grants {
            Value::Object(ref scopes) => scopes.values().all(|grant| level(grant) < 2),
            Value::String(_) => level(grants) < 2,
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) => false,
        }
    }

    fn is_safe_for_outside_code(document: &Value, name: &str) -> bool {
        let job = &document["jobs"][name];
        job.is_object()
            && only_reads(granted(document, job))
            && !reads_a_credential(job)
            && !reads_a_credential(&document["env"])
    }

    #[test]
    fn the_job_that_runs_outside_repositories_holds_no_secret_and_only_reads() {
        const RUN: &str = "jobs: {run: {steps: [{run: x}]}}\npermissions: {contents: read}";
        for (workflow, safe) in [
            (RUN, true),
            ("permissions: {}\njobs: {run: {}}", true),
            (
                "permissions: write-all\njobs: {run: {permissions: {contents: read}}}",
                true,
            ),
            (
                "permissions: read-all\njobs: {build: {env: {K: '${{ secrets.K }}'}}, run: {env: {R: '${{ matrix.repo }}', S: '${{ github.sha }}'}}}",
                true,
            ),
            ("permissions: {}\njobs: {other: {}}", false),
            ("jobs: {run: {}}", false),
            ("permissions: write-all\njobs: {run: {}}", false),
            (
                "permissions: {}\njobs: {run: {permissions: {contents: read, issues: write}}}",
                false,
            ),
            (
                "permissions: {}\nenv: {K: '${{ secrets.K }}'}\njobs: {run: {}}",
                false,
            ),
            (
                "permissions: {}\njobs: {run: {env: {K: \"${{ secrets['K'] }}\"}}}",
                false,
            ),
            (
                "permissions: {}\njobs: {run: {steps: [{run: 'x ${{ matrix.a }} ${{ Secrets.K }}'}]}}",
                false,
            ),
            (
                "permissions: {}\njobs: {run: {steps: [{with: {token: '${{ github.token }}'}}]}}",
                false,
            ),
            (
                "permissions: {}\njobs: {run: {steps: [{run: '${{ toJSON(github) }}'}]}}",
                false,
            ),
            (
                "permissions: {}\njobs: {run: {uses: ./w.yml, secrets: inherit}}",
                false,
            ),
        ] {
            let document = ci_workflow::parse("in-memory workflow", workflow).expect("parses");
            assert_eq!(
                is_safe_for_outside_code(&document, "run"),
                safe,
                "{workflow}"
            );
        }
        let document =
            ci_workflow::document(".github/workflows/outside-repos.yml").expect("workflow parses");
        assert!(is_safe_for_outside_code(&document, "run"));
    }

    #[test]
    fn tested_merges_run_one_at_a_time_and_end_after_the_last_round() {
        let document = ci_workflow::document(TESTED_MERGE).expect("workflow parses");
        let group = document["concurrency"]["group"].as_str().expect("a group");
        assert_eq!(
            interpolate(group, &[]),
            group,
            "one group for every pull request"
        );
        assert_eq!(document["concurrency"]["cancel-in-progress"], false);
        let rounds = ci_workflow::jobs_of(&document);
        let next = |done: Option<&str>| -> Vec<(&str, &Value)> {
            rounds
                .iter()
                .filter(|&&(_, round)| {
                    let needs = round["needs"].as_array().into_iter().flatten();
                    needs.map(Value::as_str).eq(done.map(Some))
                })
                .copied()
                .collect()
        };
        let mut done = None;
        let mut seen = 0;
        while let [(name, round)] = next(done)[..] {
            let pushed = done.map_or_else(
                || "inputs.sha".to_owned(),
                |before| format!("needs.{before}.outputs.sha"),
            );
            assert_eq!(
                evaluate(text_at(round, "/with/sha"), &[(&pushed, "pushed")]),
                "pushed",
                "{name}"
            );
            if let Some(before) = done {
                let output = format!("needs.{before}.outputs.main_moved");
                let runs = |moved| evaluate(text_at(round, "/if"), &[(&output, moved)]);
                assert_eq!(runs("true"), true, "{name}");
                assert_eq!(runs(""), false, "{name}");
            }
            seen += 1;
            assert_eq!(round["with"]["last"], seen == rounds.len(), "{name}");
            done = Some(name);
        }
        assert_eq!(seen, rounds.len(), "each round follows the one before");
    }

    fn interpolate(text: &str, context: &[(&str, &str)]) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find("${{") {
            out.push_str(&rest[..start]);
            let end = start + rest[start..].find("}}").expect("closed expression") + 2;
            out.push_str(&string_of(&evaluate(&rest[start..end], context)));
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }

    fn evaluate(expression: &str, context: &[(&str, &str)]) -> Value {
        assert!(
            expression.starts_with("${{"),
            "{expression} is not an expression"
        );
        let lookup = |name: &str| {
            let found = context.iter().find(|&&(known, _)| known == name);
            let &(_, value) = found.unwrap_or_else(|| panic!("{name} is not in the context"));
            Outcome::Known(Value::String(value.to_owned()))
        };
        match ci_workflow::evaluate(expression, &lookup) {
            Ok(Outcome::Known(value)) => value,
            other => panic!("{expression} has no known value: {other:?}"),
        }
    }

    #[test]
    fn expressions_evaluate_like_github_actions() {
        let context = [("matrix.platform", "linux_x86_64")];
        for (expression, wanted) in [
            (
                "${{ matrix.platform == 'LINUX_x86_64' && 'a' || 'b' }}",
                "a",
            ),
            (
                "${{ matrix.platform != 'linux_x86_64' && 'a' || 'b' }}",
                "b",
            ),
            ("${{ !(matrix.platform == 'x') && 'it''s' || 'b' }}", "it's"),
            ("${{ false || '' || 'c' }}", "c"),
            ("${{ fromJSON('[\"x\"]') && 'd' }}", "d"),
            (
                "${{ format('{0}-{1}', matrix.platform, 'e') }}",
                "linux_x86_64-e",
            ),
            (
                "${{ startsWith(matrix.platform, 'LINUX_') && 'f' || 'g' }}",
                "f",
            ),
            (
                "${{ startsWith(matrix.platform, 'x86_64') && 'f' || 'g' }}",
                "g",
            ),
        ] {
            assert_eq!(evaluate(expression, &context), wanted, "{expression}");
        }
        assert_eq!(
            interpolate("a-${{ matrix.platform }}-${{ 'b' }}", &context),
            "a-linux_x86_64-b"
        );
    }

    #[test]
    fn an_evidence_run_is_told_the_timeout_of_its_own_job() {
        let evidence =
            ci_workflow::job(".github/workflows/evidence.yml", "evidence").expect("evidence job");
        let told: Vec<&str> = ci_workflow::steps_of(&evidence)
            .iter()
            .filter_map(|step| step.pointer("/env/DX_JOB_TIMEOUT_MINUTES"))
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(told, [text_at(&evidence, "/timeout-minutes")]);
    }

    #[test]
    fn only_a_fork_pull_request_reads_the_cache_without_writing_it() {
        for path in [
            ".github/workflows/reusable-consumer.yml",
            ".github/workflows/reusable-docs.yml",
        ] {
            let document = ci_workflow::document(path).expect("workflow parses");
            let config = text_at(&document, "/env/BAZEL_CONFIG");
            let evaluated = |key: &str, event: &str, head: &str| {
                let context = [
                    ("secrets.BUILDBUDDY_API_KEY", key),
                    ("inputs.remote_cache", ""),
                    ("github.event_name", event),
                    ("github.event.pull_request.head.repo.full_name", head),
                    ("github.repository", "owner/repo"),
                ];
                string_of(&evaluate(config, &context))
            };
            let runs = [
                ("push", ""),
                ("pull_request", "owner/repo"),
                ("pull_request", "fork/repo"),
            ];
            assert_eq!(
                runs.map(|(event, head)| evaluated("key", event, head)),
                ["--config=ci", "--config=ci", "--config=ci --config=ci-pr"],
                "{path}: {config}"
            );
            assert_eq!(
                runs.map(|(event, head)| evaluated("", event, head)),
                ["", "", ""],
                "{path}: {config}"
            );
        }
    }

    const CONSUMER: &str = ".github/workflows/reusable-consumer.yml";

    const CONSUMER_HOSTS: [&str; 2] = ["linux_x86_64", "macos_arm64"];

    struct ConsumerRun {
        event: &'static str,
        reference: &'static str,
        number: &'static str,
        run_id: &'static str,
        invocation: &'static str,
    }

    struct ConsumerQueues {
        run: String,
        cancels: bool,
        jobs: BTreeMap<String, String>,
        superseded_passes: bool,
    }

    fn borrowed<'context>(
        context: &'context [(&'static str, String)],
    ) -> Vec<(&'static str, &'context str)> {
        context
            .iter()
            .map(|&(name, ref value)| (name, value.as_str()))
            .collect()
    }

    fn host_jobs(document: &Value) -> Vec<String> {
        let needs = document
            .pointer("/jobs/dx-ci/needs")
            .and_then(Value::as_array)
            .expect("dx-ci needs");
        needs
            .iter()
            .filter_map(Value::as_str)
            .filter(|job| {
                ["strategy/matrix/platform", "concurrency/group"]
                    .iter()
                    .all(|key| document.pointer(&format!("/jobs/{job}/{key}")).is_some())
            })
            .map(str::to_owned)
            .collect()
    }

    fn display_name(document: &Value, job: &str, host: &str) -> String {
        let name = document
            .pointer(&format!("/jobs/{job}/name"))
            .and_then(Value::as_str)
            .map_or_else(
                || format!("{job} (${{{{ matrix.platform }}}})"),
                str::to_owned,
            );
        interpolate(&name, &[("matrix.platform", host)])
    }

    fn consumer_queues(document: &Value, run: &ConsumerRun) -> ConsumerQueues {
        let mut context = vec![
            ("github.workflow", "ci".to_owned()),
            ("github.event_name", run.event.to_owned()),
            ("github.ref", run.reference.to_owned()),
            ("github.event.pull_request.number", run.number.to_owned()),
            ("github.event.repository.default_branch", "main".to_owned()),
            ("github.run_id", run.run_id.to_owned()),
            ("inputs.invocation_id", run.invocation.to_owned()),
        ];
        let pushed = string_of(&evaluate(
            text_at(document, "/jobs/validate/outputs/default_branch_push"),
            &borrowed(&context),
        ));
        context.push(("needs.validate.outputs.default_branch_push", pushed));
        let mut jobs = BTreeMap::new();
        for (job, body) in ci_workflow::jobs_of(document) {
            let Some(group) = body.pointer("/concurrency/group").and_then(Value::as_str) else {
                continue;
            };
            assert!(
                body.pointer("/concurrency/cancel-in-progress").is_none(),
                "{job} cancels a running job"
            );
            let hosts: &[&str] = if body.pointer("/strategy/matrix/platform").is_some() {
                &CONSUMER_HOSTS
            } else {
                &[""]
            };
            for &host in hosts {
                let mut leg = context.clone();
                leg.push(("matrix.platform", host.to_owned()));
                let _unused =
                    jobs.insert(format!("{job} {host}"), interpolate(group, &borrowed(&leg)));
            }
        }
        let aggregate = ci_workflow::steps_of(document.pointer("/jobs/dx-ci").expect("dx-ci job"))
            .iter()
            .find(|step| step.pointer("/env/DX_SUPERSEDED_PASSES").is_some())
            .expect("dx-ci passes the superseded rule to the helper");
        let superseded = interpolate(
            text_at(aggregate, "/env/DX_SUPERSEDED_PASSES"),
            &borrowed(&context),
        );
        ConsumerQueues {
            run: interpolate(text_at(document, "/concurrency/group"), &borrowed(&context)),
            cancels: truthy(&evaluate(
                text_at(document, "/concurrency/cancel-in-progress"),
                &borrowed(&context),
            )),
            jobs,
            superseded_passes: superseded == "true",
        }
    }

    fn aggregate_with_macos_checks(
        document: &Value,
        superseded_passes: bool,
        started: bool,
    ) -> Result<Vec<String>, Vec<String>> {
        let prefix = "dx / ";
        let mut jobs = vec![serde_json::json!({
            "name": format!("{prefix}{}", text_at(document, "/jobs/dx-ci/name")),
            "conclusion": null,
            "check_run_url": "https://api.github.com/repos/o/r/check-runs/9",
            "runner_name": "GitHub Actions 1",
            "steps": [{"name": "Set up job"}],
        })];
        let mut needs = serde_json::json!({"validate": {"result": "success"}});
        for job in host_jobs(document) {
            let mut result = "success";
            for host in CONSUMER_HOSTS {
                let superseded = job == "checks" && host == "macos_arm64";
                let ran = !superseded || started;
                if superseded {
                    result = "cancelled";
                }
                jobs.push(serde_json::json!({
                    "name": format!("{prefix}{}", display_name(document, &job, host)),
                    "conclusion": if superseded { "cancelled" } else { "success" },
                    "check_run_url": "https://api.github.com/repos/o/r/check-runs/1",
                    "runner_name": if ran { Value::from("GitHub Actions 2") } else { Value::Null },
                    "steps": if ran { serde_json::json!([{"name": "Set up job"}]) } else { serde_json::json!([]) },
                }));
            }
            needs[job.as_str()] = serde_json::json!({"result": result});
        }
        let jobs: Vec<String> = jobs.iter().map(Value::to_string).collect();
        let jobs = jobs.join("\n");
        let needs = needs.to_string();
        let platforms = Value::from(CONSUMER_HOSTS.to_vec()).to_string();
        input_validation::aggregate(&input_validation::Run {
            check_run_id: "9",
            jobs: &jobs,
            needs: &needs,
            platforms: &platforms,
            superseded_passes,
        })
    }

    #[test]
    fn consumer_default_branch_pushes_queue_per_host_and_pass_a_superseded_host() {
        let document = ci_workflow::document(CONSUMER).expect("consumer workflow parses");
        assert_eq!(
            text_at(&document, "/jobs/dx-ci/name"),
            input_validation::AGGREGATE_JOB
        );
        assert_eq!(host_jobs(&document), input_validation::HOST_JOBS);
        for job in host_jobs(&document) {
            for host in CONSUMER_HOSTS {
                assert_eq!(
                    display_name(&document, &job, host),
                    input_validation::leg_name("", &job, host)
                );
            }
        }
        let run = |event, reference, number, run_id, invocation| {
            consumer_queues(
                &document,
                &ConsumerRun {
                    event,
                    reference,
                    number,
                    run_id,
                    invocation,
                },
            )
        };

        let main_one = run("push", "refs/heads/main", "", "1", "");
        let main_two = run("push", "refs/heads/main", "", "2", "");
        let main_other_call = run("push", "refs/heads/main", "", "2", "api");
        assert_ne!(main_one.run, main_two.run);
        assert!(!main_one.cancels);
        assert_eq!(main_one.jobs, main_two.jobs);
        let distinct: BTreeSet<&String> = main_one.jobs.values().collect();
        assert_eq!(distinct.len(), main_one.jobs.len(), "{:?}", main_one.jobs);
        for job in host_jobs(&document) {
            assert!(
                main_one.jobs.contains_key(&format!("{job} linux_x86_64")),
                "{job} has no host queue"
            );
        }
        assert!(
            main_other_call
                .jobs
                .values()
                .all(|group| !distinct.contains(group))
        );
        assert!(main_one.superseded_passes);
        let notices = aggregate_with_macos_checks(&document, main_one.superseded_passes, false)
            .expect("a superseded host passes a default branch push");
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert_eq!(
            aggregate_with_macos_checks(&document, main_one.superseded_passes, true),
            Err(vec![
                "dx / checks (macos_arm64) ended cancelled after it started".to_owned()
            ])
        );

        let pull_one = run("pull_request", "refs/pull/7/merge", "7", "3", "");
        let pull_two = run("pull_request", "refs/pull/7/merge", "7", "4", "");
        let other_pull = run("pull_request", "refs/pull/8/merge", "8", "5", "");
        assert_eq!(pull_one.run, pull_two.run);
        assert_ne!(pull_one.run, other_pull.run);
        assert!(pull_one.cancels);

        let branch_one = run("push", "refs/heads/dev", "", "6", "");
        let branch_two = run("push", "refs/heads/dev", "", "7", "");
        let dispatch_one = run("workflow_dispatch", "refs/heads/main", "", "8", "");
        let dispatch_two = run("workflow_dispatch", "refs/heads/main", "", "9", "");
        for (one, two) in [
            (&pull_one, &pull_two),
            (&branch_one, &branch_two),
            (&dispatch_one, &dispatch_two),
        ] {
            assert_eq!(one.run, two.run);
            assert!(
                one.jobs
                    .values()
                    .all(|group| !two.jobs.values().any(|other| other == group))
            );
            assert!(one.jobs.values().all(|group| !distinct.contains(group)));
            assert!(!one.superseded_passes);
            assert_eq!(
                aggregate_with_macos_checks(&document, one.superseded_passes, false),
                Err(vec!["checks ended cancelled".to_owned()])
            );
        }
        assert!(!branch_one.cancels);
        assert!(!dispatch_one.cancels);
    }

    #[test]
    fn a_push_that_changes_a_public_bzl_file_publishes_the_docs() {
        let paths: Vec<String> = ci_workflow::triggers(".github/workflows/docs.yml")
            .expect("docs triggers")
            .pointer("/push/paths")
            .and_then(Value::as_array)
            .expect("docs.yml runs on a push to listed paths")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let labels = dx_testing::read_runfiles("tools/api/public_labels.txt");
        let files: Vec<String> = labels
            .lines()
            .filter_map(|label| label.strip_prefix("//"))
            .map(|label| label.replace(':', "/"))
            .collect();
        assert!(!files.is_empty(), "no public label:\n{labels}");
        let uncovered: Vec<&String> = files
            .iter()
            .filter(|file| {
                !paths.iter().any(|path| {
                    path.strip_prefix("**/*")
                        .is_some_and(|suffix| file.ends_with(suffix))
                        || path
                            .strip_suffix("**")
                            .is_some_and(|prefix| file.starts_with(prefix))
                })
            })
            .collect();
        assert_eq!(
            uncovered,
            Vec::<&String>::new(),
            "docs.yml publishes their API reference but does not run when they change"
        );
    }

    #[test]
    fn the_book_publishes_through_the_consumer_docs_workflow() {
        let job = ci_workflow::job(".github/workflows/docs.yml", "docs").expect("docs job");
        assert_eq!(
            text_at(&job, "/uses"),
            "./.github/workflows/reusable-docs.yml"
        );
        assert_eq!(job.pointer("/with/publish"), Some(&Value::Bool(true)));
        let paths = ci_workflow::triggers(".github/workflows/docs.yml")
            .expect("docs triggers")
            .pointer("/push/paths")
            .cloned()
            .expect("docs.yml runs on a push to listed paths");
        let reusable = Value::from(".github/workflows/reusable-docs.yml");
        assert!(
            paths
                .as_array()
                .is_some_and(|paths| paths.contains(&reusable)),
            "a change to reusable-docs.yml must publish the book: {paths}"
        );
    }

    fn level(value: &Value) -> u8 {
        match value.as_str().map(|text| text.trim_end_matches("-all")) {
            Some("write") => 2,
            Some("read") => 1,
            _ => 0,
        }
    }

    fn granted<'doc>(document: &'doc Value, job: &'doc Value) -> &'doc Value {
        job.get("permissions")
            .or_else(|| document.get("permissions"))
            .unwrap_or(&Value::Null)
    }

    fn missing_grants(grants: &Value, workflow: &Value) -> Vec<String> {
        let mut missing = Vec::new();
        for (job, body) in ci_workflow::jobs_of(workflow) {
            let Some(asked) = granted(workflow, body).as_object() else {
                continue;
            };
            for (scope, wanted) in asked {
                let has = if grants.is_string() {
                    level(grants)
                } else {
                    level(&grants[scope.as_str()])
                };
                if has < level(wanted) {
                    missing.push(format!(
                        "{job} needs {scope}: {}",
                        wanted.as_str().unwrap_or("")
                    ));
                }
            }
        }
        missing
    }

    #[test]
    fn a_caller_that_grants_less_than_a_called_job_asks_fails_to_start() {
        let parse = |yaml: &str| ci_workflow::parse("in-memory workflow", yaml).expect("parses");
        let workflow = parse(
            "jobs:\n  check:\n    permissions: {contents: read}\n  publish:\n    permissions: {contents: read, pages: write}",
        );
        for (grants, expected) in [
            ("{contents: read, pages: write}", vec![]),
            ("write-all", vec![]),
            (
                "{contents: read, pages: read}",
                vec!["publish needs pages: write"],
            ),
            ("{contents: read}", vec!["publish needs pages: write"]),
            ("read-all", vec!["publish needs pages: write"]),
        ] {
            assert_eq!(
                missing_grants(&parse(grants), &workflow),
                expected,
                "{grants}"
            );
        }
    }

    #[test]
    fn local_callers_grant_every_permission_the_called_jobs_ask_for() {
        let workflows = ci_workflow::all().expect("workflows parse");
        let mut missing = Vec::new();
        for (path, document) in &workflows {
            for (job, body) in ci_workflow::jobs_of(document) {
                let Some(target) = ci_workflow::called_workflow(body) else {
                    continue;
                };
                let (_, called) = workflows
                    .iter()
                    .find(|(candidate, _)| candidate == target)
                    .unwrap_or_else(|| {
                        panic!("{path}:{job} calls {target}, which is not a workflow")
                    });
                for gap in missing_grants(granted(document, body), called) {
                    missing.push(format!("{path}:{job} -> {target}: {gap}"));
                }
            }
        }
        assert_eq!(missing, Vec::<String>::new());
    }

    #[test]
    fn evidence_runs_share_a_group_only_through_the_key() {
        let document =
            ci_workflow::document(".github/workflows/evidence.yml").expect("evidence.yml parses");
        let group = |key: &str, run: &str| {
            interpolate(
                text_at(&document, "/concurrency/group"),
                &[
                    ("github.ref", "refs/heads/feature"),
                    ("github.run_id", run),
                    ("inputs.concurrency_key", key),
                ],
            )
        };
        assert_eq!(group("key", "1"), group("key", "2"));
        assert_ne!(group("key", "1"), group("other", "1"));
        assert_ne!(group("", "1"), group("", "2"));
    }

    #[test]
    fn evidence_with_symlinks_on_and_off_does_not_overwrite() {
        let path = ".github/workflows/evidence.yml";
        let seen = |symlinks: &str| -> Vec<String> {
            ["pending", "finish"]
                .map(|job| {
                    let step = ci_workflow::steps(path, job)
                        .expect("status steps")
                        .pop()
                        .expect("a status step");
                    interpolate(
                        text_at(&step, "/env/DX_STATUS_SUFFIX"),
                        &[("inputs.windows_symlinks", symlinks)],
                    )
                })
                .to_vec()
        };
        let on = seen("on");
        let off = seen("off");
        for (left, right) in on.iter().zip(&off) {
            assert_ne!(left, right);
        }
        assert_eq!(on, ["", ""]);
        assert_eq!(off[0], off[1]);
    }

    fn may_run_on_windows(job: &Value) -> bool {
        job.get("runs-on")
            .and_then(Value::as_str)
            .is_some_and(|runs_on| runs_on.contains("${{") || runs_on.contains("windows"))
    }

    #[test]
    fn jobs_that_may_run_on_windows_keep_double_slash_arguments() {
        let mut missing = Vec::new();
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            for (job, body) in ci_workflow::jobs_of(&document) {
                let excluded = [&document, body]
                    .into_iter()
                    .any(|scope| scope["env"]["MSYS2_ARG_CONV_EXCL"] == "//");
                if may_run_on_windows(body) && !excluded {
                    missing.push(format!("{path}:{job}"));
                }
            }
        }
        assert_eq!(missing, Vec::<String>::new());
    }

    fn off_in(workflows: &[(&str, &str)]) -> Vec<Value> {
        let parsed: Vec<(String, Value)> = workflows
            .iter()
            .map(|&(path, yaml)| {
                let document = ci_workflow::parse(path, yaml).expect("the sample parses");
                (path.to_owned(), document)
            })
            .collect();
        ci_workflow::switched_off(&parsed, &["linux", "mac"]).expect("the sample is readable")
    }

    #[test]
    fn everything_that_is_off_in_a_workflow_has_a_reason_and_an_issue_or_a_decision() {
        let listed: Vec<Value> =
            serde_json::from_str(&dx_testing::read_runfiles(OFF)).expect("off.json is a list");
        let hosts: Vec<&str> = input_validation::hosts()
            .into_iter()
            .map(|(host, _)| host)
            .collect();
        let found =
            ci_workflow::switched_off(&ci_workflow::all().expect("workflows parse"), &hosts)
                .expect("workflows are readable");
        let in_the_files: Vec<Value> = listed
            .iter()
            .filter(|entry| !ci_workflow::only_github_shows(entry))
            .cloned()
            .collect();
        let mut problems = ci_workflow::unexplained(&listed);
        problems.extend(ci_workflow::mismatches(&in_the_files, &found));
        assert_eq!(
            problems,
            Vec::<String>::new(),
            "fix the workflow or edit {OFF}"
        );
    }

    #[test]
    fn a_part_of_a_workflow_that_never_runs_by_itself_is_off() {
        let daily = "on: {schedule: [{cron: '0 0 * * *'}]}\njobs: ";
        for (jobs, expected) in [
            ("{a: {runs-on: x}}", vec![]),
            (
                "{a: {strategy: {matrix: {platform: [linux, mac]}}}}",
                vec![],
            ),
            (
                "{a: {strategy: {matrix: {platform: [linux], include: [{platform: mac}]}}}}",
                vec![],
            ),
            ("{a: {strategy: {matrix: {shard: [1, 2]}}}}", vec![]),
            (
                "{a: {strategy: {matrix: {platform: [linux]}}}}",
                vec![json!({"off": "hosts", "workflow": "w", "job": "a", "hosts": ["mac"]})],
            ),
            (
                "{a: {strategy: {matrix: {include: [{platform: mac}]}}}}",
                vec![json!({"off": "hosts", "workflow": "w", "job": "a", "hosts": ["linux"]})],
            ),
            (
                "{a: {strategy: {matrix: {platform: \"${{ fromJSON('[\\\"linux\\\",\\\"mac\\\"]') }}\", exclude: [{platform: mac}]}}}}",
                vec![json!({"off": "hosts", "workflow": "w", "job": "a", "hosts": ["mac"]})],
            ),
            (
                "{a: {strategy: {matrix: {platform: '${{ fromJSON(inputs.platforms) }}'}}}}",
                vec![json!({"off": "host choice", "workflow": "w", "job": "a"})],
            ),
            (
                "{a: {strategy: {matrix: '${{ fromJSON(inputs.matrix) }}'}}}",
                vec![json!({"off": "host choice", "workflow": "w", "job": "a"})],
            ),
            (
                r#"{a: {strategy: {matrix: {include: "${{ fromJSON(inputs.legs) }}"}}}}"#,
                vec![json!({"off": "host choice", "workflow": "w", "job": "a"})],
            ),
            (
                r#"{a: {strategy: {matrix: {include: "${{ fromJSON('[{\"platform\":\"mac\"}]') }}"}}}}"#,
                vec![json!({"off": "hosts", "workflow": "w", "job": "a", "hosts": ["linux"]})],
            ),
            (
                r#"{a: {strategy: {matrix: {platform: [linux, mac], exclude: "${{ fromJSON(inputs.skip) }}"}}}}"#,
                vec![json!({"off": "host choice", "workflow": "w", "job": "a"})],
            ),
            (
                r#"{a: {strategy: {matrix: {platform: [linux, mac], exclude: "${{ fromJSON('[{\"platform\":\"mac\"}]') }}"}}}}"#,
                vec![json!({"off": "hosts", "workflow": "w", "job": "a", "hosts": ["mac"]})],
            ),
            (
                r#"{a: {strategy: {matrix: {platform: ["${{ inputs.host }}"]}}}}"#,
                vec![json!({"off": "host choice", "workflow": "w", "job": "a"})],
            ),
            (
                "{a: {strategy: {matrix: {platform: [linux, mac], exclude: [{platform: mac}], include: [{platform: mac}]}}}}",
                vec![],
            ),
            (
                "{a: {continue-on-error: true}}",
                vec![json!({"off": "failure", "workflow": "w", "job": "a"})],
            ),
            (
                "{a: {steps: [{run: x || true}, {uses: get@v1, continue-on-error: true}, {name: n, run: x, continue-on-error: true}]}}",
                vec![
                    json!({"off": "failure", "workflow": "w", "job": "a", "step": "get"}),
                    json!({"off": "failure", "workflow": "w", "job": "a", "step": "n"}),
                ],
            ),
        ] {
            assert_eq!(
                off_in(&[("w", &format!("{daily}{jobs}"))]),
                expected,
                "{jobs}"
            );
        }
    }

    #[test]
    fn a_workflow_is_off_unless_an_automatic_trigger_reaches_it() {
        let calls = |target: &str| format!("jobs: {{call: {{uses: ./{target}}}}}");
        let middle = format!("on: {{workflow_call: }}\n{}", calls("last"));
        let last = "on: {workflow_call: }\njobs: {}";
        for (trigger, reached) in [
            ("schedule", true),
            ("push", true),
            ("workflow_dispatch", false),
            ("repository_dispatch", false),
        ] {
            let first = format!("on: {{{trigger}: }}\n{}", calls("middle"));
            let expected: Vec<Value> = ["first", "middle", "last"]
                .into_iter()
                .filter(|_| !reached)
                .map(|path| json!({"off": "trigger", "workflow": path}))
                .collect();
            assert_eq!(
                off_in(&[("first", &first), ("middle", &middle), ("last", last)]),
                expected,
                "{trigger}"
            );
        }
    }

    #[test]
    fn a_job_is_off_when_its_condition_can_never_be_true() {
        for (condition, off) in [
            ("false", true),
            ("${{ false }}", true),
            ("${{ github.ref == 'x' && false }}", true),
            ("vars.FORK != ''", true),
            (
                "vars.FORK != '' && !startsWith(inputs.tag || github.ref, 'v0')",
                true,
            ),
            ("github.event_name == 'workflow_dispatch'", true),
            ("true", false),
            ("github.event_name == 'schedule'", false),
            ("github.ref == 'x' || vars.FORK", false),
            ("(github.ref && 'x' || 'y') == 'y'", false),
            ("!cancelled() && needs.b-c.result == 'success'", false),
            ("contains(github.ref, 'x')", false),
        ] {
            let yaml = json!({"on": {"schedule": []}, "jobs": {"a": {"if": condition}}});
            let expected: Vec<Value> = off
                .then(|| json!({"off": "job", "workflow": "w", "job": "a"}))
                .into_iter()
                .collect();
            assert_eq!(off_in(&[("w", &yaml.to_string())]), expected, "{condition}");
        }
    }

    #[test]
    fn a_job_that_is_off_reaches_no_workflow_and_no_job_that_needs_it() {
        let library = "on: {workflow_call: {inputs: {deep: {type: boolean}}}}\njobs: {}";
        let first = "on: {schedule: []}\njobs: {a: {if: false, uses: ./called, with: {deep: true}}, b: {needs: a}, c: {needs: [b]}, d: {needs: c, if: always()}}";
        assert_eq!(
            off_in(&[("first", first), ("called", library)]),
            [
                json!({"off": "job", "workflow": "first", "job": "a"}),
                json!({"off": "job", "workflow": "first", "job": "b"}),
                json!({"off": "job", "workflow": "first", "job": "c"}),
                json!({"off": "trigger", "workflow": "called"}),
                json!({"off": "input", "workflow": "called", "input": "deep"}),
            ]
        );
    }

    #[test]
    fn a_called_job_is_judged_by_the_event_that_starts_its_caller() {
        let called = "on: {workflow_call: }\njobs: {a: {if: github.event_name == 'push'}}";
        for (trigger, expected) in [
            ("push", vec![]),
            (
                "schedule",
                vec![json!({"off": "job", "workflow": "called", "job": "a"})],
            ),
        ] {
            let first = format!("on: {{{trigger}: }}\njobs: {{call: {{uses: ./called}}}}");
            assert_eq!(
                off_in(&[("first", &first), ("called", called)]),
                expected,
                "{trigger}"
            );
        }
    }

    #[test]
    fn a_condition_or_a_matrix_that_cannot_be_read_is_an_error() {
        for (job, expected) in [
            (
                json!({"if": "github.event.count > 1"}),
                "w job a: cannot read the expression github.event.count > 1: the operator >",
            ),
            (
                json!({"if": "${{ false }} && true"}),
                "w job a: cannot read the expression ${{ false }} && true: text around an expression",
            ),
            (
                json!({"strategy": {"matrix": {"platform": 1}}}),
                "w job a: 1 is not a list",
            ),
        ] {
            let workflow = json!({"on": {"schedule": []}, "jobs": {"a": job}});
            assert_eq!(
                ci_workflow::switched_off(&[("w".to_owned(), workflow)], &["linux"]),
                Err(expected.to_owned())
            );
        }
    }

    #[test]
    fn an_optional_input_is_off_unless_an_automatic_caller_sets_it() {
        let library = "on: {workflow_call: {inputs: {deep: {type: boolean, default: false}, always: {type: boolean, default: true}, text: {type: string}}}}\njobs: {}";
        let off = json!({"off": "input", "workflow": "called", "input": "deep"});
        let caller = |trigger: &str, with: &str| {
            format!("on: {{{trigger}: }}\njobs: {{call: {{uses: ./called, with: {with}}}}}")
        };
        let daily = caller("schedule", "{}");
        for (trigger, with, expected) in [
            ("schedule", "{deep: true}", vec![]),
            ("schedule", "{deep: false}", vec![off.clone()]),
            (
                "workflow_dispatch",
                "{deep: true}",
                vec![json!({"off": "trigger", "workflow": "other"}), off],
            ),
        ] {
            assert_eq!(
                off_in(&[
                    ("daily", &daily),
                    ("other", &caller(trigger, with)),
                    ("called", library),
                ]),
                expected,
                "{trigger} {with}"
            );
        }
    }

    #[test]
    fn the_list_names_exactly_what_is_off_with_a_reason_and_an_issue_or_a_decision() {
        let off = json!({"off": "trigger", "workflow": "w"});
        let entry = |reason: &str, issue: u64| json!({"off": "trigger", "workflow": "w", "reason": reason, "issue": issue});
        let decided =
            json!({"off": "trigger", "workflow": "w", "reason": "why", "stays_off": true});
        let changed = |mut listed: Value, key: &str, value: Value| {
            listed[key] = value;
            listed
        };
        let undecided = Some("needs either an open issue or \"stays_off\": true");
        for (listed, found, expected) in [
            (vec![entry("why", 1)], vec![off.clone()], None),
            (vec![decided.clone()], vec![off.clone()], None),
            (
                vec![changed(decided.clone(), "issue", json!(1))],
                vec![off.clone()],
                undecided,
            ),
            (
                vec![changed(decided.clone(), "stays_off", json!(false))],
                vec![off.clone()],
                undecided,
            ),
            (
                vec![changed(decided, "reason", json!(" "))],
                vec![off.clone()],
                Some("has no reason"),
            ),
            (vec![], vec![off.clone()], Some("is off but not listed")),
            (vec![entry("why", 1)], vec![], Some("is listed but not off")),
            (
                vec![entry(" ", 1)],
                vec![off.clone()],
                Some("has no reason"),
            ),
            (vec![entry("why", 0)], vec![off.clone()], undecided),
            (
                vec![entry("why", 1)],
                vec![off.clone(), off.clone()],
                Some("is off but not listed"),
            ),
        ] {
            let problems: Vec<String> = expected
                .into_iter()
                .map(|problem| format!("{off} {problem}"))
                .collect();
            let mut seen = ci_workflow::unexplained(&listed);
            seen.extend(ci_workflow::mismatches(&listed, &found));
            assert_eq!(seen, problems);
        }
    }
}
