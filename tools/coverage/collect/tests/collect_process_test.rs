use dx_testing::{CommandExt as _, assert_exit_code, env_file, read, sidecar_named, write};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const INHERITED: [&str; 20] = [
    "COVERAGE",
    "COVERAGE_DIR",
    "COVERAGE_MANIFEST",
    "COVERAGE_OUTPUT_FILE",
    "DX_CC_LLVM_COV",
    "DX_CC_LLVM_PROFDATA",
    "DX_COVERAGE_CLANG_OBJECTS",
    "DX_COVERAGE_TEST_BINARY",
    "DX_DATA_LLVM_COV",
    "DX_DATA_LLVM_OBJECTS",
    "DX_DATA_LLVM_PROFDATA",
    "GCOV",
    "LLVM_COV",
    "LLVM_PROFDATA",
    "RUST_LLVM_COV",
    "TEST_BINARIES_FOR_LLVM_COV",
    "TEST_EXIT_CODE",
    "TEST_SRCDIR",
    "TEST_UNDECLARED_OUTPUTS_DIR",
    "VERBOSE_COVERAGE",
];

const OBJECT: &str = "bazel-out/k8/bin/app/liba.so";
const RAW_REPORT: &str = "SF:/proc/self/cwd/app/a.c\nDA:1,3\nend_of_record\n";
const REPORT: &str = "SF:app/a.c\nDA:1,3\nend_of_record\n";

struct Reply {
    stdout: &'static str,
    stderr: &'static str,
    exit: i32,
}

const MERGED: Reply = Reply {
    stdout: "",
    stderr: "",
    exit: 0,
};
const EXPORTED: Reply = Reply {
    stdout: RAW_REPORT,
    stderr: "",
    exit: 0,
};
const NOT_MERGED: Reply = Reply {
    stdout: "",
    stderr: "raw profile version mismatch",
    exit: 1,
};
const NO_DATA: Reply = Reply {
    stdout: "",
    stderr: "error: no coverage data found",
    exit: 1,
};
const NOT_EXPORTED: Reply = Reply {
    stdout: "",
    stderr: "malformed coverage data",
    exit: 1,
};

struct Exec {
    coverage: PathBuf,
    root: PathBuf,
    scratch: dx_test_scratch::TempDir,
}

impl Exec {
    fn new(name: &str) -> Self {
        let scratch = dx_test_scratch::tempdir(name);
        let root = scratch.path().join("execroot");
        let coverage = root.join("bazel-out/k8/testlogs/_coverage");
        fs::create_dir_all(&coverage).expect("coverage directory");
        Self {
            coverage,
            root,
            scratch,
        }
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(env_file(program));
        for name in INHERITED {
            let _command = command.env_remove(name);
        }
        let _command = command
            .current_dir(&self.root)
            .env("TEST_TMPDIR", self.temp())
            .env("TEST_WORKSPACE", "_main");
        command
    }

    fn collector(&self) -> Command {
        let mut command = self.command("DX_COLLECT_NATIVE");
        let _command = command
            .arg("collect_native")
            .env("COVERAGE_DIR", &self.coverage)
            .env("ROOT", &self.root);
        command
    }

    fn list_object(&self, command: &mut Command) {
        let list = "bazel-out/k8/bin/app/cli_runtime_objects_list.txt";
        write(&self.root.join(OBJECT), "");
        write(&self.root.join(list), format!("{OBJECT}\napp/missing.so\n"));
        write(&self.root.join("manifest.txt"), format!("{list}\n"));
        let _command = command.env("COVERAGE_MANIFEST", "manifest.txt");
    }

    fn report(&self) -> Option<String> {
        fs::read_to_string(self.coverage.join("coverage.dat")).ok()
    }

    fn temp(&self) -> PathBuf {
        self.scratch.path().join("tmp")
    }

    fn tool(&self, dir: &str, name: &str, reply: &Reply) -> PathBuf {
        sidecar_named(
            &self.scratch.path().join(dir),
            name,
            reply.stdout,
            reply.stderr,
            reply.exit,
        )
    }
}

fn exported_objects(cov: &Path) -> Vec<PathBuf> {
    read(&cov.with_extension("args"))
        .lines()
        .skip_while(|line| !line.starts_with("-path-equivalence"))
        .skip(1)
        .filter(|line| *line != "-object")
        .map(PathBuf::from)
        .collect()
}

fn assert_said(output: &Output, text: &str) {
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains(text), "no {text:?} in:\n{err}");
}

#[test]
fn the_objects_of_a_test_become_one_report() {
    let runfiles = "bazel-out/k8/bin/app/app_test.runfiles";
    let in_runfiles = "bazel-out/k8/bin/app/app_test.runfiles/_main/app/app_test";
    let in_outputs = "bazel-out/k8/bin/app/app_test";
    let tool_runfiles = "bazel-out/k8-exec/bin/tools/collect.runfiles";
    for (runfiles_dir, test) in [
        (Some(runfiles), in_runfiles),
        (Some(runfiles), in_outputs),
        (Some(tool_runfiles), in_outputs),
        (None, in_outputs),
    ] {
        let exec = Exec::new("collect-report-");
        let mut command = exec.collector();
        exec.list_object(&mut command);
        write(&exec.coverage.join("a.profraw"), "raw");
        write(&exec.root.join(test), "test");
        let cov = exec.tool("llvm", "llvm-cov", &EXPORTED);
        let output = command
            .envs(runfiles_dir.map(|dir| ("TEST_SRCDIR", dir)))
            .env("LLVM_COV", &cov)
            .env("LLVM_PROFDATA", exec.tool("llvm", "llvm-profdata", &MERGED))
            .env("RUST_LLVM_COV", "1")
            .env("TEST_BINARY", "app/app_test")
            .run_output()
            .expect("collect_native runs");
        assert_exit_code(&output, 0);
        assert_eq!(exec.report().as_deref(), Some(REPORT));
        assert_eq!(
            exported_objects(&cov),
            [exec.root.join(OBJECT), exec.root.join(test)]
        );
    }
}

#[test]
fn each_llvm_answer_decides_the_report_and_the_exit_code() {
    for (case, has_profile, has_object, merge, export, exit, report, said) in [
        (
            "no profile",
            false,
            true,
            MERGED,
            EXPORTED,
            0,
            Some(""),
            "no .profraw files in",
        ),
        (
            "no object",
            true,
            false,
            MERGED,
            EXPORTED,
            0,
            Some(""),
            "no instrumented objects to export",
        ),
        (
            "no data",
            true,
            true,
            MERGED,
            NO_DATA,
            0,
            Some(""),
            "llvm-cov found no coverage data in",
        ),
        (
            "bad export",
            true,
            true,
            MERGED,
            NOT_EXPORTED,
            1,
            None,
            "llvm-cov export failed:\nmalformed coverage data",
        ),
        (
            "bad merge",
            true,
            true,
            NOT_MERGED,
            EXPORTED,
            1,
            None,
            "raw profile version mismatch",
        ),
    ] {
        let exec = Exec::new("collect-answers-");
        let mut command = exec.collector();
        if has_object {
            exec.list_object(&mut command);
        }
        if has_profile {
            write(&exec.coverage.join("a.profraw"), "raw");
        }
        let output = command
            .env("LLVM_COV", exec.tool("llvm", "llvm-cov", &export))
            .env("LLVM_PROFDATA", exec.tool("llvm", "llvm-profdata", &merge))
            .run_output()
            .expect("collect_native runs");
        assert_exit_code(&output, exit);
        assert_eq!(exec.report().as_deref(), report, "{case}");
        assert_said(&output, said);
    }
}

#[test]
fn a_profile_of_another_llvm_is_read_by_the_tools_that_know_it() {
    for (prefix, listed, exit, report) in [
        ("DX_CC", "", 0, Some(REPORT)),
        ("DX_DATA", "app/helper\n", 0, Some(REPORT)),
        ("DX_DATA", "app/helper\napp/gone\n", 1, None),
    ] {
        let exec = Exec::new("collect-second-llvm-");
        let mut command = exec.collector();
        exec.list_object(&mut command);
        write(&exec.coverage.join("a.profraw"), "raw");
        let runfiles = exec.root.join("app/test.runfiles");
        let helper = runfiles.join("_main/app/helper");
        write(&helper, "helper");
        let cov = exec.tool("second", "llvm-cov", &EXPORTED);
        let output = command
            .env("LLVM_COV", exec.tool("first", "llvm-cov", &NOT_EXPORTED))
            .env(
                "LLVM_PROFDATA",
                exec.tool("first", "llvm-profdata", &NOT_MERGED),
            )
            .env(format!("{prefix}_LLVM_COV"), &cov)
            .env(
                format!("{prefix}_LLVM_PROFDATA"),
                exec.tool("second", "llvm-profdata", &MERGED),
            )
            .env("DX_DATA_LLVM_OBJECTS", listed)
            .env("TEST_SRCDIR", &runfiles)
            .run_output()
            .expect("collect_native runs");
        assert_exit_code(&output, exit);
        assert_eq!(exec.report().as_deref(), report, "{prefix} {listed}");
        if exit == 0 {
            let object = if listed.is_empty() {
                exec.root.join(OBJECT)
            } else {
                helper
            };
            assert_eq!(exported_objects(&cov), [object], "{prefix}");
        } else {
            assert_said(&output, "data executable app/gone is not in the runfiles");
        }
    }
}

#[test]
fn a_missing_setting_is_named() {
    let exec = Exec::new("collect-unset-");
    let output = exec
        .command("DX_COLLECT_NATIVE")
        .arg("collect_native")
        .run_output()
        .expect("collect_native runs");
    assert_exit_code(&output, 1);
    assert_said(&output, "dx coverage collector: COVERAGE_DIR is not set");
}

#[cfg(unix)]
#[test]
fn gcov_reports_every_object_with_notes_and_refuses_bad_ones() {
    const JSON: &str =
        r#"{"files":[{"file":"app/a.c","functions":[],"lines":[{"line_number":1,"count":3}]}]}"#;
    let line = "SF:app/a.c\nFNF:0\nFNH:0\nDA:1,6\nLF:1\nLH:1\nend_of_record\n";
    for (stdout, stderr, status, exit, report, said) in [
        (JSON, "", 0, 0, Some(line), ""),
        ("", "cannot read", 1, 1, None, "gcov failed:\ncannot read"),
        (JSON, "a.gcno: stamp mismatch", 0, 1, None, "gcov rejected "),
    ] {
        let mut exec = Exec::new("collect-gcov-");
        exec.coverage = exec.root.join("cov");
        write(&exec.coverage.join("stray.gcda"), "data");
        let objects = exec.coverage.join("bazel-out/k8/bin/app/_objs");
        for name in ["a", "b", "without_notes"] {
            write(&objects.join(name).with_extension("gcda"), "data");
        }
        let notes = [
            "bazel-out/k8/bin/app/_objs/a.gcno",
            "_main/app/_objs/b.gcno",
        ];
        for note in notes {
            write(&exec.root.join(note), note);
        }
        write(&exec.root.join("manifest.txt"), notes.join("\n"));
        let gcov = exec.tool(
            "gcc",
            "gcov",
            &Reply {
                stdout,
                stderr,
                exit: status,
            },
        );
        let output = exec
            .collector()
            .env("COVERAGE_MANIFEST", "manifest.txt")
            .env("GCOV", gcov)
            .run_output()
            .expect("collect_native runs");
        assert_exit_code(&output, exit);
        assert_eq!(exec.report().as_deref(), report);
        assert_said(&output, said);
        assert_eq!(
            read(&objects.join("a.gcno")),
            notes[0],
            "gcov finds the notes beside the data"
        );
    }
}

#[cfg(unix)]
#[test]
fn gcov_without_a_manifest_reports_nothing() {
    let exec = Exec::new("collect-gcov-unlisted-");
    write(
        &exec.coverage.join("bazel-out/k8/bin/app/_objs/a.gcda"),
        "data",
    );
    let output = exec
        .collector()
        .env("GCOV", exec.tool("gcc", "gcov", &NOT_EXPORTED))
        .run_output()
        .expect("collect_native runs");
    assert_exit_code(&output, 0);
    assert_eq!(exec.report().as_deref(), Some(""));
}

struct Apple {
    exec: Exec,
    outputs: PathBuf,
}

impl Apple {
    fn new() -> Self {
        let exec = Exec::new("apple-post-");
        let outputs = exec.scratch.path().join("outputs");
        for dir in [&outputs, &exec.temp()] {
            fs::create_dir_all(dir).expect("test directory");
        }
        Self { exec, outputs }
    }

    fn command(&self, merge: &Reply, export: &Reply) -> Command {
        let cov = self.exec.tool("llvm", "llvm-cov", export);
        let profdata = self.exec.tool("llvm", "llvm-profdata", merge);
        let mut command = self.exec.command("DX_APPLE_POST_ACTION");
        let _command = command
            .arg("apple_post_action")
            .arg(format!("--llvm-cov={}", cov.display()))
            .arg(format!("--llvm-profdata={}", profdata.display()))
            .env("COVERAGE_DIR", &self.exec.coverage)
            .env(
                "COVERAGE_OUTPUT_FILE",
                self.exec.scratch.path().join("coverage.dat"),
            )
            .env("TEST_UNDECLARED_OUTPUTS_DIR", &self.outputs);
        command
    }

    fn output(&self) -> PathBuf {
        self.exec.coverage.join("apple.dat")
    }

    fn profile(&self) -> PathBuf {
        self.outputs.join("Coverage.profdata")
    }

    fn report(&self) -> Option<String> {
        fs::read_to_string(self.output()).ok()
    }
}

#[test]
fn the_apple_step_exports_the_profile_and_keeps_the_test_result() {
    for (merge, export, test_exit, exit, report, said) in [
        (MERGED, EXPORTED, "0", 0, Some(REPORT), ""),
        (MERGED, EXPORTED, "3", 3, Some(REPORT), ""),
        (MERGED, NO_DATA, "0", 0, Some(""), "found no coverage data"),
        (
            MERGED,
            NOT_EXPORTED,
            "0",
            1,
            None,
            "llvm-cov export failed:\nmalformed coverage data",
        ),
        (
            NOT_MERGED,
            EXPORTED,
            "0",
            1,
            None,
            "llvm-profdata merge failed:\nraw profile version mismatch",
        ),
        (NOT_MERGED, EXPORTED, "3", 3, None, "merge failed"),
    ] {
        let apple = Apple::new();
        write(&apple.profile(), "profile");
        let output = apple
            .command(&merge, &export)
            .env("COVERAGE", "1")
            .env("TEST_BINARIES_FOR_LLVM_COV", "app/App;app/Kit")
            .env("TEST_EXIT_CODE", test_exit)
            .run_output()
            .expect("apple_post_action runs");
        assert_exit_code(&output, exit);
        assert_eq!(apple.report().as_deref(), report, "{said}");
        assert_said(&output, said);
        assert!(!apple.profile().exists(), "the profile is not an output");
    }
}

#[test]
fn the_apple_step_only_reports_in_a_coverage_run() {
    let apple = Apple::new();
    write(&apple.profile(), "profile");
    let output = apple
        .command(&MERGED, &EXPORTED)
        .env("TEST_EXIT_CODE", "4")
        .run_output()
        .expect("apple_post_action runs");
    assert_exit_code(&output, 4);
    assert_eq!(apple.report(), None);
    assert!(apple.profile().exists(), "the profile is left alone");
}

#[test]
fn the_apple_step_says_why_there_is_no_report() {
    for (leftover, said) in [
        (None, "no .profraw or .profdata under TEST_TMPDIR"),
        (
            Some("other.profdata"),
            "profiles under TEST_TMPDIR: other.profdata",
        ),
    ] {
        let apple = Apple::new();
        if let Some(name) = leftover {
            write(&apple.exec.temp().join(name), "profile");
        }
        let output = apple
            .command(&MERGED, &EXPORTED)
            .env("COVERAGE", "1")
            .run_output()
            .expect("apple_post_action runs");
        assert_exit_code(&output, 0);
        assert_eq!(apple.report().as_deref(), Some(""));
        assert_said(&output, "TEST_BINARIES_FOR_LLVM_COV is not set");
        assert_said(&output, said);
    }
}

#[test]
fn the_apple_step_fails_when_instrumented_code_leaves_no_profile() {
    for (sources, test_exit, code) in [
        (Some("app/App.swift\n"), "0", 1),
        (Some("app/App.swift\n"), "4", 4),
        (Some("\n"), "0", 0),
        (None, "0", 0),
    ] {
        let apple = Apple::new();
        let mut command = apple.command(&MERGED, &EXPORTED);
        let _command = command
            .env("COVERAGE", "1")
            .env("TEST_EXIT_CODE", test_exit)
            .env("TEST_BINARIES_FOR_LLVM_COV", "app/App");
        if let Some(sources) = sources {
            let manifest = apple.exec.scratch.path().join("sources.txt");
            write(&manifest, sources);
            let _instrumented = command.env("COVERAGE_MANIFEST", manifest);
        }
        let output = command.run_output().expect("apple_post_action runs");
        assert_exit_code(&output, code);
        assert_said(&output, "no Coverage.profdata at");
    }
}

#[test]
fn the_apple_step_merges_raw_profiles_with_the_llvm_of_xcode() {
    let apple = Apple::new();
    write(&apple.exec.temp().join("app/default.profraw"), "raw");
    let xcrun = apple.exec.tool("xcode", "xcrun", &MERGED);
    let output = apple
        .command(&NOT_MERGED, &EXPORTED)
        .env("COVERAGE", "1")
        .env("PATH", xcrun.parent().expect("xcrun has a directory"))
        .env("TEST_BINARIES_FOR_LLVM_COV", "app/App")
        .run_output()
        .expect("apple_post_action runs");
    assert_exit_code(&output, 0);
    assert_eq!(apple.report().as_deref(), Some(REPORT));
    assert_said(&output, "merging 1 .profraw files under TEST_TMPDIR");
}
