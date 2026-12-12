use super::dotnet_beam::{roslyn_pivots, roslyn_sarif};
use super::must_not_spawn;
use crate::real::delegated;
use crate::real::real_fixtures::{backend_for, delegated_tool, json_escape, single, upstream_file};
use std::path::PathBuf;

const JAVAC_SOURCE: &str = "class A {\n  int f() { return \"s\"; }\n}\n";

const KOTLINC_SOURCE: &str = "fun f(): Int {\n  return \"s\"\n}\n";

const SCALAC_SOURCE: &str = "object A { val n: Int = \"s\" }\n";

fn javac_log(exit: i32, file: &str) -> String {
    let diagnostics = if exit == 0i32 {
        String::new()
    } else {
        format!(
            r#"{{"file":"{file}","line":2,"column":22,"severity":"error","code":"compiler.err.prob.found.req","message":"incompatible types"}}"#,
            file = json_escape(file)
        )
    };
    format!(r#"{{"tool":"javac","exit":{exit},"diagnostics":[{diagnostics}]}}"#)
}

#[test]
fn delegated_javac_is_clean_and_reports_owned_errors() {
    let clean = upstream_file("javac", &javac_log(0, ""));
    let findings = backend_for(
        "javac",
        delegated_tool(clean.path().to_path_buf()),
        must_not_spawn,
    )
    .diagnose("javac", "typecheck", &single("j/A.java", JAVAC_SOURCE))
    .expect("clean");
    assert_eq!(findings, []);
    let dirty = upstream_file("javac", &javac_log(1, "j/A.java"));
    let dirty_findings = backend_for(
        "javac",
        delegated_tool(dirty.path().to_path_buf()),
        must_not_spawn,
    )
    .diagnose("javac", "typecheck", &single("j/A.java", JAVAC_SOURCE))
    .expect("findings");
    assert_eq!(dirty_findings.len(), 1);
    assert_eq!(dirty_findings[0].path, "j/A.java");
    assert_eq!(dirty_findings[0].rule_id, "compiler.err.prob.found.req");
}

#[test]
fn delegated_javac_never_reports_a_failing_target_clean() {
    let generated = upstream_file("javac", &javac_log(1, "bazel-out/k8/bin/j/Gen.java"));
    let result = backend_for(
        "javac",
        delegated_tool(generated.path().to_path_buf()),
        must_not_spawn,
    )
    .diagnose("javac", "typecheck", &single("j/A.java", JAVAC_SOURCE));
    assert!(result.is_err(), "{result:?}");
}

#[test]
fn delegated_javac_fails_closed_without_its_log() {
    let mut tool = delegated_tool(PathBuf::new());
    tool.upstream_diagnostics.clear();
    let error = backend_for("javac", tool, must_not_spawn)
        .diagnose("javac", "typecheck", &single("j/A.java", JAVAC_SOURCE))
        .expect_err("missing log");
    assert!(error.to_string().contains("check log"), "{error}");
}

fn kotlinc_log(exit: i32, file: &str) -> String {
    let diagnostics = if exit == 0i32 {
        String::new()
    } else {
        format!(
            r#"{{"file":"{file}","line":2,"column":10,"severity":"error","code":"RETURN_TYPE_MISMATCH","message":"type mismatch"}}"#,
            file = json_escape(file)
        )
    };
    format!(r#"{{"tool":"kotlinc","exit":{exit},"diagnostics":[{diagnostics}]}}"#)
}

#[test]
fn delegated_kotlinc_is_clean_and_reports_owned_errors() {
    let clean = upstream_file("kotlinc", &kotlinc_log(0, ""));
    let findings = backend_for(
        "kotlinc",
        delegated_tool(clean.path().to_path_buf()),
        must_not_spawn,
    )
    .diagnose("kotlinc", "typecheck", &single("k/A.kt", KOTLINC_SOURCE))
    .expect("clean");
    assert_eq!(findings, []);
    let dirty = upstream_file("kotlinc", &kotlinc_log(1, "k/A.kt"));
    let dirty_findings = backend_for(
        "kotlinc",
        delegated_tool(dirty.path().to_path_buf()),
        must_not_spawn,
    )
    .diagnose("kotlinc", "typecheck", &single("k/A.kt", KOTLINC_SOURCE))
    .expect("findings");
    assert_eq!(dirty_findings.len(), 1);
    assert_eq!(dirty_findings[0].path, "k/A.kt");
    assert_eq!(dirty_findings[0].rule_id, "RETURN_TYPE_MISMATCH");
}

#[test]
fn delegated_kotlinc_never_reports_a_failing_target_clean() {
    let generated = upstream_file("kotlinc", &kotlinc_log(1, "bazel-out/k8/bin/k/Gen.kt"));
    let result = backend_for(
        "kotlinc",
        delegated_tool(generated.path().to_path_buf()),
        must_not_spawn,
    )
    .diagnose("kotlinc", "typecheck", &single("k/A.kt", KOTLINC_SOURCE));
    assert!(result.is_err(), "{result:?}");
}

#[test]
fn delegated_kotlinc_fails_closed_without_its_log() {
    let mut tool = delegated_tool(PathBuf::new());
    tool.upstream_diagnostics.clear();
    let error = backend_for("kotlinc", tool, must_not_spawn)
        .diagnose("kotlinc", "typecheck", &single("k/A.kt", KOTLINC_SOURCE))
        .expect_err("missing log");
    assert!(error.to_string().contains("check log"), "{error}");
}

fn scalac_log(exit: i32, file: &str) -> String {
    let diagnostics = if exit == 0i32 {
        String::new()
    } else {
        format!(
            r#"{{"file":"{file}","line":1,"column":24,"severity":"error","code":"scalac","message":"type mismatch"}}"#,
            file = json_escape(file)
        )
    };
    format!(r#"{{"tool":"scalac","exit":{exit},"diagnostics":[{diagnostics}]}}"#)
}

#[test]
fn delegated_scalac_is_clean_and_reports_owned_errors() {
    let clean = upstream_file("scalac", &scalac_log(0, ""));
    let findings = backend_for(
        "scalac",
        delegated_tool(clean.path().to_path_buf()),
        must_not_spawn,
    )
    .diagnose("scalac", "typecheck", &single("s/A.scala", SCALAC_SOURCE))
    .expect("clean");
    assert_eq!(findings, []);
    let dirty = upstream_file("scalac", &scalac_log(1, "s/A.scala"));
    let dirty_findings = backend_for(
        "scalac",
        delegated_tool(dirty.path().to_path_buf()),
        must_not_spawn,
    )
    .diagnose("scalac", "typecheck", &single("s/A.scala", SCALAC_SOURCE))
    .expect("findings");
    assert_eq!(dirty_findings.len(), 1);
    assert_eq!(dirty_findings[0].path, "s/A.scala");
    assert_eq!(dirty_findings[0].rule_id, "scalac");
}

#[test]
fn delegated_scalac_reports_every_scala3_unused_warning() {
    let stream = r#"{"tool":"scalac","exit":0,"diagnostics":[{"file":"s/A.scala","line":1,"column":33,"severity":"warning","code":"scalac","message":"unused import"},{"file":"s/A.scala","line":5,"column":9,"severity":"warning","code":"scalac","message":"unused local definition"}]}"#;
    let log = upstream_file("scalac", stream);
    let source = "import scala.collection.mutable.ListBuffer\n\n\n\n    val spare = n\n";
    let findings = backend_for(
        "scalac",
        delegated_tool(log.path().to_path_buf()),
        must_not_spawn,
    )
    .diagnose("scalac", "typecheck", &single("s/A.scala", source))
    .expect("findings");
    let found: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (&*item.rule_id, &*item.message))
        .collect();
    assert_eq!(
        found,
        [
            ("scalac", "unused import"),
            ("scalac", "unused local definition")
        ]
    );
}

#[test]
fn delegated_scalac_never_reports_a_failing_target_clean() {
    let generated = upstream_file("scalac", &scalac_log(1, "bazel-out/k8/bin/s/Gen.scala"));
    let result = backend_for(
        "scalac",
        delegated_tool(generated.path().to_path_buf()),
        must_not_spawn,
    )
    .diagnose("scalac", "typecheck", &single("s/A.scala", SCALAC_SOURCE));
    assert!(result.is_err(), "{result:?}");
}

#[test]
fn delegated_scalac_fails_closed_without_its_log() {
    let mut tool = delegated_tool(PathBuf::new());
    tool.upstream_diagnostics.clear();
    let error = backend_for("scalac", tool, must_not_spawn)
        .diagnose("scalac", "typecheck", &single("s/A.scala", SCALAC_SOURCE))
        .expect_err("missing log");
    assert!(error.to_string().contains("check log"), "{error}");
}

#[test]
fn gotype_reports_findings_and_fails_closed_on_driver_errors() {
    let report = upstream_file(
        "gotype",
        r#"{"p":{"typecheck":[{"posn":"a.txt:1:5","message":"undefined: x"}]}}"#,
    );
    let backend = backend_for(
        "gotype",
        delegated_tool(report.path().to_path_buf()),
        must_not_spawn,
    );
    let found = backend
        .diagnose("gotype", "typecheck", &single("a.txt", "var x = 1\n"))
        .expect("findings");
    assert_eq!(found.len(), 1);
    let failed = upstream_file(
        "gotype",
        r#"{"p":{"typecheck":{"error":"no export data"}}}"#,
    );
    let failed_backend = backend_for(
        "gotype",
        delegated_tool(failed.path().to_path_buf()),
        must_not_spawn,
    );
    let _unused = failed_backend
        .diagnose("gotype", "typecheck", &single("a.txt", "x\n"))
        .unwrap_err();
}

#[test]
fn go_lint_tools_fail_closed_without_exactly_one_report() {
    for tool_id in ["govet", "errcheck"] {
        let mut tool = delegated_tool(PathBuf::new());
        tool.upstream_diagnostics.clear();
        let backend = backend_for(tool_id, tool, must_not_spawn);
        let error = backend
            .diagnose(tool_id, "lint", &single("a.go", "package a\n"))
            .expect_err("no upstream report");
        assert!(
            error.to_string().contains("did not supply it"),
            "{tool_id}: {error}"
        );
    }
}

#[test]
fn rustc_unused_dependency_is_a_diagnostic_without_a_path() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let stream = concat!(
        r#"{"$message_type":"dx_crate_deps","package":"p","target":"lib","crate":"lib","deps":{"serde":"serde"}}"#,
        "\n",
        r#"{"$message_type":"diagnostic","message":"external crate `serde` unused in `lib`: remove the dependency or add `use serde as _;`","code":{"code":"unused_crate_dependencies"},"level":"warning","spans":[],"children":[]}"#,
    );
    let path = scratch.path().join("rustc.json");
    std::fs::write(&path, stream).expect("write");
    let tool = delegated_tool(path);
    for tool_id in ["rustc", "clippy"] {
        let found = delegated::build_dep_diagnostics(tool_id, &tool).expect("diagnostics");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, "");
        assert_eq!(found[0].tool_id, tool_id);
        assert_eq!(found[0].rule_id, "unused_crate_dependencies");
        let dep = found[0].build_dep.as_ref().expect("build dep");
        assert_eq!(
            (&*dep.package, &*dep.target, &*dep.dependency),
            ("p", "lib", "serde")
        );
    }
    assert_eq!(
        delegated::build_dep_diagnostics("shellcheck", &tool).expect("diagnostics"),
        []
    );
}

#[test]
fn scalac_unused_dependency_is_a_diagnostic_without_a_path() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let log = scratch.path().join("lib.json");
    std::fs::write(
        &log,
        r#"{"tool":"scalac","exit":0,"diagnostics":[{"file":"","line":0,"column":0,"severity":"warning","code":"scalac.unused.dep","message":"Target '//p:gone' is specified as a dependency to //p:lib but isn't used"}]}"#,
    )
    .expect("write log");
    let map = scratch.path().join("lib.unused_deps.jsonl");
    std::fs::write(
        &map,
        r#"{"package":"p","target":"lib","label":"//p:lib"}
{"dep":"//p:gone","jars":["gone.jar"]}"#,
    )
    .expect("write map");
    let mut tool = delegated_tool(log);
    tool.upstream_diagnostics.push(map);
    let found = delegated::build_dep_diagnostics("scalac", &tool).expect("diagnostics");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "");
    assert_eq!(found[0].rule_id, "unused_deps");
    let dep = found[0].build_dep.as_ref().expect("build dep");
    assert_eq!(
        (&*dep.package, &*dep.target, &*dep.dependency),
        ("p", "lib", "gone")
    );
    let _unused = tool.upstream_diagnostics.pop();
    assert_eq!(
        delegated::build_dep_diagnostics("scalac", &tool).expect("diagnostics"),
        []
    );
}

#[test]
fn scalac_missing_dependency_is_a_missing_deps_diagnostic() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let log = scratch.path().join("lib.json");
    std::fs::write(
        &log,
        r#"{"tool":"scalac","exit":0,"diagnostics":[{"file":"","line":0,"column":0,"severity":"warning","code":"scalac.missing.dep","message":"Target '//p:far' is used but isn't explicitly declared, please add it to the deps."}]}"#,
    )
    .expect("write log");
    let map = scratch.path().join("lib.unused_deps.jsonl");
    std::fs::write(
        &map,
        r#"{"package":"p","target":"lib","label":"//p:lib"}
{"jar":"far.jar","label":"//p:far"}"#,
    )
    .expect("write map");
    let mut tool = delegated_tool(log);
    tool.upstream_diagnostics.push(map);
    let found = delegated::build_dep_diagnostics("scalac", &tool).expect("diagnostics");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "");
    assert_eq!(found[0].rule_id, "missing_deps");
    let dep = found[0].build_dep.as_ref().expect("build dep");
    assert!(dep.missing);
    assert_eq!(
        (&*dep.package, &*dep.target, &*dep.label),
        ("p", "lib", "//p:far")
    );
}

fn unused_reference_sarif(labels: &[&str]) -> String {
    let results: Vec<String> = labels
        .iter()
        .map(|label| {
            format!(
                r#"{{"ruleId":"RT0001","level":"warning","message":{{"text":"Reference {label} can be removed"}}}}"#
            )
        })
        .collect();
    roslyn_sarif(&results)
}

#[test]
fn roslyn_unused_dependency_is_reported_only_when_every_framework_agrees() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let net8 = unused_reference_sarif(&["//p:gone", "//p:partly"]);
    let net10 = unused_reference_sarif(&["//p:gone"]);
    let mut tool = roslyn_pivots(
        scratch.path(),
        &[("net8.0", &net8, None), ("net10.0", &net10, None)],
    );
    let map = r#"{"package":"p","target":"app","deps":[{"label":"//p:gone","refs":["gone.dll"]},{"label":"//p:partly","refs":["partly.dll"]}]}"#;
    for tfm in ["net8.0", "net10.0"] {
        tool.tool_files.push((
            format!("dx-roslyn/{tfm}/deps.json"),
            map.as_bytes().to_vec(),
        ));
    }
    let found = delegated::build_dep_diagnostics("roslyn", &tool).expect("diagnostics");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "");
    assert_eq!(found[0].rule_id, "RT0001");
    let dep = found[0].build_dep.as_ref().expect("build dep");
    assert_eq!(
        (&*dep.package, &*dep.target, &*dep.dependency),
        ("p", "app", "gone")
    );
}
