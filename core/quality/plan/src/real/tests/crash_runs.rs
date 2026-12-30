use super::finding_runs::results_of;
use crate::real::tool_env::fix_results;
use quality_exec_schema::schema::Results;
use quality_exec_schema::spawn::Output;

const DEVICE_FULL: &str = "Unhandled exception: System.IO.IOException: No space left on device\n   at System.ConsolePal.Write(SafeFileHandle fd, ReadOnlySpan`1 buffer, Boolean mayChangeCursorPosition)\n";
const LAUNCHER: &str = "ERROR: execve failed with code -2\n";

struct Failure {
    code: i32,
    command: &'static str,
    file: &'static str,
    stderr: &'static str,
    stdout: &'static str,
}

const fn stderr(
    command: &'static str,
    code: i32,
    file: &'static str,
    stderr: &'static str,
) -> Failure {
    Failure {
        code,
        command,
        file,
        stderr,
        stdout: "",
    }
}

const fn stdout(
    command: &'static str,
    code: i32,
    file: &'static str,
    stdout: &'static str,
) -> Failure {
    Failure {
        code,
        command,
        file,
        stderr: "",
        stdout,
    }
}

const CRASHED_CHECKS: &[Failure] = &[
    stderr("bicep build", 1, "/s/clean.bicep", DEVICE_FULL),
    stderr(
        "bicep build",
        1,
        "/s/missing.bicep",
        "An error occurred reading file. Could not find file '/s/missing.bicep'.\n",
    ),
    Failure {
        code: 1,
        command: "bicep build",
        file: "/s/clean.bicep",
        stderr: "Unrecognized command or argument '/s/clean.bicep'.\nUnrecognized parameter \"--nope\"\n",
        stdout: "\nDescription:\n  Builds a .bicep file.\n\nUsage:\n  bicep-linux-x64 build [<Input file>] [options]\n",
    },
    stderr("bicep format", 1, "/s/clean.bicep", DEVICE_FULL),
    stderr("bicep lint", 1, "/s/br.bicep", DEVICE_FULL),
    stderr(
        "bicep lint",
        1,
        "/s/missing.bicep",
        "An error occurred reading file. Could not find file '/s/missing.bicep'.\n",
    ),
    stderr("cue fmt", 1, "/s/c.cue", "unknown flag: --nope\n"),
    stderr("cue fmt", 1, "/s/d.cue", ""),
    stderr(
        "cue fmt",
        1,
        "/s/lib/a.cue",
        "add failed: open /s/lib/a.cue: permission denied\n",
    ),
    stderr("cue vet", 1, "/s/c.cue", "unknown flag: --nope\n"),
    stderr(
        "cue vet",
        1,
        "/s/lib/a.cue",
        "open /s/lib/a.cue: permission denied\n",
    ),
    stderr(
        "detekt",
        1,
        "/s/Clean.kt",
        "Cannot locate runfiles directory. (Set $JAVA_RUNFILES to inhibit searching.)\n",
    ),
    stderr(
        "helm lint",
        1,
        "/s/c/Chart.yaml",
        "Error: unknown flag: --nope\n",
    ),
    stderr(
        "helm lint",
        1,
        "/s/c/Chart.yaml",
        "Error: invalid kube version 'zz': could not parse \"zz\" as version\n",
    ),
    stderr(
        "helm lint",
        1,
        "/s/c/Chart.yaml",
        "Error: 1 chart(s) linted, 1 chart(s) failed\n",
    ),
    stderr("nixfmt", 1, "/s/c.nix", "Unknown flag: --nope\n"),
    stderr("shfmt", 1, "/s/d.sh", ""),
    stdout("stylua", 1, "/s/d.lua", LAUNCHER),
    stderr(
        "swiftlint",
        2,
        "/s/a.swift",
        "warning: Currently running SwiftLint 0.65.1 but configuration specified version 0.1.0.\n",
    ),
    stderr(
        "terraform fmt",
        1,
        "/s/br.tf",
        "Usage: terraform [global options] fmt [options] [target...]\n\n  Rewrites all Terraform configuration files to a canonical format. All\n",
    ),
    stderr(
        "terraform init",
        1,
        "/s/v/main.tf",
        "Error handling -chdir option: chdir /nonexist: no such file or directory\n",
    ),
    stderr("terraform validate", 1, "/s/v/main.tf", ""),
    stderr(
        "ty",
        2,
        "/s/find.py",
        "ty failed\n  Cause: No space left on device (os error 28)\n",
    ),
    stdout("ty", 1, "/s/find.py", LAUNCHER),
];

const REFUSED_FIXES: &[Failure] = &[
    stderr(
        "dart",
        65,
        "/s/a.dart",
        "Could not format because the source could not be parsed:\n\nline 2, column 1 of a.dart: A function body must be provided.\n",
    ),
    stdout("djlint", 1, "/s/a.html", ""),
    stderr(
        "erlfmt",
        4,
        "/s/a.erl",
        "/s/a.erl:2:9: unterminated string starting with \"abc.\\n\"\n",
    ),
    stderr(
        "gersemi",
        123,
        "/s/CMakeLists.txt",
        "/s/CMakeLists.txt: 2:2: unbalanced parentheses\n",
    ),
    stderr(
        "keep_sorted",
        1,
        "/s/a.txt",
        "2026-12-22T17:58:56+01:00 WRN This instruction doesn't have matching 'keep-sorted end' line. keep-sorted will not attempt to sort anything until this is addressed. file=/s/a.txt line=1\n",
    ),
    stderr(
        "ormolu",
        3,
        "/s/A.hs",
        "/s/A.hs:2:1\n  The GHC parser (in Haddock mode) failed:\n  [GHC-58481] parse error (possibly incorrect indentation or mismatched brackets)\n",
    ),
    stderr(
        "perltidy",
        2,
        "/s/a.pl",
        "/s/a.pl: Begin Error Output Stream\n/s/a.pl:1: final indentation level: 2\n",
    ),
    stdout(
        "ruff",
        1,
        "/s/a.py",
        "invalid-syntax: Expected an identifier\n --> a.py:1:5\n",
    ),
    stderr(
        "ruff",
        2,
        "/s/a.py",
        "error: Failed to parse a.py:1:5: Expected an identifier\n",
    ),
    stderr(
        "scalafix",
        2,
        "/s/br.scala",
        "/s/br.scala:1:16: error: `identifier` expected but `(` found\n",
    ),
    stdout(
        "scalafix",
        16,
        "/s/Unused.scala",
        "error: Stale SemanticDB\n--- /s/Unused.scala-ondisk\n+++ /s/Unused.scala-semanticdb\n@@ -1,5 +1,6 @@\n package dx\n \n+import scala.collection.mutable.Map\n import scala.collection.mutable.Set\n \n object Unused {\n",
    ),
    stdout(
        "scalafix",
        80,
        "/s/Unused.scala",
        "error: Stale SemanticDB\n--- /s/Unused.scala-ondisk\n+++ /s/Unused.scala-semanticdb\n@@ -1,5 +1,6 @@\n package dx\n \n+import scala.collection.mutable.Map\n import scala.collection.mutable.Set\n \n object Unused {\n/s/V.scala:2:12: error: [DisableSyntax.var] mutable state should be avoided\nobject V { var x = 1 }\n           ^^^\n",
    ),
    stdout(
        "scalafix",
        82,
        "/s/Unused.scala",
        "error: Stale SemanticDB\n--- /s/Unused.scala-ondisk\n+++ /s/Unused.scala-semanticdb\n@@ -1,5 +1,6 @@\n package dx\n \n+import scala.collection.mutable.Map\n import scala.collection.mutable.Set\n \n object Unused {\n/s/Br.scala:3:1: error: `}` expected but `end of file` found\n\n^\n/s/V.scala:2:12: error: [DisableSyntax.var] mutable state should be avoided\nobject V { var x = 1 }\n           ^^^\n",
    ),
    stdout("scalafix", 256, "/s/A.scala", "No rules requested to run\n"),
    stdout(
        "sqlfluff",
        1,
        "/s/a.sql",
        "==== finding fixable violations ====\n==== no fixable linting violations found ====\nAll Finished!\n  [1 unfixable linting violations found]\n",
    ),
    stderr(
        "sqlfluff",
        1,
        "/s/a.sql",
        "  [1 templating/parsing errors found]\n  == [/s/a.sql] ==\n  L:   1 | P:  13 |  PRS | Couldn't find closing bracket for opening bracket.\n",
    ),
    stderr(
        "taplo",
        1,
        "/s/a.toml",
        "error: invalid TOML\n  \u{250c}\u{2500} /s/a.toml:2:1\n",
    ),
    stderr(
        "terraform",
        2,
        "/s/a.tf",
        "\nError: Invalid expression\n\n  on a.tf line 2, in variable \"a\":\n",
    ),
    stdout("typos", 2, "/s/a.txt", ""),
    stderr(
        "yamlfmt",
        1,
        "/s/a.yaml",
        "encountered the following formatting errors:\n/s/a.yaml: yaml: line 1: did not find expected node content\n",
    ),
];

const CRASHED_FIXES: &[Failure] = &[
    stderr(
        "bicep",
        1,
        "/s/a.bicep",
        "Unrecognized command or argument '/s/a.bicep'.\nUnrecognized parameter \"--nope-flag\"\n",
    ),
    stderr("bicep", 1, "/s/a.bicep", DEVICE_FULL),
    stderr(
        "csharpier",
        1,
        "/s/a.cs",
        "There was no file or directory found at --nope-flag\n",
    ),
    stderr(
        "dart",
        64,
        "/s/a.dart",
        "Could not find an option named \"--nope-flag\".\n",
    ),
    stderr(
        "djlint",
        2,
        "/s/a.html",
        "Usage: djlint_main.py [OPTIONS] SRC ...\nTry 'djlint_main.py --help' for help.\n\nError: No such option '--nope-flag'. Did you mean '--no-set-formatting'?\n",
    ),
    stdout("docstrfmt", 1, "/s/a.rst", LAUNCHER),
    stderr(
        "gersemi",
        2,
        "/s/CMakeLists.txt",
        "usage: gersemi [-c] [-i] [--diff] [--print-config {minimal,verbose,default}]\n",
    ),
    stdout("mbake", 1, "/s/Makefile", LAUNCHER),
    stderr(
        "ormolu",
        1,
        "/s/A.hs",
        "Invalid option `--nope-flag'\n\nUsage: ormolu [-v|--version] [--manual-exts] [-i | (-m|--mode MODE)]\n",
    ),
    stderr(
        "perltidy",
        1,
        "/s/a.pl",
        "Unknown option: nope-flag\nError on command line; for help try 'perltidy -h'\n",
    ),
    stdout(
        "psscriptanalyzer",
        70,
        "/s/a.ps1",
        "{\"error\":\"Exception calling \\\"ReadA",
    ),
    stderr(
        "ruff",
        2,
        "/s/a.py",
        "error: unexpected argument '--nope-flag' found\n",
    ),
    stderr(
        "scalafix",
        4,
        "/s/a.scala",
        "error: found argument '--nope' which wasn't expected, or isn't valid in this context.\n",
    ),
    stdout("sqlfluff", 1, "/s/x.sql", LAUNCHER),
    stderr(
        "taplo",
        2,
        "/s/a.toml",
        "error: unexpected argument '--nope-flag' found\n",
    ),
    stderr(
        "terraform",
        1,
        "/s/a.tf",
        "Usage: terraform [global options] fmt [options] [target...]\n",
    ),
    stderr(
        "typos",
        64,
        "/s/a.txt",
        "error: unexpected argument '--nope-flag' found\n",
    ),
    stderr(
        "yamlfmt",
        2,
        "/s/a.yaml",
        "flag provided but not defined: -nope-flag\n",
    ),
];

fn misjudged(
    runs: &[Failure],
    results: fn(&str) -> Results,
    judged_right: fn(&Result<i32, String>) -> bool,
) -> Vec<String> {
    runs.iter()
        .filter_map(|run| {
            let out = Output {
                exit: Ok(run.code),
                stderr: run.stderr.into(),
                stdout: run.stdout.into(),
            };
            let judged = results(run.command).exit_code("tool", &out, &[run.file.to_owned()]);
            (!judged_right(&judged)).then(|| {
                format!(
                    "{} exit {}: {judged:?}: {}{}",
                    run.command, run.code, run.stdout, run.stderr
                )
            })
        })
        .collect()
}

#[test]
fn a_check_that_could_not_run_is_a_crash_even_with_the_exit_code_of_a_result() {
    let passed = misjudged(CRASHED_CHECKS, results_of, Result::is_err);
    assert!(passed.is_empty(), "{passed:#?}");
}

#[test]
fn a_fixer_that_names_the_file_it_refused_did_not_crash() {
    let failed = misjudged(REFUSED_FIXES, fix_results, Result::is_ok);
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn a_fixer_that_could_not_run_is_a_crash() {
    let passed = misjudged(CRASHED_FIXES, fix_results, Result::is_err);
    assert!(passed.is_empty(), "{passed:#?}");
}
