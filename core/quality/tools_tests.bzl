"""Gate: the combined tool list is ordered by id, each family file owns distinct tools, and checkers ship a config."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load(":tools.bzl", "FAMILY_TOOLS", "TOOLS")

visibility("private")

_COMPILER = "compiler or compile check; its warnings come from compiler flags"
_SCHEMA = "schema compiler or validator with no rule set to configure"
_FIXED = "checks one fixed property with no rule set to configure"

CONFIG_EXEMPT = {
    "avro_tools": _SCHEMA,
    "capnp": _SCHEMA,
    "clang_syntax": _COMPILER,
    "container_structure_test": "runs the image tests the user writes",
    "csc": _COMPILER,
    "cue": _SCHEMA,
    "elixirc": _COMPILER,
    "erlc": _COMPILER,
    "flang": _COMPILER,
    "flatc": _SCHEMA,
    "fsc": _COMPILER,
    "ghc": _COMPILER,
    "gotype": _COMPILER,
    "helm": "helm lint validates chart structure with no rule set to configure",
    "javac": _COMPILER,
    "keep_sorted": _FIXED,
    "kotlinc": _COMPILER,
    "ldc": _COMPILER,
    "notebook_outputs": _FIXED,
    "nvcc_syntax": _COMPILER,
    "ocaml": _COMPILER,
    "pkl": "evaluates modules with no rule set to configure",
    "rustc": _COMPILER,
    "scalac": _COMPILER,
    "swiftc": _COMPILER,
    "terraform": "terraform validate checks configuration with no rule set to configure",
    "thrift": _SCHEMA,
    "zig": _COMPILER,
    "zig_ast_check": _COMPILER,
}

CONFIG_DEBT = {
    "dialyzer": "warning flags are fixed in the adapter",
    "dscanner": "runs its built-in check set with no dscanner.ini",
    "jet": "runs report_package with fixed options",
    "sorbet": "the strictness sigil lives in each file",
    "trivy_image_config": "runs trivy's built-in image checks",
    "weeder": "roots come from the target, with no weeder.toml",
}

def _checkers():
    return [t for t in TOOLS if "lint" in t.adapters or "typecheck" in t.adapters]

def _ids(tools):
    return [t.id for t in tools]

def tools_unit_tests(name):
    owned = [t.id for rows in FAMILY_TOOLS.values() for t in rows]
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("the combined tool ids are ordered by id", _ids(TOOLS), sorted(_ids(TOOLS))),
            expect_equal("each tool is defined in exactly one family file", sorted(owned), sorted(_ids(TOOLS))),
            expect_equal(
                "every lint and typecheck tool ships a config, or an exemption",
                sorted([t.id for t in _checkers() if not t.config.ships_config and t.id not in CONFIG_EXEMPT and t.id not in CONFIG_DEBT]),
                [],
            ),
            expect_equal(
                "every config exemption and debt entry is still needed",
                sorted([id for id in CONFIG_EXEMPT.keys() + CONFIG_DEBT.keys() if id not in [t.id for t in _checkers() if not t.config.ships_config]]),
                [],
            ),
            expect_equal(
                "no tool is both exempt and config debt",
                [id for id in CONFIG_DEBT if id in CONFIG_EXEMPT],
                [],
            ),
        ],
    )
