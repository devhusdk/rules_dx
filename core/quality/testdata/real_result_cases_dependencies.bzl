"""Typecheck cases whose finding needs the types of a third-party dependency."""

load(":real_result_case_kinds.bzl", "typecheck_case")

visibility("private")

def _dependency_case(tool, cls, target, file, finding, **extra):
    """Returns a case that fails when the tool cannot read the dependency of target."""
    return typecheck_case(tool, cls, "dependency", target, [tool, file, finding], ["Fatal error"]) | extra

DEPENDENCY_CASES = [
    _dependency_case("dart", "dart", "//dart/tests/conformance:lock_type_dirty", "lock_type_dirty.dart", "invalid_assignment"),
    _dependency_case("dialyzer", "elixir", "//elixir/tests/conformance:lock_type_dirty", "lock_type_dirty", "invalid_contract"),
    _dependency_case("gotype", "go", "//go/tests/conformance:lock_type_dirty", "lock_type_dirty.go", "cannot use", typecheck_subject = True),
    _dependency_case("jet", "julia", "//julia/tests/conformance:LockTypeDirty", "LockTypeDirty.jl", "MethodError"),
    _dependency_case("luals", "lua", "//lua/tests/conformance:lock_type_dirty", "lock_type_dirty.lua", "redundant-parameter"),
    _dependency_case("phpstan", "php", "//php/tests/fixtures/composer:factory_type_dirty", "FactoryTypeDirty.php", "expects string, int given"),
    _dependency_case("tsc", "typescript", "//typescript/tests/conformance:lock_type_dirty", "lock_type_dirty.ts", "TS2322"),
    _dependency_case("ty", "python", "//python/tests/conformance:lock_type_dirty", "lock_type_dirty.py", "invalid-assignment"),
]
