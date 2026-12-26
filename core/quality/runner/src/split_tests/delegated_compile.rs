use super::delegated::{Files, Source};

struct Compiler {
    foreign: &'static str,
    owned: &'static str,
    source: Source,
}

const fn typechecked(id: &'static str, file: &'static str, text: &'static str) -> Source {
    Source {
        capability: "typecheck",
        file,
        id,
        text,
    }
}

const LINES: &str = "abcdefghij\nabcdefghij\nabcdefghij\nabcdefghij\n";

const COMPILERS: [Compiler; 6] = [
    Compiler {
        foreign: "src/gen.f90:3:7: error: No explicit type declared for 'y'\n",
        owned: "src/a.f90:3:7: error: No explicit type declared for 'y'\nerror: Semantic errors in src/a.f90\n",
        source: typechecked("flang", "src/a.f90", LINES),
    },
    Compiler {
        foreign: "{\"version\":\"1.1\",\"span\":{\"file\":\"src/Gen.hs\",\"start\":{\"line\":4,\"column\":9},\"end\":{\"line\":4,\"column\":10}},\"severity\":\"Error\",\"code\":88464,\"message\":[\"Variable not in scope: y\"]}\n",
        owned: "{\"version\":\"1.1\",\"span\":{\"file\":\"src/A.hs\",\"start\":{\"line\":4,\"column\":9},\"end\":{\"line\":4,\"column\":10}},\"severity\":\"Error\",\"code\":88464,\"message\":[\"Variable not in scope: y\"]}\n",
        source: typechecked("ghc", "src/A.hs", LINES),
    },
    Compiler {
        foreign: "src/gen.d:4:9: Error: undefined identifier `y`\n",
        owned: "src/a.d:4:9: Error: undefined identifier `y`\n",
        source: typechecked("ldc", "src/a.d", LINES),
    },
    Compiler {
        foreign: "File \"src/gen.ml\", line 4, characters 8-9:\nError: Unbound value y\n",
        owned: "File \"src/a.ml\", line 4, characters 8-9:\nError: Unbound value y\n",
        source: typechecked("ocaml", "src/a.ml", LINES),
    },
    Compiler {
        foreign: "src/gen.swift:4:9: error: cannot find 'y' in scope\n",
        owned: "src/a.swift:4:9: error: cannot find 'y' in scope\n",
        source: typechecked("swiftc", "src/a.swift", LINES),
    },
    Compiler {
        foreign: "src/gen.zig:4:9: error: use of undeclared identifier 'y'\n",
        owned: "src/a.zig:4:9: error: use of undeclared identifier 'y'\n",
        source: typechecked("zig", "src/a.zig", LINES),
    },
];

const CLANG: Source = typechecked("clang_syntax", "src/a.c", "x\n");
const NVCC: Source = typechecked("nvcc_syntax", "src/a.cu", "x\n");
const TSC: Source = typechecked("tsc", "src/a.ts", "export const n: number = 'x';\n");

const CLANG_EXIT: &str = "dx-clang-syntax/up/exit";
const CLANG_DRIVER: &str = "dx-clang-syntax/up/driver";
const COMPILE_EXIT: &str = "dx-compile-check/up/exit";
const NVCC_EXIT: &str = "dx-nvcc-syntax/up/exit";
const TSC_EXIT: &str = "dx-tsc/exit/0";

#[test]
fn a_compile_check_is_clean_or_reports_the_errors_of_its_source() {
    for Compiler { owned, source, .. } in &COMPILERS {
        let clean = source.found(&[("up.log", "")], &[(COMPILE_EXIT, "0\n")]);
        assert_eq!(clean, [], "{}", source.id);
        let dirty = source.found(&[("up.log", owned)], &[(COMPILE_EXIT, "1\n")]);
        let paths: Vec<&str> = dirty.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(paths, [source.file], "{}", source.id);
    }
}

#[test]
fn a_failed_compile_check_without_an_owned_error_is_never_clean() {
    for Compiler {
        foreign, source, ..
    } in &COMPILERS
    {
        let id = source.id;
        let cases: [(&str, Files<'_>, &str); 3] = [
            ("", &[], "exit status"),
            ("", &[(COMPILE_EXIT, "1")], "exit 1"),
            (foreign, &[(COMPILE_EXIT, "1")], id),
        ];
        for (log, files, needle) in cases {
            let error = source.refused(&[("up.log", log)], files);
            assert!(error.contains(needle), "{id}: {error}");
        }
        let error = source.without_a_report();
        assert!(
            error.contains("requires upstream diagnostics"),
            "{id}: {error}"
        );
    }
}

#[test]
fn clang_syntax_reads_clean_and_dirty_logs() {
    let clean = CLANG.found(
        &[("up.log", "")],
        &[(CLANG_EXIT, "0\n"), (CLANG_DRIVER, "gnu")],
    );
    assert_eq!(clean, []);
    let dirty = CLANG.found(
        &[("up.log", "src/a.c:1:1: error: unknown type name 'x'\n")],
        &[(CLANG_EXIT, "1\n"), (CLANG_DRIVER, "gnu")],
    );
    assert_eq!(dirty.len(), 1);
}

#[test]
fn clang_syntax_parses_an_msvc_log_by_driver() {
    let found = CLANG.found(
        &[(
            "up.log",
            "a.cpp\nsrc/a.c(1,1): error C2065: 'x': undeclared identifier\n",
        )],
        &[(CLANG_EXIT, "2\n"), (CLANG_DRIVER, "msvc\n")],
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].rule_id, "C2065");
}

#[test]
fn clang_syntax_needs_its_exit_status_and_a_known_driver() {
    let cases: [(&[(&str, &str)], &str); 4] = [
        (&[(CLANG_EXIT, "0\n")], "compiler driver"),
        (&[(CLANG_EXIT, "0\n"), (CLANG_DRIVER, "watcom")], "watcom"),
        (&[(CLANG_DRIVER, "gnu")], "exit status"),
        (&[(CLANG_EXIT, "1"), (CLANG_DRIVER, "gnu")], "exit 1"),
    ];
    for (files, needle) in cases {
        let error = CLANG.refused(&[("up.log", "")], files);
        assert!(error.contains(needle), "{error}");
    }
    let error = CLANG.without_a_report();
    assert!(error.contains("requires upstream diagnostics"), "{error}");
}

#[test]
fn nvcc_syntax_reads_clean_and_dirty_logs() {
    let clean = NVCC.found(&[("up.log", "")], &[(NVCC_EXIT, "0\n")]);
    assert_eq!(clean, []);
    let dirty = NVCC.found(
        &[(
            "up.log",
            "src/a.cu(1): error: identifier \"x\" is undefined\n",
        )],
        &[(NVCC_EXIT, "1\n")],
    );
    assert_eq!(dirty.len(), 1);
}

#[test]
fn nvcc_syntax_is_never_clean_without_its_exit_status() {
    let cases: [(&[(&str, &str)], &str); 2] =
        [(&[], "exit status"), (&[(NVCC_EXIT, "1")], "exit 1")];
    for (files, needle) in cases {
        let error = NVCC.refused(&[("up.log", "")], files);
        assert!(error.contains(needle), "{error}");
    }
    let error = NVCC.without_a_report();
    assert!(error.contains("requires upstream diagnostics"), "{error}");
}

#[test]
fn tsc_is_clean_on_exit_zero_and_reports_owned_findings() {
    let clean = TSC.found(&[("up.log", "")], &[(TSC_EXIT, "0")]);
    assert_eq!(clean, []);
    let dirty = TSC.found(
        &[(
            "up.log",
            "src/a.ts(1,14): error TS2322: Type 'string' is not assignable to type 'number'.\n",
        )],
        &[(TSC_EXIT, "2\n")],
    );
    assert_eq!(dirty.len(), 1);
    assert_eq!(dirty[0].path, "src/a.ts");
    assert_eq!(dirty[0].rule_id, "TS2322");
}

#[test]
fn tsc_never_reports_a_failing_project_clean() {
    for log in [
        "lib/dep.ts(3,1): error TS2322: Type 'string' is not assignable to type 'number'.\n",
        "error TS18003: No inputs were found in config file.\n",
        "",
    ] {
        let error = TSC.refused(&[("up.log", log)], &[(TSC_EXIT, "2")]);
        assert!(error.contains("tsc"), "{log}: {error}");
    }
}

#[test]
fn tsc_leaves_the_error_of_a_checked_dependency_to_its_own_target() {
    let dep = "lib/dep.ts(3,1): error TS2322: Type 'string' is not assignable to type 'number'.\n";
    let other = "lib/other.ts(1,1): error TS2304: Cannot find name 'x'.\n";
    let files = [
        (TSC_EXIT, "2\n"),
        ("dx-tsc/dep_sources", "lib/dep.ts\nlib/more.ts\n"),
    ];
    assert_eq!(TSC.found(&[("up.log", dep)], &files), []);
    let error = TSC.refused(&[("up.log", &format!("{dep}{other}"))], &files);
    assert!(error.contains("lib/other.ts(1,1)"), "{error}");
}

#[test]
fn tsc_needs_its_exit_status_and_its_log() {
    let cases: [&[(&str, &str)]; 2] = [&[], &[(TSC_EXIT, "oops")]];
    for files in cases {
        let error = TSC.refused(&[("up.log", "")], files);
        assert!(error.contains("exit status"), "{error}");
    }
    let error = TSC.without_a_report();
    assert!(error.contains("diagnostics"), "{error}");
}
