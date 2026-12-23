use super::delegated::Source;

const ROSLYN: Source = Source {
    capability: "lint",
    file: "src/a.cs",
    id: "roslyn",
    text: "a\nb\nc\n",
};
const CSC: Source = Source {
    capability: "typecheck",
    id: "csc",
    ..ROSLYN
};
const FSC: Source = Source {
    capability: "typecheck",
    file: "src/a.fs",
    id: "fsc",
    text: "a\nb\nc\n",
};
const ERLC: Source = Source {
    capability: "typecheck",
    file: "src/a.erl",
    id: "erlc",
    text: "-module(a).\n\n\n\n    f(X) -> ok.\n",
};
const ELIXIRC: Source = Source {
    capability: "typecheck",
    file: "lib/a.ex",
    id: "elixirc",
    text: "defmodule A do\n  def f(x), do: :ok\nend\n",
};

const NET8: &str = "net8.0.sarif";
const NET10: &str = "net10.0.sarif";
const NET8_EXIT: &str = "dx-roslyn/net8.0/exit";
const NET10_EXIT: &str = "dx-roslyn/net10.0/exit";
const BOTH_PASSED: [(&str, &str); 2] = [(NET8_EXIT, "0"), (NET10_EXIT, "0")];

const FSC_ERROR: &str = "/work/root/src/a.fs(2,1): error FS0001: boom\n";
const ERLC_LOG: &str = "src/a.erl:5:9: Warning: variable 'X' is unused\n";
const ELIXIRC_LOG: &str = "    warning: variable \"x\" is unused (if the variable is not meant to be used, prefix it with an underscore)\n    \u{2502}\n  2 \u{2502}   def f(x), do: :ok\n    \u{2502}         ~\n    \u{2502}\n    \u{2514}\u{2500} lib/a.ex:2:9: A.f/1\n";

fn sarif(results: &[String]) -> String {
    format!(
        r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"csc"}}}},"results":[{}]}}]}}"#,
        results.join(",")
    )
}

fn finding(rule: &str, line: u32, message: &str) -> String {
    format!(
        r#"{{"ruleId":"{rule}","level":"warning","message":{{"text":"{message}"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"src/a.cs"}},"region":{{"startLine":{line},"startColumn":1,"endLine":{line},"endColumn":2}}}}}}]}}"#
    )
}

fn removable(labels: &[&str]) -> String {
    let results: Vec<String> = labels
        .iter()
        .map(|label| {
            format!(
                r#"{{"ruleId":"RT0001","level":"warning","message":{{"text":"Reference {label} can be removed"}}}}"#
            )
        })
        .collect();
    sarif(&results)
}

#[test]
fn roslyn_fails_without_a_usable_csc_exit_status() {
    let clean = sarif(&[]);
    let cases: [(&[(&str, &str)], &str); 3] = [
        (&[], "csc exit status"),
        (&[(NET8_EXIT, "oops")], "csc exit status"),
        (&[(NET8_EXIT, "1\r\n")], "csc exit 1"),
    ];
    for (files, needle) in cases {
        let error = ROSLYN.refused(&[(NET8, &clean)], files);
        assert!(error.contains(needle), "{error}");
    }
}

#[test]
fn roslyn_reports_a_finding_shared_by_every_framework_once() {
    let shared = sarif(&[finding("CA1822", 1, "shared")]);
    let found = ROSLYN.found(&[(NET8, &shared), (NET10, &shared)], &BOTH_PASSED);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].message, "shared");
}

#[test]
fn roslyn_marks_a_finding_with_the_frameworks_that_report_it() {
    let net8 = sarif(&[
        finding("CA1822", 1, "shared"),
        finding("CA1822", 2, "only net8"),
    ]);
    let net10 = sarif(&[finding("CA1822", 1, "shared")]);
    let found = ROSLYN.found(&[(NET8, &net8), (NET10, &net10)], &BOTH_PASSED);
    let mut messages: Vec<&str> = found.iter().map(|item| item.message.as_str()).collect();
    messages.sort_unstable();
    assert_eq!(messages, ["only net8 [net8.0]", "shared"]);
}

#[test]
fn one_clean_framework_never_hides_another_that_failed() {
    let clean = sarif(&[]);
    let cases: [(&str, &[(&str, &str)], &str); 3] = [
        (&clean, &[(NET8_EXIT, "0")], "exit status for net10.0"),
        (&clean, &[(NET8_EXIT, "1"), (NET10_EXIT, "0")], "csc exit 1"),
        ("{<error", &BOTH_PASSED, "roslyn"),
    ];
    for (net8, files, needle) in cases {
        let error = ROSLYN.refused(&[(NET8, net8), (NET10, &clean)], files);
        assert!(error.contains(needle), "{error}");
    }
}

#[test]
fn roslyn_reports_an_unused_dependency_only_when_every_framework_agrees() {
    let net8 = removable(&["//p:gone", "//p:partly"]);
    let net10 = removable(&["//p:gone"]);
    let map = r#"{"package":"p","target":"app","deps":[{"label":"//p:gone","refs":["gone.dll"]},{"label":"//p:partly","refs":["partly.dll"]}]}"#;
    let found = ROSLYN.found(
        &[(NET8, &net8), (NET10, &net10)],
        &[
            (NET8_EXIT, "0"),
            (NET10_EXIT, "0"),
            ("dx-roslyn/net8.0/deps.json", map),
            ("dx-roslyn/net10.0/deps.json", map),
        ],
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path, "");
    assert_eq!(found[0].rule_id, "RT0001");
    let dep = found[0].build_dep.as_ref().unwrap();
    assert_eq!(
        (&*dep.package, &*dep.target, &*dep.dependency),
        ("p", "app", "gone")
    );
}

#[test]
fn csc_keeps_compiler_diagnostics_and_drops_analyzers() {
    let report = sarif(&[
        finding("CS0029", 1, "cannot convert"),
        finding("CA1822", 2, "static"),
    ]);
    let found = CSC.found(&[(NET8, &report)], &[(NET8_EXIT, "0")]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].message, "cannot convert");
    let error = CSC.refused(&[(NET8, &sarif(&[]))], &[]);
    assert!(error.contains("csc exit status"), "{error}");
}

#[test]
fn fsc_reports_the_error_of_every_framework_once() {
    let one = FSC.found(
        &[("net10.0.log", FSC_ERROR)],
        &[("dx-fsc/net10.0/exit", "1")],
    );
    let both = FSC.found(
        &[("net8.0.log", FSC_ERROR), ("net10.0.log", FSC_ERROR)],
        &[("dx-fsc/net8.0/exit", "1"), ("dx-fsc/net10.0/exit", "1")],
    );
    for found in [one, both] {
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].rule_id, "FS0001");
        assert_eq!(found[0].path, "src/a.fs");
    }
}

#[test]
fn fsc_fails_without_an_exit_status_or_on_a_silent_failure() {
    let missing = FSC.refused(&[("net10.0.log", "")], &[]);
    assert!(missing.contains("fsc exit status"), "{missing}");
    let silent = FSC.refused(
        &[("net8.0.log", FSC_ERROR), ("net10.0.log", "")],
        &[("dx-fsc/net8.0/exit", "1"), ("dx-fsc/net10.0/exit", "1")],
    );
    assert!(silent.contains("fsc"), "{silent}");
}

#[test]
fn the_beam_compilers_report_warnings_and_need_their_exit_status() {
    for (source, log, exit, message, status) in [
        (
            &ERLC,
            ERLC_LOG,
            "dx-erlc/beam_files/exit",
            "variable 'X' is unused",
            "erlc exit status",
        ),
        (
            &ELIXIRC,
            ELIXIRC_LOG,
            "dx-elixirc/beam_files/exit",
            "variable \"x\" is unused",
            "elixirc exit status",
        ),
    ] {
        let logs = [("beam_files.log", log)];
        let found = source.found(&logs, &[(exit, "0")]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.starts_with(message), "{found:?}");
        assert_eq!(found[0].path, source.file);
        let error = source.refused(&logs, &[]);
        assert!(error.contains(status), "{error}");
    }
}
