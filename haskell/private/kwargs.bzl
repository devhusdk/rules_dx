"""Keyword-argument defaults shared by the haskell wrappers."""

load("//core:platform_support.bzl", "compatible_with", "lang_cells", "lang_support")
load("//core:wrapper.bzl", "dx_language_kwargs", "dx_warnings_as_errors")
load("//haskell/private/toolchain:pins.bzl", "CELLS")

visibility("public")

HASKELL_CELLS = lang_cells("haskell")

PLATFORM_SUPPORT = lang_support("haskell", CELLS)

HASKELL_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

def haskell_compatible_with():
    """Returns HASKELL_COMPATIBLE_WITH for generated BUILD files, which pass calls and literals, never names."""
    return HASKELL_COMPATIBLE_WITH

_GHCOPTS_OFF = [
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

DEFAULT_LIBRARY_GHCOPTS = ["-Weverything"] + _GHCOPTS_OFF

DEFAULT_GHCOPTS = DEFAULT_LIBRARY_GHCOPTS + ["-Wno-missing-export-lists"]

_WARNINGS_AS_ERRORS_GHCOPTS = ["-Werror"]

# Why: GHC 9.12 panics in its preprocess step when -Werror promotes a misplaced LANGUAGE or OPTIONS_GHC pragma, so that one warning stays a warning; the compile check still reports it as a finding.
# Upstream: held (ghc/ghc)
PANIC_FREE_GHCOPTS = ["-Wwarn=misplaced-pragmas"]

# Why: rules_haskell passes -fno-version-macros after ghcopts for a target without a version, and Cabal always defines the MIN_VERSION macros. GHC also reads a missing version as 0.
_DEFAULT_VERSION = "0"

def haskell_upstream_kwargs(kwargs, library = False):
    """Returns the rules_haskell kwargs with the default version, the default warnings, the user ghcopts, the warnings-as-errors flag and the panic-free tail."""
    upstream, warning_flags = dx_warnings_as_errors(kwargs, _WARNINGS_AS_ERRORS_GHCOPTS)
    defaults = DEFAULT_LIBRARY_GHCOPTS if library else DEFAULT_GHCOPTS
    upstream["ghcopts"] = defaults + (upstream.get("ghcopts") or []) + warning_flags + PANIC_FREE_GHCOPTS
    if upstream.get("version") == None:
        upstream["version"] = _DEFAULT_VERSION
    return upstream

def haskell_kwargs(kwargs):
    """Returns kwargs with the Haskell platform guard appended."""
    return dx_language_kwargs(kwargs, HASKELL_COMPATIBLE_WITH)
