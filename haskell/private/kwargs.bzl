"""Keyword-argument defaults shared by the haskell wrappers."""

load("//core:platform_support.bzl", "compatible_with", "lang_cells", "lang_support")
load("//core:wrapper.bzl", "dx_language_kwargs", "dx_warnings_as_errors")
load("//haskell/private/toolchain:pins.bzl", "CELLS")

HASKELL_CELLS = lang_cells("haskell")

PLATFORM_SUPPORT = lang_support("haskell", CELLS, HASKELL_CELLS, "//haskell/private/toolchain")

HASKELL_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

STANDARD_GHCOPTS = [
    "-Wincomplete-patterns",
    "-Wincomplete-uni-patterns",
    "-Wincomplete-record-updates",
    "-Woverlapping-patterns",
    "-Wmissing-fields",
    "-Wmissing-methods",
    "-Woverflowed-literals",
    "-Wempty-enumerations",
    "-Wunused-do-bind",
    "-Wwrong-do-bind",
    "-Wunbanged-strict-patterns",
    "-Winaccessible-code",
    "-Wtyped-holes",
    "-Wnoncanonical-monad-instances",
    "-Wnoncanonical-monoid-instances",
    "-Wunrecognised-pragmas",
    "-Wmisplaced-pragmas",
]

STRICT_GHCOPTS_OFF = [
    "-Wno-implicit-prelude",
    "-Wno-missing-safe-haskell-mode",
    "-Wno-unsafe",
    "-Wno-safe",
    "-Wno-trustworthy-safe",
    "-Wno-inferred-safe-imports",
    "-Wno-missed-specialisations",
    "-Wno-all-missed-specialisations",
    "-Wno-missing-kind-signatures",
    "-Wno-missing-role-annotations",
    "-Wno-prepositive-qualified-module",
    "-Wno-missing-local-signatures",
    "-Wno-monomorphism-restriction",
]

STRICT_LIBRARY_GHCOPTS = ["-Weverything"] + STRICT_GHCOPTS_OFF

STRICT_GHCOPTS = STRICT_LIBRARY_GHCOPTS + ["-Wno-missing-export-lists"]

DEFAULT_GHCOPTS = select({
    Label("//config:config_tier_strict"): STRICT_GHCOPTS,
    "//conditions:default": STANDARD_GHCOPTS,
})

DEFAULT_LIBRARY_GHCOPTS = select({
    Label("//config:config_tier_strict"): STRICT_LIBRARY_GHCOPTS,
    "//conditions:default": STANDARD_GHCOPTS,
})

_WARNINGS_AS_ERRORS_GHCOPTS = ["-Werror"]

def haskell_upstream_kwargs(kwargs, library = False):
    """Returns the rules_haskell kwargs with the tier warnings, the user ghcopts and the warnings-as-errors flag."""
    upstream, warning_flags = dx_warnings_as_errors(kwargs, _WARNINGS_AS_ERRORS_GHCOPTS)
    defaults = DEFAULT_LIBRARY_GHCOPTS if library else DEFAULT_GHCOPTS
    upstream["ghcopts"] = defaults + (upstream.get("ghcopts") or []) + warning_flags
    return upstream

def haskell_kwargs(kwargs):
    """Returns kwargs with the Haskell platform guard appended."""
    return dx_language_kwargs(kwargs, [], HASKELL_COMPATIBLE_WITH)
