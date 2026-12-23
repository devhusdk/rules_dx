use super::fixtures::{
    Request, Tool, delegated_request, edited, parsed, plan, plan_fixture, planned_from, stable,
    stage_tool_files, tool_request,
};
use quality_result::proto::{Diagnostic, QualityResult};
use serde_json::json;
use std::fs;

pub(super) type Files<'text> = &'text [(&'text str, &'text str)];

pub(super) struct Source {
    pub(super) capability: &'static str,
    pub(super) file: &'static str,
    pub(super) id: &'static str,
    pub(super) text: &'static str,
}

impl Source {
    fn request(&self) -> Request {
        let tool = Tool {
            class: "source",
            file: self.file,
            id: self.id,
        };
        tool_request(&tool, self.capability, self.text)
    }

    pub(super) fn read(
        &self,
        logs: &[(&str, &str)],
        tool_files: &[(&str, &str)],
    ) -> Result<QualityResult, String> {
        only_parsed(delegated_request(self.request(), self.id, logs, tool_files))
    }

    pub(super) fn found(
        &self,
        logs: &[(&str, &str)],
        tool_files: &[(&str, &str)],
    ) -> Vec<Diagnostic> {
        self.read(logs, tool_files)
            .unwrap_or_else(|error| panic!("{}: {error}", self.id))
            .initial_diagnostics
    }

    pub(super) fn refused(&self, logs: &[(&str, &str)], tool_files: &[(&str, &str)]) -> String {
        self.read(logs, tool_files)
            .expect_err("the report is refused")
    }

    pub(super) fn without_a_report(&self) -> String {
        only_parsed(self.request()).expect_err("no report is refused")
    }
}

fn only_parsed(made: Request) -> Result<QualityResult, String> {
    let (fixture, planned) = plan_fixture(made);
    let stage = &planned.stages[0];
    assert_eq!(stage.checks, [], "{}", stage.tool);
    assert!(stage.fix.is_none(), "{}", stage.tool);
    parsed(&fixture, &stable(Vec::new()))
}

fn capability_of(id: &str) -> &'static str {
    if matches!(id, "rustc" | "gotype") {
        "typecheck"
    } else {
        "lint"
    }
}

#[test]
fn a_missing_or_malformed_report_fails_the_action() {
    for id in [
        "clippy",
        "rustc",
        "roslyn",
        "csc",
        "fsc",
        "fsharplint",
        "qmllint",
        "govet",
        "gotype",
        "errcheck",
        "staticcheck",
        "clang_tidy",
        "shellcheck",
        "yamllint",
        "hadolint",
        "kubeconform",
        "checkmake",
    ] {
        let source = Source {
            capability: capability_of(id),
            file: "src/a.txt",
            id,
            text: "x\n",
        };
        let exits = [("dx-roslyn/up/exit", "0\n")];
        let (fixture, planned) = plan_fixture(delegated_request(
            source.request(),
            id,
            &[("up.log", "")],
            &exits,
        ));
        assert_eq!(planned.stages[0].checks, [], "{id}");
        fs::remove_file(fixture.root.join("up.log")).unwrap();
        let missing = parsed(&fixture, &stable(Vec::new())).unwrap_err();
        assert!(missing.contains("upstream diagnostics"), "{id}: {missing}");
        let malformed = source.refused(&[("up.log", "{<error malformed")], &exits);
        assert!(malformed.contains(id), "{malformed}");
    }
}

#[test]
fn a_reported_finding_lands_on_the_checked_source() {
    for (id, report) in [
        (
            "qmllint",
            r#"{"files":[{"filename":"src/a.scala","success":false,"warnings":[{"column":1,"id":"demo","line":1,"message":"finding","type":"warning"}]}],"revision":6}"#,
        ),
        (
            "roslyn",
            r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"CA1822","level":"warning","message":{"text":"finding"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"src/a.scala"},"region":{"startLine":1,"startColumn":1,"endLine":1,"endColumn":2}}}]}]}]}"#,
        ),
        ("shellcheck", "src/a.scala:1:1: warning: finding [SC2086]\n"),
        (
            "checkmake",
            r#"[{"rule":"minphony","violation":"finding","file_name":"src/a.scala","line_number":1}]"#,
        ),
        (
            "hadolint",
            r#"[{"code":"DL4006","column":1,"file":"src/a.scala","level":"warning","line":1,"message":"finding"}]"#,
        ),
        (
            "kubeconform",
            r#"{"resources":[{"filename":"src/a.scala","kind":"Pod","name":"a","version":"v1","status":"statusInvalid","msg":"finding","validationErrors":[{"path":"/spec","msg":"finding"}]}]}"#,
        ),
        (
            "yamllint",
            "src/a.scala:1:1: [warning] finding (trailing-spaces)\n",
        ),
        (
            "govet",
            r#"{"p":{"printf":[{"posn":"src/a.scala:1:1","message":"finding"}]}}"#,
        ),
        (
            "errcheck",
            r#"{"p":{"errcheck":[{"posn":"src/a.scala:1:1","message":"finding"}]}}"#,
        ),
        (
            "clang_tidy",
            "1 warning generated.\nsrc/a.scala:1:1: warning: finding [demo-check]\n  x\n  ^\nSuppressed 1 warnings (1 in non-user code).\n",
        ),
        (
            "staticcheck",
            r#"{"code":"S1000","severity":"warning","location":{"file":"src/a.scala","line":1,"column":1},"message":"finding"}"#,
        ),
        (
            "staticcheck",
            r#"{"p":{"S1000":[{"posn":"src/a.scala:1:1","message":"finding"}]}}"#,
        ),
        (
            "fsharplint",
            r#"{"path":"src/a.scala","startLine":1,"startColumn":1,"endLine":1,"endColumn":2,"rule":"Rule","message":"finding"}"#,
        ),
    ] {
        let source = Source {
            capability: "lint",
            file: "src/a.scala",
            id,
            text: "xx\n",
        };
        let found = source.found(&[("up.log", report)], &[("dx-roslyn/up/exit", "0\n")]);
        let paths: Vec<&str> = found.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(paths, ["src/a.scala"], "{id}");
        assert_eq!(found[0].build_dep, None, "{id}");
    }
}

#[test]
fn an_empty_report_is_clean_and_spawns_nothing() {
    for (id, report) in [
        ("clang_tidy", ""),
        ("djlint", ""),
        ("errcheck", "{}"),
        ("fsharplint", ""),
        ("gotype", "{}"),
        ("govet", "{}"),
        ("keep_sorted", ""),
        (
            "qmllint",
            r#"{"files":[{"filename":"a.txt","success":true,"warnings":[]}],"revision":6}"#,
        ),
        (
            "roslyn",
            r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[]}]}"#,
        ),
        ("shellcheck", ""),
        ("hadolint", "[]"),
        ("kubeconform", r#"{"resources":[]}"#),
        ("checkmake", ""),
        ("staticcheck", ""),
        ("yamllint", ""),
    ] {
        let source = Source {
            capability: "lint",
            file: "a.txt",
            id,
            text: "x\n",
        };
        let found = source.found(&[("up.log", report)], &[("dx-roslyn/up/exit", "0\n")]);
        assert_eq!(found, [], "{id}");
    }
}

#[test]
fn a_tool_that_fixes_by_spawning_refuses_an_upstream_report() {
    for id in ["deadnix", "rubocop"] {
        let source = Source {
            capability: "lint",
            file: "a.txt",
            id,
            text: "x\n",
        };
        let (_dir, root, request) = delegated_request(source.request(), id, &[("up.log", "")], &[]);
        let refused = plan(
            request.to_str().unwrap(),
            root.join("plan.json").to_str().unwrap(),
        )
        .unwrap_err();
        assert!(refused.contains("has no split plan"), "{id}: {refused}");
    }
}

#[test]
fn every_formatter_plans_a_fix() {
    for (id, config) in [
        ("buf", None),
        ("clang_format", None),
        ("cue", None),
        ("csharpier", None),
        ("dart", None),
        ("djlint", None),
        ("docstrfmt", Some(("docstrfmt.toml", "[tool.docstrfmt]\n"))),
        ("erlfmt", None),
        ("fantomas", None),
        ("gersemi", Some((".gersemirc", ""))),
        ("gofumpt", None),
        ("jsonnetfmt", None),
        ("julia_format", None),
        ("latexindent", None),
        ("mbake", Some((".bake.toml", ""))),
        ("mix_format", None),
        ("modfmt", None),
        ("nixfmt", None),
        ("ormolu", None),
        ("opa", None),
        ("perltidy", None),
        ("pkl", None),
        ("psscriptanalyzer", None),
        ("qmlformat", None),
        ("scalafmt", Some((".scalafmt.conf", ""))),
        ("shfmt", None),
        ("stylua", None),
        ("swift_format", None),
        ("terraform", None),
        ("topiary", None),
        ("typstyle", None),
        ("yamlfmt", None),
        ("zig_fmt", None),
    ] {
        let source = Source {
            capability: "format",
            file: "a.txt",
            id,
            text: "x\n",
        };
        let (_dir, root, request) = source.request();
        if let Some(bound) = config {
            stage_tool_files(&root, &request, id, &[bound]);
            edited(&request, |doc| {
                doc["tools"][id]["config"] = json!(bound.0);
            });
        }
        if id == "gofumpt" {
            edited(&request, |doc| {
                doc["tools"][id]["edition"] = json!("go1.26");
            });
        }
        let (_, planned) = planned_from(&root, &request);
        let stage = &planned.stages[0];
        assert_eq!(stage.tool, id);
        assert!(stage.fix.is_some(), "{id}");
    }
}
