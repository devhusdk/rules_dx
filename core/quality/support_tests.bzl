"""Unit tests for explicit tool support records."""

load("//cli/prebuilt:tools.bzl", "DEV_SOURCE_FALLBACK", "TOOLS")
load("//core:platform_support.bzl", "lang_cells")
load("//core:quality_pins_data.bzl", "quality_data")
load("//core/quality/artifacts:hub.bzl", "EMULATED_TOOLS", "PLATFORM_FALLBACKS")
load("//core/quality/testdata:all_languages.bzl", "real_wired_capabilities")
load("//core/quality/testdata:real_result_cases.bzl", "REAL_RESULT_CASES", "real_result_evidence")
load("//core/quality/testdata:runner_matrix_cases.bzl", "RUNNER_MATRIX_CASES")
load("//core/quality/testdata:runner_matrix_tests.bzl", "matrix_case_platforms", "matrix_case_size", "matrix_case_tools", "matrix_platform_case_names")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//dart/private:platforms.bzl", "DART_PLATFORMS")
load("//erlang/private/toolchain:pins.bzl", ERLANG_CELLS = "CELLS")
load("//julia/private:platforms.bzl", "JULIA_PLATFORMS")
load("//qt/private/toolchain:pins.bzl", QT_CELLS = "CELLS")
load(":adapters.bzl", "REAL_ADAPTERS")
load(":support.bzl", "SUPPORT_PLATFORMS", "SUPPORT_RECORDS", "support", "support_record_error", "support_record_gap_error", "support_schema_error", "support_unpinned_tools")
load(":tool_defs.bzl", "row")

visibility(["//core/quality/tests/all_languages"])

def _without(wired, tool, capability):
    """Returns a copy of the wired map with one tool capability removed."""
    copy = {name: list(caps) for name, caps in wired.items()}
    copy[tool] = [cap for cap in copy.get(tool, []) if cap != capability]
    return copy

def _artifact_platforms():
    """Returns the pinned artifact platforms keyed by tool."""
    by_tool = {}
    for artifact in [a for t in quality_data()["dx_quality_tools"].values() for a in t.values()]:
        by_tool.setdefault(artifact["tool"], []).append(artifact["os"] + "_" + artifact["cpu"])
    return by_tool

_RELEASED = {tool: entry.platforms for tool, entry in TOOLS.items()}

_SOURCE_BUILT = [tool for tool in TOOLS if tool not in DEV_SOURCE_FALLBACK]

def unpinned_platforms(tool, claimed, pinned, fallbacks = PLATFORM_FALLBACKS, emulated = EMULATED_TOOLS, source_built = _SOURCE_BUILT):
    """Returns claimed platforms with no artifact: no native pin, no source build and no inventoried emulated fallback."""
    if tool in source_built:
        return []
    missing = []
    for platform in claimed:
        if platform in pinned:
            continue
        target = fallbacks.get(platform)
        if target in pinned and tool in emulated.get(platform, []):
            continue
        missing.append(platform)
    return missing

def _proven_claims(cases):
    """Returns a set of the tool, capability, class and platform keys the cases run."""
    proven = {}
    for case in cases:
        for tool in matrix_case_tools(case):
            for stage in case["stages"]:
                fields = stage.split(";")
                if len(fields) > 1:
                    for platform in matrix_case_platforms(case):
                        proven[":".join([tool, case.get("capability", ""), fields[1], platform])] = True
    return proven

def unproven_claims(records, cases):
    """Returns the sorted tool, capability, class and platform keys the records claim and no case runs."""
    proven = _proven_claims(cases)
    claimed = [
        ":".join([record["tool"], record["capability"], class_id, platform])
        for record in records
        for class_id in record["classes"]
        for platform in record["platforms"]
    ]
    return sorted([key for key in claimed if key not in proven])

def _evidence_checks():
    """Checks the evidence gate with synthetic cases and the real data."""
    record = {"capability": "format", "classes": ["yaml"], "family": "yaml", "platforms": ["linux_x86_64", "macos_arm64"], "tool": "yamlfmt"}
    case = {"capability": "format", "stages": ["yamlfmt;yaml;matrix/a.yaml"], "tool_names": ["yamlfmt"]}
    return [
        expect_equal(
            "emulated tool claiming windows_arm64 passes the pin check",
            unpinned_platforms("tflint", ["windows_x86_64", "windows_arm64"], ["windows_x86_64"], {"windows_arm64": "windows_x86_64"}, {"windows_arm64": ["tflint"]}),
            [],
        ),
        expect_equal(
            "tool outside the emulated inventory fails the pin check",
            unpinned_platforms("regal", ["windows_arm64"], ["windows_x86_64"], {"windows_arm64": "windows_x86_64"}, {"windows_arm64": ["tflint"]}),
            ["windows_arm64"],
        ),
        expect_equal(
            "emulated tool without a fallback pin fails the pin check",
            unpinned_platforms("tflint", ["windows_arm64"], ["linux_x86_64"], {"windows_arm64": "windows_x86_64"}, {"windows_arm64": ["tflint"]}),
            ["windows_arm64"],
        ),
        expect_equal(
            "source-built tool claiming linux_arm64 passes the pin check",
            unpinned_platforms("hlint", ["linux_arm64", "linux_x86_64"], ["linux_x86_64"], {}, {}, source_built = ["hlint"]),
            [],
        ),
        expect_equal(
            "tool with no source build fails the pin check",
            unpinned_platforms("regal", ["linux_arm64"], ["linux_x86_64"], {}, {}, source_built = ["hlint"]),
            ["linux_arm64"],
        ),
        expect_equal(
            "a windows_x86_64 flag does not prove a windows_arm64 claim",
            unproven_claims([dict(record, platforms = ["windows_arm64"])], [dict(case, windows_x86_64 = True)]),
            ["yamlfmt:format:yaml:windows_arm64"],
        ),
        expect_equal(
            "a windows_arm64 flag proves a windows_arm64 claim",
            unproven_claims([dict(record, platforms = ["windows_arm64"])], [dict(case, windows_x86_64 = True, windows_arm64 = True)]),
            [],
        ),
        expect_equal(
            "a case of one class does not prove another class of the record",
            unproven_claims([dict(record, classes = ["yaml", "helm"], platforms = ["linux_x86_64"])], [case]),
            ["yamlfmt:format:helm:linux_x86_64"],
        ),
        expect_equal(
            "a case that Linux cannot run proves no Linux claim",
            unproven_claims([dict(record, platforms = ["linux_x86_64", "windows_x86_64"])], [dict(case, linux_x86_64 = False, windows_x86_64 = True)]),
            ["yamlfmt:format:yaml:linux_x86_64"],
        ),
        expect_equal(
            "matrix_case_platforms without flags is linux_x86_64",
            matrix_case_platforms({}),
            ["linux_x86_64"],
        ),
        expect_equal(
            "matrix_case_platforms linux_arm64 only",
            matrix_case_platforms({"linux_arm64": True}),
            ["linux_x86_64", "linux_arm64"],
        ),
        expect_equal(
            "matrix_case_platforms mac and windows x64",
            matrix_case_platforms({"macos_arm64": True, "windows_x86_64": True}),
            ["linux_x86_64", "macos_arm64", "windows_x86_64"],
        ),
        expect_equal(
            "matrix_case_platforms windows x64 and arm64",
            matrix_case_platforms({"windows_x86_64": True, "windows_arm64": True}),
            ["linux_x86_64", "windows_x86_64", "windows_arm64"],
        ),
        expect_equal(
            "an unflagged case is in no non-default platform suite",
            [matrix_platform_case_names([{"name": "a"}], p) for p in ["linux_arm64", "macos_arm64", "windows_x86_64", "windows_arm64"]],
            [[], [], [], []],
        ),
        expect_equal(
            "a windows_arm64-only case is in that suite only",
            [matrix_platform_case_names([{"name": "a", "windows_arm64": True}, {"name": "b"}], p) for p in ["linux_arm64", "macos_arm64", "windows_x86_64", "windows_arm64"]],
            [[], [], [], ["a"]],
        ),
        expect_equal(
            "suite membership matches matrix_case_platforms",
            [matrix_platform_case_names([{"name": "a", "macos_arm64": True, "linux_arm64": True}], p) for p in ["linux_arm64", "macos_arm64", "windows_x86_64"]],
            [["a"], ["a"], []],
        ),
        expect_equal(
            "a flagged matching case proves the claim and the linux baseline",
            unproven_claims([record], [dict(case, macos_arm64 = True)]),
            [],
        ),
        expect_equal(
            "an unflagged case proves only linux_x86_64",
            unproven_claims([record], [case]),
            ["yamlfmt:format:yaml:macos_arm64"],
        ),
        expect_equal(
            "a case with another capability is not evidence",
            unproven_claims([record], [dict(case, capability = "lint", macos_arm64 = True)]),
            ["yamlfmt:format:yaml:linux_x86_64", "yamlfmt:format:yaml:macos_arm64"],
        ),
        expect_equal(
            "a case with another class is not evidence",
            unproven_claims([record], [dict(case, stages = ["yamlfmt;json;matrix/a.json"], macos_arm64 = True)]),
            ["yamlfmt:format:yaml:linux_x86_64", "yamlfmt:format:yaml:macos_arm64"],
        ),
        expect_equal(
            "a real result proves its own class and not another",
            [
                unproven_claims([dict(record, platforms = ["linux_x86_64"])], [real_result_evidence({"name": "r", "tool": "yamlfmt", "capability": "format", "class": "yaml"})]),
                unproven_claims([dict(record, platforms = ["linux_x86_64"])], [real_result_evidence({"name": "r", "tool": "yamlfmt", "capability": "format", "class": "json"})]),
            ],
            [[], ["yamlfmt:format:yaml:linux_x86_64"]],
        ),
        expect_equal(
            "a case for another tool is not evidence",
            unproven_claims([record], [dict(case, tool_names = ["yamllint"], macos_arm64 = True)]),
            ["yamlfmt:format:yaml:linux_x86_64", "yamlfmt:format:yaml:macos_arm64"],
        ),
        expect_equal(
            "a rustfmt_from_toolchain case proves a rustfmt claim",
            unproven_claims([dict(record, tool = "rustfmt")], [dict(case, tool_names = [], rustfmt_from_toolchain = True, macos_arm64 = True)]),
            [],
        ),
        expect_equal(
            "an upstream_tools case proves nothing",
            unproven_claims([record], [dict(case, tool_names = [], upstream_tools = ["yamlfmt"], macos_arm64 = True)]),
            ["yamlfmt:format:yaml:linux_x86_64", "yamlfmt:format:yaml:macos_arm64"],
        ),
        expect_equal(
            "matrix_case_size defaults to small and takes the case size",
            [matrix_case_size({}), matrix_case_size({"size": "medium"})],
            ["small", "medium"],
        ),
        expect_equal(
            "matrix_case_tools plain, toolchain and upstream shapes",
            [matrix_case_tools({"tool_names": ["a"]}), matrix_case_tools({"rustfmt_from_toolchain": True}), matrix_case_tools({"upstream_tools": ["b"]})],
            [["a"], ["rustfmt"], []],
        ),
        expect_equal(
            "windows_arm64 is a valid unsupported platform",
            support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single", "unsupported": {"windows_arm64": "no build"}}),
            "",
        ),
        expect_equal(
            "unknown platform in platforms is rejected",
            support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_amd64"], "state": "known", "tool": "keep_sorted", "transport": "single"}),
            "support: unknown platform 'linux_amd64' for tool 'keep_sorted'",
        ),
    ]

def _canonical(cells):
    """Maps toolchain cell names to support platform names (amd64 is x86_64)."""
    return [cell.replace("amd64", "x86_64") for cell in cells]

def _toolchain_platforms():
    return {
        "credo": _canonical(lang_cells("elixir")),
        "dialyzer": _canonical(ERLANG_CELLS.keys()),
        "dart": sorted(DART_PLATFORMS.keys()),
        "elvis": _canonical(ERLANG_CELLS.keys()),
        "erlfmt": _canonical(ERLANG_CELLS.keys()),
        "julia_format": sorted(JULIA_PLATFORMS.keys()),
        "julialint": sorted(JULIA_PLATFORMS.keys()),
        "mix_format": _canonical(lang_cells("elixir")),
        "qmlformat": [name for name, cell in QT_CELLS.items() if not getattr(cell, "blocker", "")],
        "qmllint": [name for name, cell in QT_CELLS.items() if not getattr(cell, "blocker", "")],
    }

_COMPILER_AND_MARKUP_TOOLS = ["dscanner", "eslint", "flang", "fortitude", "fsc", "ghc", "graphql_eslint", "jet", "ldc", "luals", "markdown_check", "mbake", "ocaml", "prettier", "stylelint", "swiftc", "tsc", "zig", "zig_ast_check"]

_CONFIG_INFRA_DOC_TOOLS = ["ansible_lint", "asciidoctor", "cfn_lint", "checkmake", "chktex", "cue", "deadnix", "djlint", "flatc", "gersemi", "gplint", "hadolint", "helm", "jsonnet_lint", "jsonnetfmt", "keep_sorted", "kubeconform", "latexindent", "nixfmt", "opa", "pkl", "redocly", "regal", "shellcheck", "terraform", "thrift", "tflint", "trivy_config", "typstyle", "vale", "yamlfmt", "yamllint"]

def unrecorded_classes(adapters, records):
    """Returns the sorted tool, capability and class keys of the adapters that no record names."""
    recorded = {
        ":".join([record["tool"], record["capability"], class_id]): True
        for record in records
        for class_id in record["classes"]
    }
    wanted = [
        ":".join([tool, capability, class_id])
        for tool, capabilities in adapters.items()
        for capability, classes in capabilities.items()
        for class_id in classes
    ]
    return sorted([key for key in wanted if key not in recorded])

def _toolchain_checks():
    """Checks toolchain-supplied claims stay inside the toolchain and cover all platforms."""
    checks = []
    cells = _toolchain_platforms()
    for record in SUPPORT_RECORDS:
        tool = record["tool"]
        label = tool + " " + record["capability"]
        if tool in cells:
            checks.append(expect_equal(
                label + " claims stay inside its toolchain platforms",
                [p for p in record["platforms"] if p not in cells[tool]],
                [],
            ))
        checks.append(expect_equal(
            label + " platforms plus unsupported cover every platform",
            sorted(record["platforms"] + record.get("unsupported", {}).keys()),
            sorted(SUPPORT_PLATFORMS),
        ))
    return checks

def _record_checks(wired, artifact_platforms):
    """Builds the per-record checks over every support record."""
    checks = []
    for record in SUPPORT_RECORDS:
        tool = record["tool"]
        capability = record["capability"]
        label = record["family"] + " " + tool + " " + capability
        checks.append(expect_equal(
            label + " record is valid",
            support_record_error(record),
            "",
        ))
        if record["state"] == "known":
            checks.append(expect_equal(
                label + " is known, so its wiring is not gated",
                support_record_gap_error(record, {}),
                "",
            ))
            continue
        checks.append(expect_equal(
            label + " is checked for wiring",
            support_record_gap_error(record, _without(wired, tool, capability)),
            "support: " + tool + " " + capability + " is " + record["state"] + " but has no wired aspect (not silently clean)",
        ))
        if tool in artifact_platforms:
            checks.append(expect_equal(
                label + " platforms are pinned",
                unpinned_platforms(tool, record["platforms"], artifact_platforms[tool]),
                [],
            ))
    return checks

def support_unit_tests(name):
    wired = real_wired_capabilities()
    terraform = {r["capability"]: r["platforms"] for r in SUPPORT_RECORDS if r["tool"] == "terraform"}
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("a row without platforms runs on every support platform", sorted(row(capability = "lint")["platforms"]), sorted(SUPPORT_PLATFORMS)),
            expect_equal("a row may narrow its platforms", row(platforms = ["macos_arm64"])["platforms"], ["macos_arm64"]),
            expect_equal(
                "support schema validates",
                support_schema_error(),
                "",
            ),
            expect_equal(
                "every class of every adapter has a support record",
                unrecorded_classes(REAL_ADAPTERS, SUPPORT_RECORDS),
                [],
            ),
            expect_equal(
                "a class without a record is reported",
                unrecorded_classes({"eslint": {"lint": ["javascript", "jsx"]}}, [{"capability": "lint", "classes": ["javascript"], "tool": "eslint"}]),
                ["eslint:lint:jsx"],
            ),
            expect_equal(
                "every supported record is wired and pinned",
                [err for err in [support_record_gap_error(record, wired) for record in SUPPORT_RECORDS] if err],
                [],
            ),
            expect_equal(
                "nix and rego claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] in ["deadnix", "nixfmt", "opa", "regal"]], RUNNER_MATRIX_CASES),
                [],
            ),
            expect_equal(
                "buf claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] == "buf"], RUNNER_MATRIX_CASES),
                [],
            ),
            expect_equal(
                "capnp and thrift claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] in ["capnp", "thrift"]], RUNNER_MATRIX_CASES),
                [],
            ),
            expect_equal(
                "hlint claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] == "hlint"], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "ormolu claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] == "ormolu"], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "zanuda claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] == "zanuda"], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "Go tool claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] in ["errcheck", "gofumpt", "govet", "gotype", "modfmt", "staticcheck"]], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "nvcc_syntax claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] == "nvcc_syntax"], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "compiler, markup and stylesheet tool claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] in _COMPILER_AND_MARKUP_TOOLS], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "dialyzer claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] == "dialyzer"], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "clang_syntax claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] == "clang_syntax"], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "clang_tidy claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] == "clang_tidy"], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "clippy and rustc claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] in ["clippy", "rustc"]], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "config, infrastructure and document tools claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] in _CONFIG_INFRA_DOC_TOOLS], RUNNER_MATRIX_CASES + [real_result_evidence(c) for c in REAL_RESULT_CASES]),
                [],
            ),
            expect_equal(
                "perl claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] in ["perlcritic", "perltidy"]], RUNNER_MATRIX_CASES),
                [],
            ),
            expect_equal(
                "php claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] in ["phpcs", "phpstan"]], RUNNER_MATRIX_CASES),
                [],
            ),
            expect_equal(
                "ruby claims are proven",
                unproven_claims([r for r in SUPPORT_RECORDS if r["tool"] in ["rubocop"]], RUNNER_MATRIX_CASES),
                [],
            ),
            expect_equal(
                "terraform typecheck record covers the format platforms",
                terraform["typecheck"],
                terraform["format"],
            ),
            expect_equal(
                "support fills in artifact and execution defaults",
                [
                    support(capability = "lint", classes = ["text"], context = "owned", family = "text", fix = "supported", platforms = ["linux_x86_64"], state = "qualified", tool = "keep_sorted", transport = "batched"),
                    support(artifact = "missing", capability = "lint", classes = ["text"], context = "owned", execution = "delegated", family = "text", fix = "supported", platforms = [], state = "known", tool = "keep_sorted", transport = "batched"),
                ],
                [
                    {"artifact": "pinned", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "qualified", "tool": "keep_sorted", "transport": "batched"},
                    {"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "delegated", "family": "text", "fix": "supported", "platforms": [], "state": "known", "tool": "keep_sorted", "transport": "batched"},
                ],
            ),
            expect_equal(
                "supported record without a pinned artifact is an actionable failure",
                support_record_gap_error({"artifact": "missing", "capability": "lint", "state": "supported", "tool": "keep_sorted"}, {"keep_sorted": ["lint"]}),
                "support: keep_sorted lint is supported but has no pinned artifact",
            ),
            expect_equal(
                "known record is not gated",
                support_record_gap_error({"artifact": "missing", "capability": "lint", "state": "known", "tool": "keep_sorted"}, {}),
                "",
            ),
            expect_equal(
                "qualified record without wiring is an actionable failure",
                support_record_gap_error({"artifact": "pinned", "capability": "lint", "state": "qualified", "tool": "keep_sorted"}, {}),
                "support: keep_sorted lint is qualified but has no wired aspect (not silently clean)",
            ),
            expect_equal(
                "an unbuilt known record may have no platforms",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "check_only", "platforms": [], "state": "known", "tool": "keep_sorted", "transport": "single", "unsupported": {"linux_arm64": "no build", "linux_x86_64": "no build", "macos_arm64": "no build", "windows_arm64": "no build", "windows_x86_64": "no build"}}),
                "",
            ),
            expect_equal(
                "empty platforms need every platform unsupported",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "check_only", "platforms": [], "state": "known", "tool": "keep_sorted", "transport": "single", "unsupported": {"linux_x86_64": "no build"}}),
                "support: tool 'keep_sorted' needs a non-empty platform list",
            ),
            expect_equal(
                "empty platforms are rejected for a supported record",
                support_record_error({"artifact": "pinned", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "check_only", "platforms": [], "state": "supported", "tool": "keep_sorted", "transport": "single", "unsupported": {"linux_arm64": "no build", "linux_x86_64": "no build", "macos_arm64": "no build", "windows_arm64": "no build", "windows_x86_64": "no build"}}),
                "support: tool 'keep_sorted' needs a non-empty platform list",
            ),
            expect_equal(
                "empty platforms are rejected for a qualified record",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "check_only", "platforms": [], "state": "qualified", "tool": "keep_sorted", "transport": "single", "unsupported": {"linux_arm64": "no build", "linux_x86_64": "no build", "macos_arm64": "no build", "windows_arm64": "no build", "windows_x86_64": "no build"}}),
                "support: tool 'keep_sorted' needs a non-empty platform list",
            ),
            expect_equal(
                "only tools with no build anywhere are unpinned",
                [support_unpinned_tools("lint"), support_unpinned_tools("format")],
                [{}, {}],
            ),
            expect_equal(
                "an unbuilt record maps to its unsupported platforms",
                support_unpinned_tools("lint", [{"artifact": "missing", "capability": "lint", "platforms": [], "state": "known", "tool": "keep_sorted", "unsupported": {"linux_arm64": "no build", "linux_x86_64": "no build", "macos_arm64": "no build", "windows_arm64": "no build", "windows_x86_64": "no build"}}]),
                {"keep_sorted": ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]},
            ),
            expect_equal(
                "valid unsupported platform is accepted",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single", "unsupported": {"windows_x86_64": "no build"}}),
                "",
            ),
            expect_equal(
                "unsupported overlapping platforms is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single", "unsupported": {"linux_x86_64": "no build"}}),
                "support: platform 'linux_x86_64' is both supported and unsupported for tool 'keep_sorted'",
            ),
            expect_equal(
                "unknown unsupported platform is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single", "unsupported": {"plan9_x86_64": "no build"}}),
                "support: unknown unsupported platform 'plan9_x86_64' for tool 'keep_sorted'",
            ),
            expect_equal(
                "non-dict unsupported is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single", "unsupported": ["windows_x86_64"]}),
                "support: tool 'keep_sorted' needs 'unsupported' to map each platform to a one-line reason",
            ),
            expect_equal(
                "empty unsupported reason is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single", "unsupported": {"windows_x86_64": ""}}),
                "support: tool 'keep_sorted' needs 'unsupported' to map each platform to a one-line reason",
            ),
            expect_equal(
                "multi-line unsupported reason is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single", "unsupported": {"windows_x86_64": "one\ntwo"}}),
                "support: tool 'keep_sorted' needs 'unsupported' to map each platform to a one-line reason",
            ),
            expect_equal(
                "unknown tool is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "not_a_tool", "transport": "single"}),
                "support: unknown tool 'not_a_tool': not in the real adapter registry",
            ),
            expect_equal(
                "unknown capability is rejected",
                support_record_error({"artifact": "missing", "capability": "audit", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single"}),
                "support: unknown capability 'audit' for tool 'keep_sorted'",
            ),
            expect_equal(
                "a capability the tool lacks is rejected",
                support_record_error({"artifact": "missing", "capability": "format", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single"}),
                "support: tool 'keep_sorted' has no 'format' capability",
            ),
            expect_equal(
                "unclassified class is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["not_a_class"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single"}),
                "support: tool 'keep_sorted' names unclassified class 'not_a_class'",
            ),
            expect_equal(
                "wrong family is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "python", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single"}),
                "support: class 'text' belongs to family 'text', not 'python'",
            ),
            expect_equal(
                "class outside adapter support is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["python"], "context": "owned", "execution": "direct", "family": "python", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single"}),
                "support: class 'python' is outside 'keep_sorted lint' adapter support",
            ),
            expect_equal(
                "bad execution is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "fork", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single"}),
                "support: tool 'keep_sorted' needs execution 'direct' or 'delegated', got 'fork'",
            ),
            expect_equal(
                "bad fix is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "rewrite", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "single"}),
                "support: tool 'keep_sorted' needs fix 'supported' or 'check_only', got 'rewrite'",
            ),
            expect_equal(
                "bad state is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "maybe", "tool": "keep_sorted", "transport": "single"}),
                "support: tool 'keep_sorted' needs state 'known', 'supported' or 'qualified', got 'maybe'",
            ),
            expect_equal(
                "missing transport is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted"}),
                "support: record is missing field 'transport'",
            ),
            expect_equal(
                "bad transport is rejected",
                support_record_error({"artifact": "missing", "capability": "lint", "classes": ["text"], "context": "owned", "execution": "direct", "family": "text", "fix": "supported", "platforms": ["linux_x86_64"], "state": "known", "tool": "keep_sorted", "transport": "parcel"}),
                "support: tool 'keep_sorted' needs transport 'batched' or 'single', got 'parcel'",
            ),
            expect_equal(
                "no registry release asset duplicates an upstream pin",
                sorted([
                    tool + " " + platform
                    for tool, platforms in _artifact_platforms().items()
                    for platform in platforms
                    if platform in _RELEASED.get(tool, [])
                ]),
                [],
            ),
        ] + _evidence_checks() + _toolchain_checks() + _record_checks(real_wired_capabilities(), _artifact_platforms()),
    )
