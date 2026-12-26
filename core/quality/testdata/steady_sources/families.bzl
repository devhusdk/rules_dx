"""Sources and tools of each language for the policy that turns on tools no other test policy covers."""

load("//asciidoc:defs.bzl", "asciidoc_library")
load("//cc:defs.bzl", "cc_library")
load("//core:defs.bzl", "gherkin_library", "jsonnet_library", "jupyter_library", "markdown_library", "nix_library", "shell_library", "text_library", "xml_library")
load("//core/quality:sources.bzl", "CAPABILITIES")
load("//core/quality/private:generated_policy.bzl", "dx_generated_policy")
load("//core/quality/testdata:joined_sources.bzl", "joined_sources")
load("//javascript:defs.bzl", "javascript_library")
load("//make:defs.bzl", "make_library")
load("//mdx:defs.bzl", "mdx_library")
load("//python:defs.bzl", "python_library")

visibility(["//core/quality/testdata/..."])

STEADY_FAMILIES = {
    "asciidoc": struct(library = asciidoc_library, source = "dirty.adoc", tools = {"lint": ["asciidoctor"]}),
    "cc": struct(library = cc_library, source = "dirty.cc", tools = {"format": ["clang_format"]}),
    "core": struct(library = joined_sources, class_id = "github_workflow", source = "workflow.yml", tools = {"lint": ["actionlint", "zizmor"]}),
    "css": struct(library = javascript_library, source = "dirty.css", tools = {"format": ["prettier"], "lint": ["ast_grep", "stylelint"]}),
    "d": struct(library = joined_sources, class_id = "d", source = "dirty.d", tools = {"lint": ["dscanner"]}),
    "gherkin": struct(library = gherkin_library, source = "dirty.feature", tools = {"format": ["prettier"], "lint": ["gplint"]}),
    "graphql": struct(library = javascript_library, config = ":graphql_config", source = "dirty.graphql", tools = {"lint": ["graphql_eslint"]}),
    "jsonnet": struct(library = jsonnet_library, source = "dirty.jsonnet", tools = {"format": ["jsonnetfmt"], "lint": ["jsonnet_lint"]}),
    "jupyter": struct(library = jupyter_library, source = "dirty.ipynb", tools = {"lint": ["notebook_outputs"]}),
    "make": struct(library = make_library, source = "Makefile", tools = {"format": ["mbake"], "lint": ["checkmake"]}),
    "markdown": struct(library = markdown_library, source = "dirty.md", tools = {"format": ["prettier"], "lint": ["lychee"]}),
    "mdx": struct(library = mdx_library, source = "dirty.mdx", tools = {"format": ["remark"]}),
    "nix": struct(library = nix_library, source = "dirty.nix", tools = {"format": ["nixfmt"], "lint": ["deadnix"]}),
    "python": struct(library = python_library, source = "dirty.py", tools = {"lint": ["pydoclint"]}),
    "rust": struct(tools = {"format": ["rustfmt"]}),
    "shell": struct(library = shell_library, source = "dirty.sh", tools = {"format": ["shfmt"]}),
    "starlark": struct(tools = {"lint": ["buildifier"]}),
    "text": struct(library = text_library, source = "dirty.txt", tools = {"lint": ["keep_sorted", "typos"]}),
    "xml": struct(library = xml_library, source = "dirty.xml", tools = {"format": ["prettier"], "lint": ["xml_check"]}),
}

STEADY_CASES = [
    {"config": "opt_in", "target": "//core/quality/testdata/steady_sources:%s_dirty" % family, "tool": tool}
    for family, row in STEADY_FAMILIES.items()
    for tools in row.tools.values()
    for tool in tools
] + [
    {"config": "shared", "target": "//core/quality/testdata/luals_dirty:many", "tool": "luals"},
    {"config": "shared", "target": "//core/quality/testdata/steady_sources:typst_unformatted", "tool": "typstyle"},
    {"config": "workspace", "target": "//core/quality/testdata:spotbugs_dirty", "tool": "spotbugs"},
]

def steady_families(name):
    """Declares the policy name, which runs only the tools of the table, and <family>_dirty with the source of each family that BUILD.bazel does not declare."""
    dx_generated_policy(
        name = name,
        defaults = False,
        families = {
            family: row.tools | {"disabled": [capability for capability in CAPABILITIES if capability not in row.tools]}
            for family, row in STEADY_FAMILIES.items()
        },
    )
    for family, row in STEADY_FAMILIES.items():
        if hasattr(row, "library"):
            row.library(
                name = family + "_dirty",
                aspect_hints = [row.config] if hasattr(row, "config") else [],
                tags = ["manual"],
                srcs = {row.source: row.class_id} if hasattr(row, "class_id") else [row.source],
            )
