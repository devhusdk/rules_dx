"""Case constructors shared by the real-result family case files."""

load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load(":runner_matrix_tests.bzl", "PLATFORM_FLAGS")

visibility("private")

EVERY_PLATFORM = {flag: True for flag in PLATFORM_FLAGS}

def split_case(tool, capability, cls, kind, target, file, finding, config = "shared"):
    """Returns a clean or dirty case for one tool on one target."""
    clean = kind.endswith("clean")
    return ({"clean": [{"tool": tool, "path": file}]} if clean else {}) | {
        "name": "real_result_%s_%s" % (tool, kind),
        "target": target,
        "config": config,
        "tool": tool,
        "capability": capability,
        "class": cls,
        "contains": [tool, file] + ([] if clean else [finding]),
        "absent": ["Fatal error"] + ([finding] if clean else []),
    }

def typecheck_case(tool, cls, kind, target, contains, absent, config = "shared"):
    """Returns a typecheck case for one tool on one target."""
    return {
        "name": "real_result_%s_typecheck_%s" % (tool, kind),
        "target": target,
        "config": config,
        "tool": tool,
        "capability": "typecheck",
        "class": cls,
        "contains": contains,
        "absent": absent,
    }

def shipped_dirty_case(tool, cls, target, contains, absent):
    """Returns a lint case on a shipped_dirty fixture."""
    return {
        "name": "real_result_%s_shipped_dirty" % tool,
        "target": "//core/quality/testdata/shipped_dirty:" + target,
        "config": "shared",
        "tool": tool,
        "capability": "lint",
        "class": cls,
        "contains": contains,
        "absent": absent,
    }

def split_clean_case(tool, source_class, target, contains, paths):
    """Returns a clean format case for one tool on one target."""
    return {
        "name": "real_result_%s_format_clean" % tool,
        "target": target,
        "config": "shared",
        "tool": tool,
        "capability": "format",
        "class": source_class,
        "contains": contains,
        "absent": ["Fatal error", "panicked"],
        "clean": [{"tool": tool, "path": path} for path in paths],
    } | EVERY_PLATFORM

def gated_lint_case(tool, cls, kind, target, contains, absent, config = "shared"):
    """Returns a lint case on code that differs per platform; it runs on the cross test runner only, so one host lints for every platform a case names."""
    return {
        "name": "real_result_%s_%s" % (tool, kind),
        "target": target,
        "config": config,
        "tool": tool,
        "capability": "lint",
        "class": cls,
        "contains": contains,
        "absent": absent,
        "target_compatible_with": cross_tests_compatible_with(),
    }
