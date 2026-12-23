"""Sources and tools of each language whose tools find nothing in any real result case on the host."""

load("//core/quality:fixtures.bzl", "real_source_target")
load("//core/quality:sources.bzl", "CAPABILITIES")
load("//core/quality/private:generated_policy.bzl", "dx_generated_policy")

visibility(["//core/quality/testdata/..."])

STEADY_FAMILIES = {
    "asciidoc": struct(class_id = "asciidoc", source = "dirty.adoc", tools = {"lint": ["asciidoctor"]}),
    "cc": struct(class_id = "cpp", source = "dirty.cc", tools = {"format": ["clang_format"]}),
    "core": struct(class_id = "github_workflow", source = "workflow.yml", tools = {"lint": ["actionlint", "zizmor"]}),
    "css": struct(class_id = "css", source = "dirty.css", tools = {"lint": ["ast_grep", "stylelint"]}),
    "d": struct(class_id = "d", source = "dirty.d", tools = {"lint": ["dscanner"]}),
    "gherkin": struct(class_id = "gherkin", source = "dirty.feature", tools = {"lint": ["gplint"]}),
    "graphql": struct(class_id = "graphql", config = ":graphql_config", source = "dirty.graphql", tools = {"lint": ["graphql_eslint"]}),
    "jsonnet": struct(class_id = "jsonnet", source = "dirty.jsonnet", tools = {"format": ["jsonnetfmt"], "lint": ["jsonnet_lint"]}),
    "jupyter": struct(class_id = "jupyter", source = "dirty.ipynb", tools = {"lint": ["notebook_outputs"]}),
    "make": struct(class_id = "make", source = "Makefile", tools = {"format": ["mbake"], "lint": ["checkmake"]}),
    "markdown": struct(class_id = "markdown", source = "dirty.md", tools = {"lint": ["lychee"]}),
    "mdx": struct(class_id = "mdx", source = "dirty.mdx", tools = {"format": ["remark"]}),
    "nix": struct(class_id = "nix", source = "dirty.nix", tools = {"format": ["nixfmt"], "lint": ["deadnix"]}),
    "python": struct(class_id = "python", source = "dirty.py", tools = {"lint": ["pydoclint"]}),
    "rust": struct(class_id = "rust", source = "dirty.rs", tools = {"format": ["rustfmt"]}),
    "shell": struct(class_id = "shell", source = "dirty.sh", tools = {"format": ["shfmt"]}),
    "starlark": struct(class_id = "starlark", source = "dirty.bzl", tools = {"lint": ["buildifier"]}),
    "text": struct(class_id = "text", source = "dirty.txt", tools = {"lint": ["keep_sorted", "typos"]}),
    "xml": struct(class_id = "xml", source = "dirty.xml", tools = {"lint": ["xml_check"]}),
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
        if row.class_id not in ["rust", "starlark"]:
            real_source_target(
                name = family + "_dirty",
                aspect_hints = [row.config] if hasattr(row, "config") else [],
                tags = ["manual"],
                **{row.class_id + "_srcs": [row.source]},
            )
