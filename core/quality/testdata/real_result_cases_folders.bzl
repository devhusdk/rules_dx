"""Real-result cases for sources that run on the config of their folder."""

load(":folder_configs.bzl", "FOLDER_TOOLS", "folder_paths")

visibility("private")

def _case(tool, kind, target, reported, clean, config = "folder_configs", capability = None, file = None):
    row = FOLDER_TOOLS[tool]
    return {
        "name": "real_result_%s_folder_%s" % (tool, kind),
        "target": "//core/quality/testdata/folder_configs:" + target,
        "config": config,
        "tool": tool,
        "capability": capability or row.capability,
        "class": row.source_class,
        "contains": [],
        "absent": ["Fatal error"],
        "reported": [{"tool": tool, "path": path} for path in folder_paths(reported, file or row.file)],
        "clean": [{"tool": tool, "path": path} for path in folder_paths(clean, file or row.file)],
    }

FOLDER_CASES = [
    _case(tool, "nearest", row.source_class, reported = ["outside", "relaxed/strict"], clean = ["relaxed", "relaxed/below"])
    for tool, row in FOLDER_TOOLS.items()
] + [
    {
        "name": "real_result_ruff_hinted",
        "target": "//core/quality/testdata/folder_configs:hinted_python",
        "config": "folder_configs",
        "tool": "ruff",
        "capability": "lint",
        "class": "python",
        "contains": ["Q000", "File would be reformatted"],
        "absent": ["Fatal error"],
    },
    _case("clang_tidy", "hinted", "hinted_c", reported = ["relaxed"], clean = []),
    _case("swift_format", "hinted", "hinted_swift", reported = [], clean = ["relaxed"]),
    _case("swift_lint", "hinted", "hinted_swift", reported = ["relaxed"], clean = []) | {
        "contains": ["NeverForceUnwrap"],
        "absent": ["AddLines", "Indentation", "LineLength"],
    },
    _case("psscriptanalyzer", "formatted", "powershell", reported = ["outside", "relaxed/strict"], clean = ["relaxed", "relaxed/below"], capability = "format"),
    _case("qmllint", "typed", "qml", reported = [], clean = ["outside", "relaxed", "relaxed/below", "relaxed/strict"], capability = "typecheck"),
    _case("sqlfluff", "formatted", "sql", reported = ["outside", "relaxed/strict"], clean = ["relaxed", "relaxed/below"], capability = "format"),
    _case("clang_tidy", "profiled", "profiled_c", reported = ["relaxed/strict"], clean = ["outside"], config = "workspace"),
    _case("clang_tidy", "strict_header", "strict_header_c", reported = ["relaxed"], clean = [], file = "sign.h"),
    _case("clang_tidy", "relaxed_header", "relaxed_header_c", reported = [], clean = ["relaxed"], file = "sign.h"),
]
