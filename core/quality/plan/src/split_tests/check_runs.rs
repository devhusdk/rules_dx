use super::explicit_cases::EXPLICIT_CASES;
use super::format_cases::FORMAT_CASES;
use super::reporter_cases::REPORTER_CASES;
use super::script_cases::SCRIPT_CASES;
use super::shard::{CLEAN, Out, Shard, exit, wrote};
use super::tool_case::{Pairs, ToolCase, ToolFix};
use quality_result::proto::Severity::{Error, Warning};

pub(super) const CHECK_ONLY: ToolCase = ToolCase {
    args: &[],
    clean: CLEAN,
    dirty: CLEAN,
    each_file: false,
    env: &[],
    failures: &[],
    fix: None,
    found: &[],
    shard: Shard {
        capability: "lint",
        class: "",
        config: None,
        files: &[],
        id: "",
        tool_files: &[],
    },
};

const WORKFLOW: &str = "name: ci\non: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - uses: actions/checkout@v4\n";

const CLOUDFORMATION: &str = "AWSTemplateFormatVersion: \"2010-09-09\"\nResources:\n  Bucket:\n    Type: AWS::S3::Bucket\n    Properties:\n      Bogus: x\n";

const BICEP_ENV: Pairs = &[
    ("HOME", "${scratch}/dx-bicep/home"),
    ("USERPROFILE", "${scratch}/dx-bicep/home"),
    (
        "DOTNET_BUNDLE_EXTRACT_BASE_DIR",
        "${scratch}/dx-bicep/home/extract",
    ),
    ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
    ("DOTNET_NOLOGO", "1"),
    ("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", "1"),
];

const BICEP_CLEAN: Out<'_> = exit(
    0,
    r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#,
    "",
);

const BUILDIFIER: ToolCase = ToolCase {
    args: &[
        "--mode=check",
        "--format=json",
        "--lint=warn",
        "--config=off",
        "${files}",
    ],
    clean: exit(
        0,
        r#"{"success":true,"files":[{"filename":"${scratch_json}/a.bzl","formatted":true,"valid":true,"warnings":[]}]}"#,
        "",
    ),
    dirty: exit(
        0,
        r#"{"success":false,"files":[{"filename":"${scratch_json}/a.bzl","formatted":true,"valid":true,"warnings":[{"start":{"line":1,"column":1},"end":{"line":1,"column":2},"category":"module-docstring","message":"The file has no module docstring."}]}]}"#,
        "",
    ),
    fix: Some(ToolFix {
        args: &["--mode=fix", "--lint=fix", "--config=off", "${files}"],
        changed: &[("a.bzl", "fixed\n")],
    }),
    found: &[(
        "a.bzl",
        "module-docstring",
        Error,
        "The file has no module docstring.",
    )],
    shard: Shard {
        class: "starlark",
        files: &[("a.bzl", "x = 1\n")],
        id: "buildifier",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const TYPOS: ToolCase = ToolCase {
    args: &[
        "--isolated",
        "--force-exclude",
        "--format",
        "json",
        "--",
        "${files}",
    ],
    dirty: exit(
        2,
        concat!(
            r#"{"type":"typo","path":"${scratch_json}/notes.txt","line_num":1,"byte_offset":4,"typo":"t"#,
            r#"eh","corrections":["the"]}"#
        ),
        "",
    ),
    fix: Some(ToolFix {
        args: &[
            "--config",
            "${scratch}/.dx-typos-fix.toml",
            "--isolated",
            "--force-exclude",
            "--write-changes",
            "--no-check-filenames",
            "--format",
            "silent",
            "--",
            "${files}",
        ],
        changed: &[("notes.txt", "say the word\n")],
    }),
    found: &[(
        "notes.txt",
        "",
        Warning,
        concat!("`t", "eh` should be `the`"),
    )],
    shard: Shard {
        class: "text",
        files: &[("notes.txt", concat!("say t", "eh word\n"))],
        id: "typos",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const LYCHEE: ToolCase = ToolCase {
    args: &[
        "--offline",
        "--format",
        "json",
        "--no-progress",
        "--include-fragments",
        "--no-ignore",
        "--exclude",
        "[$]FLUTTER_BASE_HREF$",
        "--exclude",
        "^file://[^/]",
        "--root-dir",
        "${scratch}",
        "${files}",
    ],
    clean: exit(0, r#"{"error_map":{},"timeout_map":{}}"#, ""),
    dirty: exit(
        2,
        r#"{"error_map":{"${scratch_json}/docs/a.md":[{"url":"${scratch_url}/gone.md","status":{"text":"File not found"},"span":{"line":2,"column":3}}]},"timeout_map":{}}"#,
        "",
    ),
    found: &[(
        "docs/a.md",
        "broken-link",
        Warning,
        "gone.md: File not found",
    )],
    shard: Shard {
        class: "markdown",
        files: &[("docs/a.md", "# a\nsee BROKEN\n")],
        id: "lychee",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const ACTIONLINT: ToolCase = ToolCase {
    args: &["-no-color", "-format", "{{json .}}", "--", "${files}"],
    clean: exit(0, "null", ""),
    dirty: exit(
        1,
        r#"[{"message":"property \"foo\" is not defined in object type {}","filepath":"${scratch_json}/.github/workflows/ci.yml","line":7,"column":14,"kind":"expression"}]"#,
        "",
    ),
    found: &[(
        ".github/workflows/ci.yml",
        "expression",
        Error,
        "property \"foo\" is not defined in object type {}",
    )],
    shard: Shard {
        class: "github-actions",
        files: &[(".github/workflows/ci.yml", WORKFLOW)],
        id: "actionlint",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const ZIZMOR: ToolCase = ToolCase {
    args: &[
        "--format",
        "json",
        "--offline",
        "--no-progress",
        "--strict-collection",
        "--config",
        "${scratch}/dx-zizmor/zizmor.yml",
        "--persona",
        "pedantic",
        "--",
        "${files}",
    ],
    clean: exit(0, "[]", ""),
    dirty: exit(
        11,
        r#"[{"ident":"unpinned-uses","desc":"unpinned action reference","url":"u","determinations":{"confidence":"High","severity":"Medium"},"locations":[{"symbolic":{"key":{"Local":{"verbatim_path":"${scratch_json}/.github/workflows/ci.yml"}},"annotation":"a","kind":"Primary"},"concrete":{"location":{"start_point":{"row":6,"column":14},"end_point":{"row":6,"column":35}},"feature":"f","comments":[]}}],"ignored":false}]"#,
        "",
    ),
    found: &[(
        ".github/workflows/ci.yml",
        "unpinned-uses",
        Warning,
        "unpinned action reference",
    )],
    shard: Shard {
        id: "zizmor",
        ..ACTIONLINT.shard
    },
    ..CHECK_ONLY
};

const CHECKMAKE: ToolCase = ToolCase {
    args: &[
        "--debug",
        "--output",
        "json",
        "--config",
        "${scratch}/cfg/checkmake.ini",
        "--",
        "${files}",
    ],
    clean: exit(0, "", CHECKMAKE_READ_CONFIG),
    dirty: exit(
        1,
        r#"[{"rule":"minphony","violation":"Required target \"all\" must be declared PHONY.","file_name":"${scratch_json}/Makefile","line_number":1}]"#,
        CHECKMAKE_READ_CONFIG,
    ),
    failures: &[(
        exit(
            0,
            "",
            "2026/10/28 00:00:00 Unable to parse config file \"checkmake.ini\", running with defaults\n",
        ),
        "fell back to its defaults",
    )],
    found: &[(
        "Makefile",
        "minphony",
        Warning,
        "Required target \"all\" must be declared PHONY.",
    )],
    shard: Shard {
        class: "make",
        config: Some(("cfg/checkmake.ini", "[default]\n")),
        files: &[("Makefile", "all:\n\t@true\n")],
        id: "checkmake",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const CHECKMAKE_READ_CONFIG: &str =
    "2026/10/28 00:00:00 Using configuration file: \"${scratch_json}/cfg/checkmake.ini\"\n";

const CMAKELINT: ToolCase = ToolCase {
    args: &["--config=${scratch}/cmake/.cmakelintrc", "--", "${files}"],
    clean: exit(0, "", "Total Errors: 0\n"),
    dirty: exit(
        1,
        "${scratch}/CMakeLists.txt:2: Command must be lowercase [readability/wonkycase]\n",
        "Total Errors: 1\n",
    ),
    failures: &[
        (exit(1, "", "Total Errors: 0\n"), "without a report"),
        (
            exit(0, "not a finding\n", "Total Errors: 0\n"),
            "not a finding",
        ),
    ],
    found: &[(
        "CMakeLists.txt",
        "readability/wonkycase",
        Warning,
        "Command must be lowercase",
    )],
    shard: Shard {
        class: "cmake",
        config: Some(("cmake/.cmakelintrc", "filter=-readability/logic\n")),
        files: &[
            (
                "CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.20)\nSET(A b)\n",
            ),
            ("cmake/b.cmake", "cmake_minimum_required(VERSION 3.20)\n"),
        ],
        id: "cmakelint",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const CFN_LINT: ToolCase = ToolCase {
    args: &[
        "--format",
        "json",
        "--non-zero-exit-code",
        "informational",
        "--config-file",
        "${scratch}/cfn/cfn_lint.yaml",
        "--",
        "${files}",
    ],
    clean: exit(0, "[]", ""),
    dirty: exit(
        2,
        r#"[{"Filename":"${scratch_json}/infra/a.yaml","Level":"Error","Location":{"End":{"ColumnNumber":12,"LineNumber":6},"Path":null,"Start":{"ColumnNumber":7,"LineNumber":6}},"Message":"Additional properties are not allowed ('Bogus' was unexpected)","Rule":{"Id":"E3002"}}]"#,
        "",
    ),
    failures: &[
        (
            exit(1, "Invalid configuration key 'x'\n", ""),
            "not a result code",
        ),
        (exit(0, "not json", ""), "stdout must be one JSON array"),
    ],
    found: &[(
        "infra/a.yaml",
        "E3002",
        Error,
        "Additional properties are not allowed ('Bogus' was unexpected)",
    )],
    shard: Shard {
        class: "cloudformation",
        config: Some(("cfn/cfn_lint.yaml", "regions:\n  - eu-west-1\n")),
        files: &[
            ("infra/a.yaml", CLOUDFORMATION),
            (
                "infra/b.yaml",
                "AWSTemplateFormatVersion: \"2010-09-09\"\nResources:\n  Bucket:\n    Type: AWS::S3::Bucket\n",
            ),
        ],
        id: "cfn_lint",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const BICEP: ToolCase = ToolCase {
    args: &[
        "lint",
        "--no-restore",
        "--diagnostics-format",
        "sarif",
        "${files}",
    ],
    clean: BICEP_CLEAN,
    dirty: exit(
        0,
        r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[{"ruleId":"no-unused-params","message":{"text":"message no-unused-params"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"${scratch_url}/infra/a.bicep"},"region":{"startLine":1,"charOffset":7}}}]}],"columnKind":"utf16CodeUnits"}]}"#,
        "",
    ),
    each_file: true,
    env: BICEP_ENV,
    failures: &[
        (
            exit(
                1,
                r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#,
                "",
            ),
            "exit",
        ),
        (
            exit(0, "Unhandled exception", ""),
            "not the pinned JSON grammar",
        ),
    ],
    found: &[(
        "infra/a.bicep",
        "no-unused-params",
        Warning,
        "message no-unused-params",
    )],
    shard: Shard {
        class: "bicep",
        config: Some(("cfg/bicepconfig.json", "{\"bound-marker\":1}")),
        files: &[
            ("infra/a.bicep", "param unused string\n"),
            (
                "infra/b.bicep",
                "param name string\noutput value string = name\n",
            ),
        ],
        id: "bicep",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const BICEP_REGISTRY: ToolCase = ToolCase {
    dirty: exit(
        1,
        r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[{"ruleId":"BCP190","level":"error","message":{"text":"The module is not valid: has not been restored"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"${scratch_url}/infra/a.bicep"},"region":{"startLine":1,"charOffset":10}}}]}],"columnKind":"utf16CodeUnits"}]}"#,
        "",
    ),
    found: &[(
        "infra/a.bicep",
        "BCP190",
        Error,
        "The module is not valid: has not been restored (lock the module with bicep.lock in MODULE.bazel, run `dx update --apply`, and add it to deps)",
    )],
    shard: Shard {
        files: &[(
            "infra/a.bicep",
            "module m 'br:mcr.microsoft.com/bicep/avm/res/foo:1.0' = {}\n",
        )],
        ..BICEP.shard
    },
    ..BICEP
};

const GPLINT: ToolCase = ToolCase {
    args: &[
        "-f",
        "json",
        "-i",
        "dx-gplint-no-ignore",
        "-c",
        "${scratch}/cfg/gplint.json",
        "${files}",
    ],
    clean: exit(
        0,
        r#"[{"filePath":"${scratch_json}/features/a.feature","errors":[]}]"#,
        "",
    ),
    dirty: exit(
        1,
        r#"[{"filePath":"${scratch_json}/features/a.feature","errors":[{"level":2,"message":"Missing Feature name","rule":"no-unnamed-features","line":1,"column":1}]}]"#,
        "",
    ),
    failures: &[(
        exit(0, "", "Error running gplint\n"),
        "Error running gplint",
    )],
    found: &[(
        "features/a.feature",
        "no-unnamed-features",
        Warning,
        "Missing Feature name",
    )],
    shard: Shard {
        class: "gherkin",
        config: Some(("cfg/gplint.json", "{\"no-unnamed-features\": \"error\"}")),
        files: &[(
            "features/a.feature",
            "Feature:\n  Scenario: s\n    Given x\n",
        )],
        id: "gplint",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const DEADNIX: ToolCase = ToolCase {
    args: &["--fail", "-o", "json", "--", "${files}"],
    dirty: exit(
        1,
        r#"{"file":"${scratch_json}/a.nix","results":[{"column":3,"endColumn":4,"line":2,"message":"Unused let binding: a"}]}"#,
        "",
    ),
    failures: &[(exit(1, "a.nix: unused binding\n", ""), "unused binding")],
    fix: Some(ToolFix {
        args: &["--edit", "--", "${files}"],
        changed: &[("a.nix", "let\nin\n2\n")],
    }),
    found: &[(
        "a.nix",
        "unused_let_binding",
        Warning,
        "Unused let binding: a",
    )],
    shard: Shard {
        class: "nix",
        files: &[("a.nix", "let\n  a = 1;\nin\n2\n"), ("b.nix", "2\n")],
        id: "deadnix",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const ELVIS: ToolCase = ToolCase {
    args: &[
        "--config",
        "${scratch}/cfg/elvis.config",
        "--output-format",
        "parsable",
        "rock",
        "lib/src/sub/a.erl",
    ],
    dirty: exit(
        1,
        "lib/src/sub/a.erl:2:no_debug_call:At line 2, column 6, an unexpected debug call to 'io:format/1' was found.\n",
        "Elvis: linting failed\n",
    ),
    found: &[(
        "lib/src/sub/a.erl",
        "no_debug_call",
        Warning,
        "an unexpected debug call to 'io:format/1' was found.",
    )],
    shard: Shard {
        class: "erlang",
        config: Some(("cfg/elvis.config", "[].\n")),
        files: &[(
            "lib/src/sub/a.erl",
            "-module(a).\nf() -> io:format(\"x\").\n",
        )],
        id: "elvis",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const GERSEMI: ToolCase = ToolCase {
    args: &[
        "--check",
        "--diff",
        "--no-cache",
        "--no-color",
        "-w",
        "1",
        "--config",
        "${scratch}/cfg/.gersemirc",
        "--",
        "${files}",
    ],
    dirty: exit(
        1,
        "--- ${scratch}/CMakeLists.txt\n+++ ${scratch}/CMakeLists.txt\n@@ -1 +1 @@\n-BAD\n+GOOD\n",
        "${scratch}/CMakeLists.txt would be reformatted\n",
    ),
    failures: &[(
        exit(
            1,
            "",
            "[Errno 2] No such file or directory: '/x/.gersemirc'\n",
        ),
        "without a report",
    )],
    fix: Some(ToolFix {
        args: &[
            "-i",
            "--no-cache",
            "--no-color",
            "-w",
            "1",
            "--config",
            "${scratch}/cfg/.gersemirc",
            "--",
            "${files}",
        ],
        changed: &[("CMakeLists.txt", "GOOD\n")],
    }),
    found: &[("CMakeLists.txt", "", Warning, "file is not formatted")],
    shard: Shard {
        capability: "format",
        class: "cmake",
        config: Some(("cfg/.gersemirc", "indent: 2\n")),
        files: &[("CMakeLists.txt", "BAD\n")],
        id: "gersemi",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const HADOLINT: ToolCase = ToolCase {
    args: &[
        "--config",
        "${scratch}/cfg/.hadolint.yaml",
        "--no-color",
        "-f",
        "json",
        "--",
        "${files}",
    ],
    clean: exit(0, "[]", ""),
    dirty: exit(
        1,
        r#"[{"code":"DL4006","column":1,"file":"${scratch_json}/img/Dockerfile","level":"warning","line":2,"message":"Set the SHELL option -o pipefail before RUN with a pipe in it."}]"#,
        "",
    ),
    found: &[(
        "img/Dockerfile",
        "DL4006",
        Error,
        "Set the SHELL option -o pipefail before RUN with a pipe in it.",
    )],
    shard: Shard {
        class: "dockerfile",
        config: Some(("cfg/.hadolint.yaml", "ignored:\n  - DL3008\n")),
        files: &[(
            "img/Dockerfile",
            "FROM ubuntu:24.04@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nRUN cat a | wc\n",
        )],
        id: "hadolint",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const DETEKT: ToolCase = ToolCase {
    args: &[
        "--config",
        "${scratch}/cfg/detekt.yml",
        "--report",
        "xml:${scratch}/.dx-detekt/report.xml",
        "--input",
        "${files_joined:,}",
    ],
    clean: wrote(
        0,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n</checkstyle>\n",
    ),
    dirty: wrote(
        2,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n<file name=\"${scratch}/src/A.kt\">\n\t<error line=\"2\" column=\"13\" severity=\"info\" message=\"Private function `unused` is unused.\" source=\"detekt.UnusedPrivateMember\" />\n</file>\n</checkstyle>\n",
    ),
    found: &[(
        "src/A.kt",
        "UnusedPrivateMember",
        Warning,
        "Private function `unused` is unused.",
    )],
    shard: Shard {
        class: "kotlin",
        config: Some(("cfg/detekt.yml", "")),
        files: &[("src/A.kt", "package a\nprivate fun unused() {}\n")],
        id: "detekt",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const DETEKT_BASELINE: ToolCase = ToolCase {
    args: &[
        "--config",
        "${scratch}/cfg/detekt.yml",
        "--baseline",
        "${scratch}/config/detekt/baseline.xml",
        "--report",
        "xml:${scratch}/.dx-detekt/report.xml",
        "--input",
        "${files_joined:,}",
    ],
    shard: Shard {
        tool_files: &[("config/detekt/baseline.xml", "<SmellBaseline/>\n")],
        ..DETEKT.shard
    },
    ..DETEKT
};

const CREDO: ToolCase = ToolCase {
    args: &["--config-file", "${scratch}/cfg/.credo.exs", "lib/a.ex"],
    clean: exit(0, r#"{"issues":[]}"#, "dx-credo: {\"invalid\":[]}\n"),
    dirty: exit(
        1,
        r#"{"issues":[{"category":"warning","check":"Credo.Check.Warning.IoInspect","column":3,"filename":"lib/a.ex","line_no":2,"message":"There should be no calls to `IO.inspect/1`."}]}"#,
        "dx-credo: {\"invalid\":[]}\n",
    ),
    found: &[(
        "lib/a.ex",
        "credo/Warning.IoInspect",
        Warning,
        "There should be no calls to `IO.inspect/1`.",
    )],
    shard: Shard {
        class: "elixir",
        config: Some(("cfg/.credo.exs", "%{}\n")),
        files: &[("lib/a.ex", "defmodule A do\n  IO.inspect(1)\nend\n")],
        id: "credo",
        ..CHECK_ONLY.shard
    },
    ..CHECK_ONLY
};

const CREDO_UNPARSED: ToolCase = ToolCase {
    dirty: exit(
        1,
        r#"{"issues":[]}"#,
        "dx-credo: {\"invalid\":[{\"path\":\"lib/a.ex\",\"line\":2,\"column\":8,\"message\":\"missing terminator: )\"}]}\n",
    ),
    found: &[("lib/a.ex", "credo/syntax", Warning, "missing terminator: )")],
    ..CREDO
};

const CASES: &[ToolCase] = &[
    BUILDIFIER,
    TYPOS,
    LYCHEE,
    ACTIONLINT,
    ZIZMOR,
    CHECKMAKE,
    CMAKELINT,
    CFN_LINT,
    BICEP,
    BICEP_REGISTRY,
    GPLINT,
    DEADNIX,
    ELVIS,
    GERSEMI,
    HADOLINT,
    DETEKT,
    DETEKT_BASELINE,
    CREDO,
    CREDO_UNPARSED,
];

fn cases() -> impl Iterator<Item = &'static ToolCase> {
    CASES
        .iter()
        .chain(EXPLICIT_CASES)
        .chain(FORMAT_CASES)
        .chain(REPORTER_CASES)
        .chain(SCRIPT_CASES)
}

#[test]
fn the_planned_commands_carry_the_config_the_env_and_only_the_fixes_a_tool_has() {
    for case in cases() {
        case.assert_plan();
    }
}

#[test]
fn a_dirty_run_is_reported_on_its_file_and_a_clean_run_is_not() {
    for case in cases() {
        case.assert_findings();
    }
}

#[test]
fn a_failed_run_is_never_clean() {
    for case in cases() {
        case.assert_failures();
    }
}

#[test]
fn a_fixed_file_is_clean_when_it_is_checked_again() {
    for case in cases() {
        case.assert_fix();
    }
}
