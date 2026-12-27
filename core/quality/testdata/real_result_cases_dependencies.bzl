"""Cases whose finding needs the content of a third-party dependency."""

load(":real_result_case_kinds.bzl", "EVERY_PLATFORM", "split_case", "typecheck_case")

visibility("private")

def _dependency_case(tool, cls, target, file, finding, **extra):
    """Returns a case that fails when the tool cannot read the dependency of target."""
    return typecheck_case(tool, cls, "dependency", target, [tool, file, finding], ["Fatal error"]) | extra

DEPENDENCY_CASES = [
    _dependency_case("buf", "protobuf", "//core/quality/testdata/buf_dirty:external_type_dirty", "external_type_dirty.proto", "found enum type"),
    split_case("clang_tidy", "lint", "c", "dependency", "//core/quality/testdata/clang_syntax:external_type_dirty", "external_type_dirty.c", "incompatible type", "cc_tidy"),
    _dependency_case("dart", "dart", "//dart/tests/conformance:lock_type_dirty", "lock_type_dirty.dart", "invalid_assignment"),
    _dependency_case("gotype", "go", "//go/tests/conformance:lock_type_dirty", "lock_type_dirty.go", "cannot use", typecheck_subject = True),
    _dependency_case("jet", "julia", "//julia/tests/conformance:LockTypeDirty", "LockTypeDirty.jl", "MethodError", config = "default") | EVERY_PLATFORM,
    _dependency_case("luals", "lua", "//lua/tests/conformance:lock_type_dirty", "lock_type_dirty.lua", "redundant-parameter") | EVERY_PLATFORM,
    _dependency_case("phpstan", "php", "//php/tests/fixtures/composer:factory_type_dirty", "FactoryTypeDirty.php", "expects string, int given", config = "default"),
    _dependency_case("terraform", "terraform", "//terraform/tests/conformance:provider_type_dirty", "provider_type_dirty/main.tf", "Unsupported argument"),
    _dependency_case("tsc", "typescript", "//typescript/tests/conformance:lock_type_dirty", "lock_type_dirty.ts", "TS2322") | EVERY_PLATFORM,
    typecheck_case("tsc", "typescript", "upstream_dependency", "//typescript/tests/conformance:upstream_lock_type_dirty", ["lock_type_dirty.ts", "TS2322"], ["Fatal error"]) | EVERY_PLATFORM,
    _dependency_case("ty", "python", "//python/tests/conformance:lock_type_dirty", "lock_type_dirty.py", "invalid-assignment"),
]
