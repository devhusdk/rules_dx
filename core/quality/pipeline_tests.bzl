"""Unit tests for pipeline construction."""

load("//core/testing:defs.bzl", "expect_equal", "expect_false", "expect_true", "starlark_test")
load(":pipeline.bzl", "aspect_capability_blocked", "aspect_direct_maps_or_error", "aspect_skipped_tools", "drop_pipeline_tool", "filter_pipeline_by_tools", "harness_pipeline", "ordered_pipeline_paths", "pipeline_stages", "prune_tool_generated_sources", "resolve_pipeline", "restrict_pipeline_classes", "stage_sources", "upstream_tags", "without_skipped_tools")
load(":policy.bzl", "pipeline_tool_error")

visibility(["//core/quality/tests"])

_ADAPTERS = {
    "fmt-a": {"format": ["rust"]},
    "lint-a": {"lint": ["python", "rust"]},
    "lint-b": {"lint": ["rust"]},
}

_CLASS_TO_FAMILY = {
    "python": "python",
    "rust": "rust",
}

_LINT_SELECTIONS = {
    "python": ["lint-a"],
    "rust": ["lint-a", "lint-b"],
}

_FORMAT_SELECTIONS = {
    "python": [],
    "rust": ["fmt-a"],
}

_EMPTY_SELECTIONS = {
    "python": [],
    "rust": [],
}

_DIRECT_SOURCES = {
    "python": ["src/main.py"],
    "rust": ["src/lib.rs", "src/main.rs"],
}

_SKIPPED_TOOL_CASES = [
    ("a tag of the user", ["gpu", "no-lint-pmd"], "lint", ["pmd"]),
    ("the tag of a private target", ["dx:no-lint-pmd"], "lint", ["pmd"]),
    ("two tools, one in both forms", ["no-lint-pmd", "dx:no-lint-pmd", "no-lint-clang_tidy"], "lint", ["pmd", "clang_tidy"]),
    ("no-lint alone", ["no-lint", "dx:no-lint"], "lint", []),
    ("another capability", ["no-lint-pmd"], "typecheck", []),
]

def pipeline_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "pipeline_tool_error is empty when every selected tool has an adapter",
                pipeline_tool_error(_LINT_SELECTIONS, _ADAPTERS),
                "",
            ),
            expect_equal(
                "pipeline_tool_error names a selected tool without an adapter, also in a family no target class has",
                pipeline_tool_error({"python": ["lint-a"], "unused": ["lint-z"]}, _ADAPTERS),
                "pipeline: unknown tool 'lint-z': not in the ruleset adapter registry",
            ),
            expect_equal(
                "pipeline_stages authorizes a tool for a class only through the class's own family",
                pipeline_stages(
                    ["rust", "python"],
                    "lint",
                    {"python": ["lint-b"], "rust": []},
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                [],
            ),
            expect_equal(
                "pipeline_stages skips a class no family owns and keeps the owned ones",
                pipeline_stages(
                    ["markdown", "rust"],
                    "lint",
                    _LINT_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                [
                    {"classes": ["rust"], "tool": "lint-a"},
                    {"classes": ["rust"], "tool": "lint-b"},
                ],
            ),
            expect_equal(
                "pipeline_stages counts a class listed twice once",
                pipeline_stages(
                    ["rust", "rust"],
                    "format",
                    _FORMAT_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                [{"classes": ["rust"], "tool": "fmt-a"}],
            ),
            expect_equal(
                "pipeline_stages builds lint union plus rust-only stage in tool order",
                pipeline_stages(
                    ["rust", "python"],
                    "lint",
                    _LINT_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                [
                    {"classes": ["python", "rust"], "tool": "lint-a"},
                    {"classes": ["rust"], "tool": "lint-b"},
                ],
            ),
            expect_equal(
                "pipeline_stages is independent of target class order",
                pipeline_stages(
                    ["python", "rust"],
                    "lint",
                    _LINT_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                pipeline_stages(
                    ["rust", "python"],
                    "lint",
                    _LINT_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
            ),
            expect_equal(
                "pipeline_stages restricts format to rust sources",
                pipeline_stages(
                    ["rust", "python"],
                    "format",
                    _FORMAT_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                [{"classes": ["rust"], "tool": "fmt-a"}],
            ),
            expect_equal(
                "pipeline_stages omits adapters without effective sources",
                pipeline_stages(
                    ["markdown"],
                    "lint",
                    _LINT_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                [],
            ),
            expect_equal(
                "pipeline_stages is empty for an unselected capability",
                pipeline_stages(
                    ["rust", "python"],
                    "typecheck",
                    _EMPTY_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                [],
            ),
            expect_equal(
                "aspect_direct_maps_or_error names a class holding a non-File member, which QualitySourcesInfo construction no longer flattens to find",
                aspect_direct_maps_or_error({"rust": depset(["src/lib.rs"])}, "t"),
                ([], {}, {}, {}, "t: QualitySourcesInfo class 'rust' holds a non-File member: string"),
            ),
            expect_equal(
                "stage_sources unions and sorts exact subsets",
                stage_sources(_DIRECT_SOURCES, ["rust", "python"]),
                ["src/lib.rs", "src/main.py", "src/main.rs"],
            ),
            expect_equal(
                "stage_sources ignores classes without direct sources",
                stage_sources({"rust": ["src/lib.rs"]}, ["rust", "python"]),
                ["src/lib.rs"],
            ),
            expect_equal(
                "resolve_pipeline carries exact per-stage source subsets",
                resolve_pipeline(
                    ["rust", "python"],
                    _DIRECT_SOURCES,
                    "lint",
                    _LINT_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                [
                    {
                        "classes": ["python", "rust"],
                        "sources": ["src/lib.rs", "src/main.py", "src/main.rs"],
                        "tool": "lint-a",
                    },
                    {
                        "classes": ["rust"],
                        "sources": ["src/lib.rs", "src/main.rs"],
                        "tool": "lint-b",
                    },
                ],
            ),
            expect_equal(
                "resolve_pipeline omits stages with no files present",
                resolve_pipeline(
                    ["rust", "python"],
                    {"rust": ["src/lib.rs"]},
                    "format",
                    _FORMAT_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                [
                    {
                        "classes": ["rust"],
                        "sources": ["src/lib.rs"],
                        "tool": "fmt-a",
                    },
                ],
            ),
            expect_equal(
                "resolve_pipeline is empty without effective sources",
                resolve_pipeline(
                    ["markdown"],
                    {"markdown": ["doc.md"]},
                    "lint",
                    _LINT_SELECTIONS,
                    _CLASS_TO_FAMILY,
                    _ADAPTERS,
                ),
                [],
            ),
            expect_equal(
                "filter_pipeline_by_tools keeps only allowed tools",
                filter_pipeline_by_tools(
                    [
                        {"classes": ["python", "rust"], "sources": ["src/main.py"], "tool": "lint-a"},
                        {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "lint-b"},
                    ],
                    ["lint-a"],
                ),
                [
                    {"classes": ["python", "rust"], "sources": ["src/main.py"], "tool": "lint-a"},
                ],
            ),
            expect_equal(
                "restrict_pipeline_classes keeps the owned classes of a classed tool and leaves the others",
                restrict_pipeline_classes(
                    [
                        {"classes": ["python", "rust"], "sources": ["src/lib.rs", "src/main.py"], "tool": "lint-a"},
                        {"classes": ["python"], "sources": ["src/main.py"], "tool": "lint-b"},
                        {"classes": ["python"], "sources": ["src/main.py"], "tool": "lint-c"},
                    ],
                    {"lint-a": ["rust"], "lint-b": ["rust"]},
                    {"python": ["src/main.py"], "rust": ["src/lib.rs"]},
                ),
                [
                    {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "lint-a"},
                    {"classes": ["python"], "sources": ["src/main.py"], "tool": "lint-c"},
                ],
            ),
            expect_equal(
                "harness_pipeline gives inherited sources only to the harness tool",
                harness_pipeline(
                    [
                        {"classes": ["rust"], "sources": ["src/lib.rs", "tests/own.rs"], "tool": "lint-a"},
                        {"classes": ["rust"], "sources": ["src/lib.rs", "tests/own.rs"], "tool": "lint-b"},
                        {"classes": ["python", "rust"], "sources": ["src/lib.rs"], "tool": "lint-c"},
                    ],
                    "lint-b",
                    {"rust": ["tests/own.rs"]},
                ),
                [
                    {"classes": ["rust"], "sources": ["tests/own.rs"], "tool": "lint-a"},
                    {"classes": ["rust"], "sources": ["src/lib.rs", "tests/own.rs"], "tool": "lint-b"},
                    {"classes": ["python", "rust"], "sources": ["tests/own.rs"], "tool": "lint-c"},
                ],
            ),
            expect_equal(
                "harness_pipeline drops a stage left with no own sources",
                harness_pipeline(
                    [
                        {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "lint-a"},
                        {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "lint-b"},
                    ],
                    "lint-b",
                    {},
                ),
                [
                    {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "lint-b"},
                ],
            ),
            expect_equal(
                "drop_pipeline_tool drops the target-coupled tool",
                drop_pipeline_tool(
                    [
                        {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "lint-a"},
                        {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "lint-b"},
                    ],
                    "lint-b",
                ),
                [
                    {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "lint-a"},
                ],
            ),
            expect_equal(
                "ordered_pipeline_paths unions and sorts stage sources",
                ordered_pipeline_paths([
                    {"classes": ["rust"], "sources": ["src/main.rs", "src/lib.rs"], "tool": "lint-b"},
                    {"classes": ["python", "rust"], "sources": ["src/lib.rs", "src/main.py"], "tool": "lint-a"},
                ]),
                ["src/lib.rs", "src/main.py", "src/main.rs"],
            ),
            expect_equal(
                "prune_tool_generated_sources drops generated paths and emptied stages",
                prune_tool_generated_sources(
                    [
                        {"classes": ["rust"], "sources": ["src/gen.rs", "src/lib.rs"], "tool": "fmt-a"},
                        {"classes": ["rust"], "sources": ["src/gen.rs"], "tool": "lint-b"},
                    ],
                    {"src/gen.rs": True},
                    "fmt-a",
                ),
                [
                    {"classes": ["rust"], "sources": ["src/lib.rs"], "tool": "fmt-a"},
                    {"classes": ["rust"], "sources": ["src/gen.rs"], "tool": "lint-b"},
                ],
            ),
            expect_equal(
                "upstream_tags keeps user tags in order and rewrites skip tags in place",
                upstream_tags(["cpu:4", "no-format", "no-lint", "block-network", "no-typecheck", "no-lint-clang_tidy"]),
                ["cpu:4", "dx:no-format", "dx:no-lint", "block-network", "dx:no-typecheck", "dx:no-lint-clang_tidy"],
            ),
            expect_equal(
                "upstream_tags leaves no plain no-<capability> tag",
                [tag for tag in upstream_tags(["no-format", "no-lint", "no-typecheck"]) if tag.startswith("no-")],
                [],
            ),
            expect_equal(
                "upstream_tags maps None to an empty list",
                upstream_tags(None),
                [],
            ),
            expect_equal(
                "without_skipped_tools drops only the named tool and names its files",
                without_skipped_tools(
                    [
                        {"classes": ["java"], "sources": ["src/A.java", "src/B.java"], "tool": "pmd"},
                        {"classes": ["java"], "sources": ["src/A.java"], "tool": "checkstyle"},
                    ],
                    ["clippy", "pmd"],
                ),
                (
                    [{"classes": ["java"], "sources": ["src/A.java"], "tool": "checkstyle"}],
                    ["pmd on src/A.java src/B.java: skipped, the target is tagged no-lint-pmd"],
                ),
            ),
            expect_true(
                "aspect_capability_blocked honors no-<capability>",
                aspect_capability_blocked(struct(tags = ["no-format"]), "format"),
            ),
            expect_true(
                "aspect_capability_blocked honors the upstream marker",
                aspect_capability_blocked(struct(tags = ["dx:no-format"]), "format"),
            ),
            expect_false(
                "aspect_capability_blocked keeps other capabilities",
                aspect_capability_blocked(struct(tags = ["no-format", "dx:no-format"]), "lint"),
            ),
        ] + [
            expect_equal("aspect_skipped_tools with " + what, aspect_skipped_tools(struct(tags = tags), capability), want)
            for what, tags, capability, want in _SKIPPED_TOOL_CASES
        ],
    )
