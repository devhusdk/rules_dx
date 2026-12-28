use super::widen;
use crate::edit::gha;
use crate::edit::gha::GhaResolveError;
use crate::edit::gha::UsesKind;
use crate::edit::request::EditError;
use crate::edit::request::EditPlanOutcome;
use crate::edit::request::UpdateRequest;

fn steps(lines: &str) -> String {
    format!("jobs:\n  b:\n    steps:\n{lines}")
}

#[test]
fn workflow_widen_requires_a_nonempty_pin() {
    let sha = "a".repeat(40);
    let update = UpdateRequest::parse("github-actions:actions/checkout", &sha).expect("request");
    assert_eq!(update.target_manifest(), ".github/workflows");
    assert!(matches!(
        update.plan_edit("steps: []\n"),
        Err(EditError::NotFound { manifest, .. }) if manifest == ".github/workflows"
    ));
    assert!(matches!(
        update.plan_edit(&steps("      - uses: actions/checkout@\n")),
        Err(EditError::UnsupportedManifest { manifest, .. }) if manifest == ".github/workflows"
    ));
    assert_eq!(
        update
            .plan_edit(&steps("      - uses: actions/checkout@v1"))
            .expect("edit"),
        steps(&format!("      - uses: actions/checkout@{sha}"))
    );
}

#[test]
fn workflow_widen_keeps_quotes_comments_and_formatting() {
    let sha = "a".repeat(40);
    for (before, after) in [
        (
            "      - uses: \"actions/checkout@OLD\" # pinned\n",
            format!("      - uses: \"actions/checkout@{sha}\" # pinned\n"),
        ),
        (
            "      - uses: 'actions/checkout@OLD'   # v4\n",
            format!("      - uses: 'actions/checkout@{sha}'   # v4\n"),
        ),
        (
            "      - uses: actions/checkout@v4 # v4\n",
            format!("      - uses: actions/checkout@{sha} # v4\n"),
        ),
        (
            "      - {name: x, uses: actions/checkout@v4, with: {a: 1}}\n",
            format!("      - {{name: x, uses: actions/checkout@{sha}, with: {{a: 1}}}}\n"),
        ),
        (
            "      - name: x\n        uses: \"actions/checkout@v4\"\n        with:\n          a: 1\n",
            format!(
                "      - name: x\n        uses: \"actions/checkout@{sha}\"\n        with:\n          a: 1\n"
            ),
        ),
        (
            "      - uses: \"actions\\x2fcheckout@v4\"\n",
            format!("      - uses: \"actions\\x2fcheckout@{sha}\"\n"),
        ),
        (
            "      - uses: actions/checkout/sub@v4\n",
            format!("      - uses: actions/checkout/sub@{sha}\n"),
        ),
        (
            "      - uses: Actions/Checkout@v4\n",
            format!("      - uses: Actions/Checkout@{sha}\n"),
        ),
    ] {
        let source = steps(before);
        let widened = widen(&source).expect(before);
        assert_eq!(widened, steps(&after));
        assert_eq!(widen(&widened).expect("second run"), widened);
    }
    let crlf =
        steps("      - uses: actions/checkout@v4\r\n      - run: x\r\n").replace("\n  ", "\r\n  ");
    let widened = widen(&crlf).expect("crlf");
    assert_eq!(widened, crlf.replace("@v4", &format!("@{sha}")));
}

#[test]
fn workflow_widen_selects_job_level_reusable_workflows() {
    let sha = "a".repeat(40);
    let update = UpdateRequest::parse("github-actions:org/repo", &sha).expect("request");
    let source = "jobs:\n  call:\n    uses: org/repo/.github/workflows/ci.yml@v1 # v1\n    with:\n      a: 1\n";
    assert_eq!(
        update.plan_edit(source).expect("edit"),
        format!(
            "jobs:\n  call:\n    uses: org/repo/.github/workflows/ci.yml@{sha} # v1\n    with:\n      a: 1\n"
        )
    );
    let not_workflow = "jobs:\n  call:\n    uses: org/repo/other/ci.yml@v1\n";
    assert!(matches!(
        update.plan_edit(not_workflow),
        Err(EditError::NotFound { .. })
    ));
    let bare = "jobs:\n  call:\n    uses: org/repo@v1\n";
    assert!(matches!(
        update.plan_edit(bare),
        Err(EditError::NotFound { .. })
    ));
}

#[test]
fn workflow_widen_ignores_text_that_is_not_a_real_pin() {
    for source in [
        "# - uses: actions/checkout@v1\njobs:\n  b:\n    steps:\n      - run: echo hi\n",
        "jobs:\n  b:\n    steps:\n      - run: |\n          uses: actions/checkout@v1\n          - uses: actions/checkout@v1\n",
        "jobs:\n  b:\n    steps:\n      - run: >\n          uses: actions/checkout@v1\n",
        "jobs:\n  b:\n    steps:\n      - name: uses actions/checkout@v1\n        env:\n          uses: actions/checkout@v1\n",
        "jobs:\n  b:\n    steps:\n      - uses: actions/cache@v1\n      - uses: actions/checkout-extra@v1\n      - uses: my-actions/checkout@v1\n      - uses: actions/checkoutx/sub@v1\n",
        "jobs:\n  b:\n    steps:\n      - uses: ./actions/checkout@v1\n      - uses: docker://actions/checkout@v1\n      - uses: ${{ matrix.action }}@v1\n",
        "steps:\n  - uses: actions/checkout@v1\n",
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout\n",
    ] {
        assert!(
            matches!(widen(source), Err(EditError::NotFound { .. })),
            "{source}"
        );
    }
}

#[test]
fn workflow_widen_only_edits_the_real_pin_beside_fake_text() {
    let sha = "a".repeat(40);
    let source = steps(
        "      - run: |\n          uses: actions/checkout@v1\n      # uses: actions/checkout@v1\n      - uses: actions/checkout@v1 # uses: actions/checkout@v1\n",
    );
    let widened = widen(&source).expect("edit");
    assert_eq!(
        widened,
        steps(&format!(
            "      - run: |\n          uses: actions/checkout@v1\n      # uses: actions/checkout@v1\n      - uses: actions/checkout@{sha} # uses: actions/checkout@v1\n"
        ))
    );
}

#[test]
fn workflow_widen_reports_unsupported_yaml_without_edits() {
    for source in [
        "jobs:\n  b:\n    steps:\n      - uses: actions/checkout@v1\n  bad: [\n",
        "jobs:\n  b: {\n",
        "jobs:\n  b:\n    steps:\n      - uses: \"actions/checkout@v1\n",
        "x: &s\n  - uses: actions/checkout@v1\njobs:\n  b:\n    steps: *s\n",
        "base: &base\n  uses: actions/checkout@v1\njobs:\n  b:\n    steps:\n      - <<: *base\n",
        "jobs:\n  b:\n    steps:\n      - uses: |\n          actions/checkout@v1\n",
        "jobs:\n  b:\n    steps:\n      - uses: \"actions/checkout@v\\x31\"\n",
    ] {
        assert!(
            matches!(widen(source), Err(EditError::UnsupportedManifest { .. })),
            "{source}"
        );
    }
    let aliased_elsewhere =
        "env: &e\n  A: 1\njobs:\n  b:\n    env: *e\n    steps:\n      - uses: actions/cache@v1\n";
    assert!(matches!(
        widen(aliased_elsewhere),
        Err(EditError::NotFound { .. })
    ));
    let aliased_reference = "jobs:\n  a:\n    steps:\n      - uses: &pin actions/checkout@v1\n  b:\n    steps:\n      - uses: *pin\n";
    assert!(matches!(
        widen(aliased_reference),
        Err(EditError::UnsupportedManifest { .. })
    ));
}

#[test]
fn workflow_widen_edits_a_step_anchor_once_for_every_alias() {
    let sha = "a".repeat(40);
    let workflow = |checkout: &str| {
        format!(
            "jobs:\n  a:\n    steps:\n      - &checkout\n        uses: actions/checkout@{checkout} # v4\n      - &cache\n        uses: actions/cache@v1\n  b:\n    steps:\n      - *checkout\n      - *cache\n      - uses: actions/upload-artifact@v1\n"
        )
    };
    let parsed = gha::parse_workflow_pins(&workflow("v4")).expect("parse");
    assert!(!parsed.indirect);
    assert_eq!(parsed.pins.len(), 3);
    assert_eq!(widen(&workflow("v4")).expect("edit"), workflow(&sha));
}

#[test]
fn only_yaml_and_yml_are_workflow_files() {
    assert!(gha::workflow_file("ci.yml"));
    assert!(gha::workflow_file("reusable.yaml"));
    assert!(!gha::workflow_file("README.md"));
    assert!(!gha::workflow_file("ci.yml.bak"));
    assert!(!gha::workflow_file("yml"));
}

#[test]
fn github_actions_needs_sha_for_tags() {
    let sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let cache = "      - uses: actions/cache@bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb # v6\n";
    let workflow = steps(&format!(
        "      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7\n{cache}"
    ));
    let update = UpdateRequest::parse("github-actions:actions/checkout", sha).expect("sha");
    assert_eq!(
        update.plan_edit(&workflow).expect("edit"),
        steps(&format!(
            "      - uses: actions/checkout@{sha} # v7\n{cache}"
        ))
    );

    let tag = UpdateRequest::parse("github-actions:actions/checkout", "v5").expect("tag");
    assert!(matches!(
        tag.plan_edit(&workflow),
        Err(EditError::NeedsSha { .. })
    ));
}

#[test]
fn resolved_tag_rewrites_the_version_comment() {
    let sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let old = "3d3c42e5aac5ba805825da76410c181273ba90b1";
    let workflow = steps(&format!("      - uses: actions/checkout@{old} # v4\n"));
    let tag = UpdateRequest::parse("github-actions:actions/checkout", "v5").expect("tag");
    let resolved = tag.with_resolved_sha(sha).expect("resolved");
    assert_eq!(
        resolved.plan_edit(&workflow).expect("edit"),
        steps(&format!("      - uses: actions/checkout@{sha} # v5\n"))
    );
    let plain = UpdateRequest::parse("github-actions:actions/checkout", sha).expect("sha");
    drop(plain.with_resolved_sha(sha).expect_err("expected an error"));
    assert_eq!(
        plain.plan_edit(&workflow).expect("edit"),
        steps(&format!("      - uses: actions/checkout@{sha} # v4\n"))
    );
}

#[test]
fn every_use_of_an_action_in_a_workflow_moves() {
    let sha = "a".repeat(40);
    let workflow = |[first, second, third]: [&str; 3]| {
        format!(
            "jobs:\n  a:\n    steps:\n      - uses: actions/checkout@{first}\n      - uses: actions/cache@v2 # v2\n  b:\n    steps:\n      - uses: 'actions/checkout@{second}\n      - uses: actions/checkout/sub@{third}\n"
        )
    };
    let tag = UpdateRequest::parse("github-actions:actions/checkout", "v7.0.1").expect("tag");
    let resolved = tag.with_resolved_sha(&sha).expect("resolved");
    assert_eq!(
        resolved
            .plan_edit(&workflow(["v2 # v2", "v4' # v4 ours", "v10"]))
            .expect("edit"),
        workflow([
            &format!("{sha} # v7.0.1"),
            &format!("{sha}' # v7.0.1 ours"),
            &sha
        ])
    );
    let half_empty = workflow(["v2", "v4'", ""]);
    assert!(matches!(
        resolved.plan_edit(&half_empty),
        Err(EditError::UnsupportedManifest { .. })
    ));
}

#[test]
fn pin_parser_reads_structural_uses_only() {
    let source = "jobs:\n  call:\n    uses: o/r/.github/workflows/x.yml@v1\n  b:\n    steps:\n      - uses: a/b@v1\n      - run: |\n          uses: z/y@v1\n";
    let parsed = gha::parse_workflow_pins(source).expect("parse");
    let pins: Vec<_> = parsed
        .pins
        .iter()
        .map(|pin| (pin.kind, pin.value.as_str()))
        .collect();
    assert_eq!(
        pins,
        vec![
            (UsesKind::Job, "o/r/.github/workflows/x.yml@v1"),
            (UsesKind::Step, "a/b@v1"),
        ]
    );
    assert!(!parsed.indirect);
    drop(gha::parse_workflow_pins("a: [").expect_err("expected an error"));
    assert_eq!(gha::split_pin("a/b@v1"), Some(("a/b", "v1")));
    assert_eq!(gha::split_pin("a/b@"), Some(("a/b", "")));
    assert_eq!(gha::split_pin("a/b"), None);
    assert_eq!(gha::split_pin("bad action@v1"), None);
}

#[test]
fn commit_response_resolves_sha_or_fails_closed() {
    let sha40 = "3d3c42e5aac5ba805825da76410c181273ba90b1";
    let sha64 = "9F86D081884C7D659A2FEAA0C55AD015A3BF4F1B2B0B822CD15D6C15B0F00A08";
    assert_eq!(
        gha::resolve_sha_from_commit_response(&format!(
            "{{\"sha\": \"{sha40}\", \"commit\": {{}}}}"
        ))
        .expect("sha40"),
        sha40
    );
    assert_eq!(
        gha::resolve_sha_from_commit_response(&format!("{{\"sha\": \"{sha64}\"}}")).expect("sha64"),
        sha64
    );
    assert!(matches!(
        gha::resolve_sha_from_commit_response(""),
        Err(GhaResolveError::Empty)
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response("not json"),
        Err(GhaResolveError::InvalidJson)
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response("[1, 2]"),
        Err(GhaResolveError::InvalidJson)
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response("{\"commit\": {}}"),
        Err(GhaResolveError::MissingSha)
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response(
            "{\"message\": \"Not Found\", \"documentation_url\": \"https://example.com\"}"
        ),
        Err(GhaResolveError::Upstream { .. })
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response("{\"sha\": \"v5\"}"),
        Err(GhaResolveError::InvalidSha { .. })
    ));
    assert!(matches!(
        gha::resolve_sha_from_commit_response("{\"sha\": null}"),
        Err(GhaResolveError::MissingSha)
    ));
}

#[test]
fn plan_outcome_distinguishes_changed_from_unchanged() {
    let sha = "a".repeat(40);
    let update = UpdateRequest::parse("github-actions:actions/checkout", &sha).expect("request");
    assert!(matches!(
        update.plan_edit_outcome(update.target_manifest(), &steps("      - uses: actions/checkout@v1\n")).expect("changed"),
        EditPlanOutcome::Changed(widened) if widened == steps(&format!("      - uses: actions/checkout@{sha}\n"))
    ));
    assert!(matches!(
        update
            .plan_edit_outcome(
                update.target_manifest(),
                &steps(&format!("      - uses: actions/checkout@{sha}\n"))
            )
            .expect("unchanged"),
        EditPlanOutcome::Unchanged
    ));
    let cargo = UpdateRequest::parse_grammar("cargo:anyhow", "1.2.3").expect("cargo");
    assert!(matches!(
        cargo
            .plan_edit_outcome(cargo.target_manifest(), "[dependencies]\nanyhow = \"1\"\n")
            .expect("changed"),
        EditPlanOutcome::Changed(_)
    ));
    assert!(matches!(
        cargo
            .plan_edit_outcome(
                cargo.target_manifest(),
                "[dependencies]\nanyhow = \"1.2.3\"\n"
            )
            .expect("unchanged"),
        EditPlanOutcome::Unchanged
    ));
}
