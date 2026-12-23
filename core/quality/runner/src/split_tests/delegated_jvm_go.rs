use super::delegated::Source;
use serde_json::json;

struct Compiler {
    column: u32,
    generated: &'static str,
    line: u32,
    rule: &'static str,
    source: Source,
}

const SCALAC: Source = Source {
    capability: "typecheck",
    file: "s/A.scala",
    id: "scalac",
    text: "object A { val n: Int = \"s\" }\n",
};

const COMPILERS: [Compiler; 3] = [
    Compiler {
        column: 22,
        generated: "bazel-out/k8/bin/j/Gen.java",
        line: 2,
        rule: "compiler.err.prob.found.req",
        source: Source {
            capability: "typecheck",
            file: "j/A.java",
            id: "javac",
            text: "class A {\n  int f() { return \"s\"; }\n}\n",
        },
    },
    Compiler {
        column: 10,
        generated: "bazel-out/k8/bin/k/Gen.kt",
        line: 2,
        rule: "RETURN_TYPE_MISMATCH",
        source: Source {
            capability: "typecheck",
            file: "k/A.kt",
            id: "kotlinc",
            text: "fun f(): Int {\n  return \"s\"\n}\n",
        },
    },
    Compiler {
        column: 24,
        generated: "bazel-out/k8/bin/s/Gen.scala",
        line: 1,
        rule: "scalac",
        source: SCALAC,
    },
];

impl Compiler {
    fn clean(&self) -> String {
        json!({"tool": self.source.id, "exit": 0i32, "diagnostics": []}).to_string()
    }

    fn failed(&self, file: &str) -> String {
        json!({
            "tool": self.source.id,
            "exit": 1i32,
            "diagnostics": [{
                "file": file,
                "line": self.line,
                "column": self.column,
                "severity": "error",
                "code": self.rule,
                "message": "incompatible types",
            }],
        })
        .to_string()
    }
}

#[test]
fn the_jvm_compilers_are_clean_or_report_the_errors_of_their_source() {
    for compiler in &COMPILERS {
        let source = &compiler.source;
        let clean = source.found(&[("up.log", &compiler.clean())], &[]);
        assert_eq!(clean, [], "{}", source.id);
        let dirty = source.found(&[("up.log", &compiler.failed(source.file))], &[]);
        assert_eq!(dirty.len(), 1, "{dirty:?}");
        assert_eq!(dirty[0].path, source.file);
        assert_eq!(dirty[0].rule_id, compiler.rule);
    }
}

#[test]
fn a_jvm_target_that_fails_in_a_generated_source_is_never_clean() {
    for compiler in &COMPILERS {
        let log = compiler.failed(compiler.generated);
        let error = compiler.source.refused(&[("up.log", &log)], &[]);
        assert!(error.contains(compiler.source.id), "{error}");
    }
}

#[test]
fn the_jvm_compilers_need_their_check_log() {
    for compiler in &COMPILERS {
        let error = compiler.source.without_a_report();
        assert!(error.contains("check log"), "{error}");
    }
}

#[test]
fn scalac_reports_every_scala3_unused_warning() {
    let source = Source {
        text: "import scala.collection.mutable.ListBuffer\n\n\n\n    val spare = n\n",
        ..SCALAC
    };
    let log = r#"{"tool":"scalac","exit":0,"diagnostics":[{"file":"s/A.scala","line":1,"column":33,"severity":"warning","code":"scalac","message":"unused import"},{"file":"s/A.scala","line":5,"column":9,"severity":"warning","code":"scalac","message":"unused local definition"}]}"#;
    let found = source.found(&[("up.log", log)], &[]);
    let seen: Vec<(&str, &str)> = found
        .iter()
        .map(|item| (&*item.rule_id, &*item.message))
        .collect();
    assert_eq!(
        seen,
        [
            ("scalac", "unused import"),
            ("scalac", "unused local definition")
        ]
    );
}

#[test]
fn gotype_reports_findings_and_fails_on_driver_errors() {
    let source = Source {
        capability: "typecheck",
        file: "a.go",
        id: "gotype",
        text: "var x = 1\n",
    };
    let found = source.found(
        &[(
            "up.log",
            r#"{"p":{"typecheck":[{"posn":"a.go:1:5","message":"undefined: x"}]}}"#,
        )],
        &[],
    );
    assert_eq!(found.len(), 1);
    let error = source.refused(
        &[(
            "up.log",
            r#"{"p":{"typecheck":{"error":"no export data"}}}"#,
        )],
        &[],
    );
    assert!(error.contains("no export data"), "{error}");
}

#[test]
fn the_go_linters_fail_without_their_report() {
    for id in ["govet", "errcheck"] {
        let source = Source {
            capability: "lint",
            file: "a.go",
            id,
            text: "package a\n",
        };
        let error = source.without_a_report();
        assert!(error.contains("did not supply it"), "{id}: {error}");
    }
}

#[test]
fn an_unused_crate_is_a_diagnostic_without_a_path() {
    let log = concat!(
        r#"{"$message_type":"dx_crate_deps","package":"p","target":"lib","crate":"lib","deps":{"serde":"serde"}}"#,
        "\n",
        r#"{"$message_type":"diagnostic","message":"external crate `serde` unused in `lib`: remove the dependency or add `use serde as _;`","code":{"code":"unused_crate_dependencies"},"level":"warning","spans":[],"children":[]}"#,
    );
    for (id, capability) in [("rustc", "typecheck"), ("clippy", "lint")] {
        let source = Source {
            capability,
            file: "src/lib.rs",
            id,
            text: "fn f() {}\n",
        };
        let found = source.found(&[("up.log", log)], &[]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].path, "");
        assert_eq!(found[0].tool_id, id);
        assert_eq!(found[0].rule_id, "unused_crate_dependencies");
        let dep = found[0].build_dep.as_ref().unwrap();
        assert_eq!(
            (&*dep.package, &*dep.target, &*dep.dependency),
            ("p", "lib", "serde")
        );
    }
}

#[test]
fn scalac_reports_unused_and_missing_dependencies_without_a_path() {
    let unused = r#"{"tool":"scalac","exit":0,"diagnostics":[{"file":"","line":0,"column":0,"severity":"warning","code":"scalac.unused.dep","message":"Target '//p:gone' is specified as a dependency to //p:lib but isn't used"}]}"#;
    let missing = r#"{"tool":"scalac","exit":0,"diagnostics":[{"file":"","line":0,"column":0,"severity":"warning","code":"scalac.missing.dep","message":"Target '//p:far' is used but isn't explicitly declared, please add it to the deps."}]}"#;
    let gone = "{\"package\":\"p\",\"target\":\"lib\",\"label\":\"//p:lib\"}\n{\"dep\":\"//p:gone\",\"jars\":[\"gone.jar\"]}";
    let far = "{\"package\":\"p\",\"target\":\"lib\",\"label\":\"//p:lib\"}\n{\"jar\":\"far.jar\",\"label\":\"//p:far\"}";
    let reported = |log: &str, map: &str| {
        let mut deps = SCALAC.found(&[("lib.json", log), ("lib.unused_deps.jsonl", map)], &[]);
        deps.retain(|each| each.build_dep.is_some());
        assert_eq!(deps.len(), 1, "{deps:?}");
        assert_eq!(deps[0].path, "");
        deps[0].clone()
    };
    let extra = reported(unused, gone);
    assert_eq!(extra.rule_id, "unused_deps");
    let extra_dep = extra.build_dep.unwrap();
    assert!(!extra_dep.missing);
    assert_eq!(
        (
            &*extra_dep.package,
            &*extra_dep.target,
            &*extra_dep.dependency
        ),
        ("p", "lib", "gone")
    );
    let absent = reported(missing, far);
    assert_eq!(absent.rule_id, "missing_deps");
    let absent_dep = absent.build_dep.unwrap();
    assert!(absent_dep.missing);
    assert_eq!(
        (
            &*absent_dep.package,
            &*absent_dep.target,
            &*absent_dep.label
        ),
        ("p", "lib", "//p:far")
    );
    let unmapped = SCALAC.found(&[("lib.json", unused)], &[]);
    assert_eq!(unmapped.len(), 1, "{unmapped:?}");
    assert_eq!(unmapped[0].build_dep, None);
}
