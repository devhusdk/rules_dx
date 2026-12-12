use super::must_not_spawn;
use crate::real::RealTool;
use crate::real::real_fixtures::{backend_for, delegated_tool, plain_tool, single, upstream_file};
use std::path::Path;

const COMPILE_CHECK_SOURCE: &str = "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij\n";

const COMPILE_CHECK_CASES: [(&str, &str, &str, &str); 6] = [
    (
        "flang",
        "src/a.f90",
        "src/a.f90:3:7: error: No explicit type declared for 'y'\nerror: Semantic errors in src/a.f90\n",
        "src/gen.f90:3:7: error: No explicit type declared for 'y'\n",
    ),
    (
        "ghc",
        "src/A.hs",
        "{\"version\":\"1.1\",\"span\":{\"file\":\"src/A.hs\",\"start\":{\"line\":4,\"column\":9},\"end\":{\"line\":4,\"column\":10}},\"severity\":\"Error\",\"code\":88464,\"message\":[\"Variable not in scope: y\"]}\n",
        "{\"version\":\"1.1\",\"span\":{\"file\":\"src/Gen.hs\",\"start\":{\"line\":4,\"column\":9},\"end\":{\"line\":4,\"column\":10}},\"severity\":\"Error\",\"code\":88464,\"message\":[\"Variable not in scope: y\"]}\n",
    ),
    (
        "ldc",
        "src/a.d",
        "src/a.d:4:9: Error: undefined identifier `y`\n",
        "src/gen.d:4:9: Error: undefined identifier `y`\n",
    ),
    (
        "ocaml",
        "src/a.ml",
        "File \"src/a.ml\", line 4, characters 8-9:\nError: Unbound value y\n",
        "File \"src/gen.ml\", line 4, characters 8-9:\nError: Unbound value y\n",
    ),
    (
        "swiftc",
        "src/a.swift",
        "src/a.swift:4:9: error: cannot find 'y' in scope\n",
        "src/gen.swift:4:9: error: cannot find 'y' in scope\n",
    ),
    (
        "zig",
        "src/a.zig",
        "src/a.zig:4:9: error: use of undeclared identifier 'y'\n",
        "src/gen.zig:4:9: error: use of undeclared identifier 'y'\n",
    ),
];

const TSC_SOURCE: &str = "export const n: number = 'x';\n";

const TSC_OWNED: &str =
    "src/a.ts(1,14): error TS2322: Type 'string' is not assignable to type 'number'.\n";

fn clang_syntax_tool(log: &Path, exit: Option<&str>) -> RealTool {
    clang_syntax_driver_tool(log, exit, Some("gnu"))
}

fn clang_syntax_driver_tool(log: &Path, exit: Option<&str>, driver: Option<&str>) -> RealTool {
    let stem = log
        .file_stem()
        .and_then(|item| item.to_str())
        .expect("stem");
    let mut tool = delegated_tool(log.to_path_buf());
    if let Some(text) = exit {
        tool.tool_files.push((
            format!("dx-clang-syntax/{stem}/exit"),
            text.as_bytes().to_vec(),
        ));
    }
    if let Some(text) = driver {
        tool.tool_files.push((
            format!("dx-clang-syntax/{stem}/driver"),
            text.as_bytes().to_vec(),
        ));
    }
    tool
}
fn nvcc_syntax_tool(log: &Path, exit: Option<&str>) -> RealTool {
    let stem = log
        .file_stem()
        .and_then(|item| item.to_str())
        .expect("stem");
    let mut tool = delegated_tool(log.to_path_buf());
    tool.tool_files = exit
        .map(|text| {
            vec![(
                format!("dx-nvcc-syntax/{stem}/exit"),
                text.as_bytes().to_vec(),
            )]
        })
        .unwrap_or_default();
    tool
}

fn compile_check_tool(tool_id: &str, log: &Path, exit: Option<&str>) -> RealTool {
    let stem = log
        .file_stem()
        .and_then(|item| item.to_str())
        .expect("stem");
    let mut tool = delegated_tool(log.to_path_buf());
    tool.tool_files = exit
        .map(|text| {
            vec![(
                format!("dx-compile-check/{stem}/exit"),
                text.as_bytes().to_vec(),
            )]
        })
        .unwrap_or_default();
    let _: &str = tool_id;
    tool
}

#[test]
fn delegated_compile_check_reads_clean_and_owned_errors() {
    for (tool_id, path, owned, _) in COMPILE_CHECK_CASES {
        let clean = upstream_file(tool_id, "");
        let found = backend_for(
            tool_id,
            compile_check_tool(tool_id, clean.path(), Some("0\n")),
            must_not_spawn,
        )
        .diagnose(tool_id, "typecheck", &single(path, COMPILE_CHECK_SOURCE))
        .expect("clean");
        assert!(found.is_empty(), "{tool_id}");

        let dirty = upstream_file(tool_id, owned);
        let dirty_found = backend_for(
            tool_id,
            compile_check_tool(tool_id, dirty.path(), Some("1\n")),
            must_not_spawn,
        )
        .diagnose(tool_id, "typecheck", &single(path, COMPILE_CHECK_SOURCE))
        .expect("dirty");
        assert_eq!(dirty_found.len(), 1, "{tool_id}");
        assert_eq!(dirty_found[0].path, path);
    }
}

#[test]
fn delegated_compile_check_fails_closed() {
    for (tool_id, path, _, foreign) in COMPILE_CHECK_CASES {
        let empty = upstream_file(tool_id, "");
        let foreign_log = upstream_file(tool_id, foreign);
        for (tool, needle) in [
            (
                compile_check_tool(tool_id, empty.path(), None),
                "exit status",
            ),
            (
                compile_check_tool(tool_id, empty.path(), Some("1")),
                "exit 1",
            ),
            (
                compile_check_tool(tool_id, foreign_log.path(), Some("1")),
                tool_id,
            ),
        ] {
            let error = backend_for(tool_id, tool, must_not_spawn)
                .diagnose(tool_id, "typecheck", &single(path, COMPILE_CHECK_SOURCE))
                .expect_err("fail closed");
            assert!(error.to_string().contains(needle), "{tool_id}: {error}");
        }
        let error = backend_for(tool_id, plain_tool(), must_not_spawn)
            .diagnose(tool_id, "typecheck", &single(path, COMPILE_CHECK_SOURCE))
            .expect_err("no upstream");
        assert!(error.to_string().contains("requires upstream diagnostics"));
    }
}

fn tsc_tool(report: &Path, exit: Option<&str>) -> RealTool {
    let mut tool = delegated_tool(report.to_path_buf());
    tool.tool_files = exit
        .map(|text| vec![("dx-tsc/exit/0".to_owned(), text.as_bytes().to_vec())])
        .unwrap_or_default();
    tool
}

#[test]
fn delegated_clang_syntax_reads_clean_and_dirty_logs() {
    let clean = upstream_file("clang_syntax", "");
    let backend = backend_for(
        "clang_syntax",
        clang_syntax_tool(clean.path(), Some("0\n")),
        must_not_spawn,
    );
    let found = backend
        .diagnose("clang_syntax", "typecheck", &single("src/a.c", "x\n"))
        .expect("clean");
    assert_eq!(found, []);

    let dirty = upstream_file(
        "clang_syntax",
        "src/a.c:1:1: error: unknown type name 'x'\n",
    );
    let dirty_backend = backend_for(
        "clang_syntax",
        clang_syntax_tool(dirty.path(), Some("1\n")),
        must_not_spawn,
    );
    let dirty_found = dirty_backend
        .diagnose("clang_syntax", "typecheck", &single("src/a.c", "x\n"))
        .expect("dirty");
    assert_eq!(dirty_found.len(), 1);
}

#[test]
fn delegated_clang_syntax_parses_an_msvc_log_by_driver() {
    let log = upstream_file(
        "clang_syntax",
        "a.cpp\nsrc/a.c(1,1): error C2065: 'x': undeclared identifier\n",
    );
    let found = backend_for(
        "clang_syntax",
        clang_syntax_driver_tool(log.path(), Some("2\n"), Some("msvc\n")),
        must_not_spawn,
    )
    .diagnose("clang_syntax", "typecheck", &single("src/a.c", "x\n"))
    .expect("msvc");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].rule_id, "C2065");
}

#[test]
fn delegated_clang_syntax_needs_a_known_driver() {
    let log = upstream_file("clang_syntax", "");
    for (driver, needle) in [(None, "compiler driver"), (Some("watcom"), "watcom")] {
        let error = backend_for(
            "clang_syntax",
            clang_syntax_driver_tool(log.path(), Some("0\n"), driver),
            must_not_spawn,
        )
        .diagnose("clang_syntax", "typecheck", &single("src/a.c", "x\n"))
        .expect_err("driver");
        assert!(error.to_string().contains(needle), "{error}");
    }
}

#[test]
fn delegated_clang_syntax_fails_closed() {
    let log = upstream_file("clang_syntax", "");
    for (tool, needle) in [
        (clang_syntax_tool(log.path(), None), "exit status"),
        (clang_syntax_tool(log.path(), Some("1")), "exit 1"),
    ] {
        let error = backend_for("clang_syntax", tool, must_not_spawn)
            .diagnose("clang_syntax", "typecheck", &single("src/a.c", "x\n"))
            .expect_err("fail closed");
        assert!(error.to_string().contains(needle), "{error}");
    }
    let error = backend_for("clang_syntax", plain_tool(), must_not_spawn)
        .diagnose("clang_syntax", "typecheck", &single("src/a.c", "x\n"))
        .expect_err("no upstream");
    assert!(error.to_string().contains("requires upstream diagnostics"));
}

#[test]
fn delegated_nvcc_syntax_reads_clean_and_dirty_logs() {
    let clean = upstream_file("nvcc_syntax", "");
    let backend = backend_for(
        "nvcc_syntax",
        nvcc_syntax_tool(clean.path(), Some("0\n")),
        must_not_spawn,
    );
    let found = backend
        .diagnose("nvcc_syntax", "typecheck", &single("src/a.cu", "x\n"))
        .expect("clean");
    assert_eq!(found, []);

    let dirty = upstream_file(
        "nvcc_syntax",
        "src/a.cu(1): error: identifier \"x\" is undefined\n",
    );
    let dirty_backend = backend_for(
        "nvcc_syntax",
        nvcc_syntax_tool(dirty.path(), Some("1\n")),
        must_not_spawn,
    );
    let dirty_found = dirty_backend
        .diagnose("nvcc_syntax", "typecheck", &single("src/a.cu", "x\n"))
        .expect("dirty");
    assert_eq!(dirty_found.len(), 1);
}

#[test]
fn delegated_nvcc_syntax_fails_closed() {
    let log = upstream_file("nvcc_syntax", "");
    for (tool, needle) in [
        (nvcc_syntax_tool(log.path(), None), "exit status"),
        (nvcc_syntax_tool(log.path(), Some("1")), "exit 1"),
    ] {
        let error = backend_for("nvcc_syntax", tool, must_not_spawn)
            .diagnose("nvcc_syntax", "typecheck", &single("src/a.cu", "x\n"))
            .expect_err("fail closed");
        assert!(error.to_string().contains(needle), "{error}");
    }
    let error = backend_for("nvcc_syntax", plain_tool(), must_not_spawn)
        .diagnose("nvcc_syntax", "typecheck", &single("src/a.cu", "x\n"))
        .expect_err("no upstream");
    assert!(error.to_string().contains("requires upstream diagnostics"));
}

#[test]
fn delegated_tsc_is_clean_on_exit_zero_and_reports_owned_findings() {
    let clean = upstream_file("tsc", "");
    let findings = backend_for("tsc", tsc_tool(clean.path(), Some("0")), must_not_spawn)
        .diagnose("tsc", "typecheck", &single("src/a.ts", TSC_SOURCE))
        .expect("clean");
    assert_eq!(findings, []);
    let dirty = upstream_file("tsc", TSC_OWNED);
    let dirty_findings = backend_for("tsc", tsc_tool(dirty.path(), Some("2\n")), must_not_spawn)
        .diagnose("tsc", "typecheck", &single("src/a.ts", TSC_SOURCE))
        .expect("findings");
    assert_eq!(dirty_findings.len(), 1);
    assert_eq!(dirty_findings[0].path, "src/a.ts");
    assert_eq!(dirty_findings[0].rule_id, "TS2322");
}

#[test]
fn delegated_tsc_never_reports_a_failing_project_clean() {
    let dependency_only = upstream_file(
        "tsc",
        "lib/dep.ts(3,1): error TS2322: Type 'string' is not assignable to type 'number'.\n",
    );
    let global = upstream_file(
        "tsc",
        "error TS18003: No inputs were found in config file.\n",
    );
    let silent = upstream_file("tsc", "");
    for report in [&dependency_only, &global, &silent] {
        let result = backend_for("tsc", tsc_tool(report.path(), Some("2")), must_not_spawn)
            .diagnose("tsc", "typecheck", &single("src/a.ts", TSC_SOURCE));
        assert!(result.is_err(), "{result:?}");
    }
}

#[test]
fn delegated_tsc_fails_closed_without_its_inputs() {
    for exit in [None, Some("oops")] {
        let report = upstream_file("tsc", "");
        let error = backend_for("tsc", tsc_tool(report.path(), exit), must_not_spawn)
            .diagnose("tsc", "typecheck", &single("src/a.ts", TSC_SOURCE))
            .expect_err("missing exit status");
        assert!(error.to_string().contains("exit status"), "{error}");
    }
    let mut tool = tsc_tool(Path::new(""), Some("0"));
    tool.upstream_diagnostics.clear();
    let error = backend_for("tsc", tool, must_not_spawn)
        .diagnose("tsc", "typecheck", &single("src/a.ts", TSC_SOURCE))
        .expect_err("missing diagnostics");
    assert!(error.to_string().contains("diagnostics"), "{error}");
}
