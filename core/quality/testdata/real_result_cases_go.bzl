"""Real-result cases for Go tools."""

load(":real_result_case_kinds.bzl", "split_case")

visibility("private")

def _go_case(tool, capability, kind, target, contains, absent, config = "shared", **extra):
    return extra | {
        "name": "real_result_" + tool + "_" + kind,
        "target": target,
        "config": config,
        "tool": tool,
        "capability": capability,
        "class": "go",
        "contains": contains,
        "absent": absent,
        "linux_arm64": True,
        "macos_arm64": True,
        "windows_x86_64": True,
        "windows_arm64": True,
    }

GO_CASES = [
    _go_case("errcheck", "lint", "clean", "//go/tests/fixtures/errcheck:clean", ["errcheck"], ["unchecked error"]),
    _go_case("errcheck", "lint", "dirty", "//go/tests/fixtures/errcheck:dirty", ["unchecked error"], []),
    _go_case("govet", "lint", "clean", "//go/tests/fixtures/govet:clean", ["govet"], ["non-constant format string"]),
    _go_case("govet", "lint", "dirty", "//go/tests/fixtures/govet:dirty", ["non-constant format string"], []),
    _go_case("gotype", "typecheck", "clean", "//go/tests/fixtures/gotype:clean", ["gotype"], ["cannot use"]),
    _go_case("gotype", "typecheck", "dirty", "//go/tests/fixtures/gotype:broken", ["cannot use"], [], typecheck_subject = True),
    _go_case("gotype", "typecheck", "test_clean", "//go/tests/fixtures/gotype:external_test", ["gotype"], ["cannot use"]),
    _go_case("gotype", "typecheck", "deep", "//go/tests/fixtures/gotype:deep", ["gotype"], ["no export data", "could not import", "cannot use"]),
    _go_case("govet", "lint", "deep", "//go/tests/fixtures/gotype:deep", ["govet"], ["no export data", "could not import"]),
    _go_case("staticcheck", "lint", "clean", "//go/tests/fixtures/staticcheck:clean", ["staticcheck"], ["SA4017"]),
    _go_case("staticcheck", "lint", "dirty", "//go/tests/fixtures/staticcheck:dirty", ["SA4017", "double", "U1000", "unusedHelper"], []),
    _go_case("staticcheck", "lint", "shipped_config", "//go/tests/fixtures/staticcheck:initialisms_shipped", ["staticcheck"], ["ST1003"]),
    _go_case("staticcheck", "lint", "opt_in", "//go/tests/fixtures/staticcheck:initialisms_opt_in", ["ST1003", "HttpServer"], []),
    _go_case("staticcheck", "lint", "initialisms", "//go/tests/fixtures/staticcheck:initialisms_custom", ["staticcheck"], ["ST1003"]),
    _go_case("staticcheck", "lint", "unused_value", "//go/tests/fixtures/staticcheck:unused_value", ["SA4006", "this value of n is never used"], []),
    _go_case("govet", "lint", "shadow", "//go/tests/fixtures/govet:shadowed", ["declaration of"], []),
    _go_case("govet", "lint", "shadow_excluded", "//go/tests/fixtures/govet:shadowed_excluded", ["govet"], ["declaration of"]),
    _go_case("govet", "lint", "forvar", "//go/tests/fixtures/govet:loopvar", ["copying variable is unneeded"], []),
    _go_case("govet", "lint", "errorlint", "//go/tests/fixtures/govet:errorlint", ["comparing with == will fail on wrapped errors"], []),
    _go_case("govet", "lint", "exhaustive", "//go/tests/fixtures/govet:exhaustive", ["missing cases in expression switch: Blue"], []),
    _go_case("govet", "lint", "exitdefer", "//go/tests/fixtures/govet:exitdefer", ["the call deferred on line 14 never runs"], []),
    _go_case("govet", "lint", "exitdefer_clean", "//go/tests/fixtures/govet:exitdefer_clean", ["govet"], ["never runs"]),
    _go_case("govet", "lint", "insecuretls", "//go/tests/fixtures/govet:insecuretls", ["InsecureSkipVerify accepts any certificate"], []),
    _go_case("govet", "lint", "insecuretls_clean", "//go/tests/fixtures/govet:insecuretls_clean", ["govet"], ["accepts any certificate"]),
    _go_case("govet", "lint", "noctx", "//go/tests/fixtures/govet:noctx", ["net/http.Get must not be called"], []),
    _go_case("govet", "lint", "bodyclose", "//go/tests/fixtures/govet:bodyclose", ["response body must be closed"], []),
    _go_case("govet", "lint", "sqlclosecheck", "//go/tests/fixtures/govet:sqlclosecheck", ["Rows/Stmt/NamedStmt was not closed"], []),
    _go_case("errcheck", "lint", "blank", "//go/tests/fixtures/errcheck:blank", ["unchecked error"], []),
    _go_case("errcheck", "lint", "blank_excluded", "//go/tests/fixtures/errcheck:blank_excluded", ["errcheck"], ["unchecked error"]),
    _go_case("errcheck", "lint", "assert", "//go/tests/fixtures/errcheck:assert", ["unchecked error", "assert.go"], []),
    _go_case("golint", "lint", "clean", "//go/tests/fixtures/golint:clean", ["errcheck", "govet", "staticcheck"], ["unchecked error", "non-constant format string", "SA4017"]),
    _go_case("golint", "lint", "dirty", "//go/tests/fixtures/golint:app", ["unchecked error", "non-constant format string", "app.go", "SA4017", "tagged_on.go"], ["gen.go"]),
    _go_case("errcheck", "lint", "override", "//go/tests/fixtures/errcheck:dirty", ["errcheck"], ["unchecked error"], config = "tool_overrides"),
    split_case("gofumpt", "format", "go", "clean", "//go/tests/conformance:conformance", "go/tests/conformance/greet.go", "file is not formatted", config = "default"),
    split_case("gofumpt", "format", "go", "unformatted", "//go/tests/conformance:format_dirty", "go/tests/conformance/format_dirty.go", "file is not formatted", config = "default"),
    split_case("modfmt", "format", "go", "clean", "//core/quality/testdata/split_sources:go_mod_clean", "core/quality/testdata/split_sources/mod_clean/go.mod", "file is not formatted", config = "default"),
    split_case("modfmt", "format", "go", "unformatted", "//core/quality/testdata/split_sources:go_mod_unformatted", "core/quality/testdata/split_sources/mod_dirty/go.mod", "file is not formatted", config = "default"),
]
