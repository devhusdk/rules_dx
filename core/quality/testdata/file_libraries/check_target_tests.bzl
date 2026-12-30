"""Tests of the check targets that the file libraries declare."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:defs.bzl", "css_library", "cue_library", "gherkin_library", "go_module_library", "graphql_library", "html_library", "html_template_library", "json_library", "jsonnet_library", "jupyter_library", "latex_library", "markdown_library", "nix_library", "pkl_library", "shell_library", "starlark_library", "text_library", "toml_library", "typst_library", "xml_library", "yaml_library")
load("//core:platform_key.bzl", "except_on")
load("//core/quality:source_libraries.bzl", "source_library_classes")
load("//core/quality:sources.bzl", "CAPABILITIES", "QualitySourcesInfo")
load("//core/quality/testdata:check_target_results.bzl", "result_text_test")
load("//core/testing:check_targets.bzl", "check_tools_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")

visibility("private")

_TESTDATA = "//core/quality/testdata:"

_SPLIT = "//core/quality/testdata/split_sources:"

_STEADY = "//core/quality/testdata/steady_sources:"

# Why: nixfmt has no Windows build, see core/quality/artifacts/hub.bzl, so the nix result test cannot run there.
_LIBRARIES = {
    "css": struct(library = css_library, classes = ["clean.css", "clean.less", "clean.scss"], dirty = "unformatted.css", tool = "prettier"),
    "cue": struct(library = cue_library, dirty = "unformatted.cue", tool = "cue", misspelled = "misspelled.cue"),
    "gherkin": struct(library = gherkin_library, dirty = "unformatted.feature", tool = "prettier", misspelled = "misspelled.feature"),
    "go_module": struct(library = go_module_library, dirty = _SPLIT + "mod_dirty/go.mod", tool = "modfmt"),
    "graphql": struct(library = graphql_library, dirty = _TESTDATA + "real_dirty.graphql", tool = "prettier"),
    "html": struct(library = html_library, dirty = _TESTDATA + "real_dirty.html", tool = "prettier"),
    "html_template": struct(library = html_template_library, dirty = _SPLIT + "unformatted.jinja", tool = "djlint", misspelled = "misspelled.jinja", hints = ["//core/quality/testdata:djlint_config"]),
    "json": struct(library = json_library, classes = ["clean.json", "clean.json5", "clean.jsonc"], dirty = _TESTDATA + "real_dirty.json", tool = "biome"),
    "jsonnet": struct(library = jsonnet_library, dirty = _STEADY + "dirty.jsonnet", tool = "jsonnetfmt", misspelled = "misspelled.jsonnet"),
    "jupyter": struct(library = jupyter_library, dirty = _TESTDATA + "jupyter/format_dirty.ipynb", tool = "ruff", misspelled = "misspelled.ipynb"),
    "latex": struct(library = latex_library, dirty = _SPLIT + "unformatted.tex", tool = "latexindent", misspelled = "misspelled.tex"),
    "markdown": struct(library = markdown_library, dirty = "unformatted.md", tool = "prettier", config = "steady"),
    "nix": struct(library = nix_library, dirty = _STEADY + "dirty.nix", tool = "nixfmt", misspelled = "misspelled.nix", not_on = ["@platforms//os:windows"]),
    "pkl": struct(library = pkl_library, dirty = "unformatted.pkl", tool = "pkl", misspelled = "misspelled.pkl"),
    "shell": struct(library = shell_library, dirty = _TESTDATA + "real_format_dirty.sh", tool = "shfmt"),
    "starlark": struct(library = starlark_library, dirty = "unformatted.bzl", tool = "buildifier"),
    "text": struct(library = text_library, dirty = _TESTDATA + "real_dirty.txt", tool = "keep_sorted", kind = "lint"),
    "toml": struct(library = toml_library, dirty = _SPLIT + "unformatted.toml", tool = "tombi"),
    "typst": struct(library = typst_library, dirty = _STEADY + "unformatted.typ", tool = "typstyle", misspelled = "misspelled.typ"),
    "xml": struct(library = xml_library, dirty = "unformatted.xml", tool = "prettier"),
    "yaml": struct(library = yaml_library, classes = [".github/workflows/nested.yaml", "//.github:actions/setup-check/action.yml"], dirty = "unformatted.yaml", tool = "yamlfmt", misspelled = "misspelled.yaml"),
}

_CSS_TOOLS = ["ast_grep", "stylelint", "typos"]

_FURTHER_CHECKS = {
    "css_clean.format": struct(clean = "clean.css", finding = "file is not formatted"),
    "css_clean.lint": struct(clean = "clean.css", tools = _CSS_TOOLS),
    "css_dirty.lint": struct(dirty = "lint_dirty.css", tools = _CSS_TOOLS),
    "css_less_dirty.lint": struct(dirty = "lint_dirty.less", tools = _CSS_TOOLS),
    "css_scss_dirty.lint": struct(dirty = "lint_dirty.scss", tools = _CSS_TOOLS),
    "css_tailwind.lint": struct(clean = "tailwind.css", tools = _CSS_TOOLS),
    "json_clean.format": struct(clean = "clean.json", finding = "file is not formatted"),
    "graphql_clean.lint": struct(clean = "clean.graphql", finding = "graphql-eslint"),
    "graphql_dirty.typecheck": struct(dirty = "lint_dirty.graphql", tool = "graphql_eslint"),
    "graphql_dirty.lint": struct(dirty = "lint_dirty.graphql", tool = "graphql_eslint"),
    "jupyter_analysis.lint": struct(clean = _TESTDATA + "jupyter/analysis.ipynb", tool = "ruff"),
    "jupyter_analysis.typecheck": struct(clean = _TESTDATA + "jupyter/analysis.ipynb", tool = "ty"),
    "jupyter_dirty.lint": struct(dirty = _TESTDATA + "jupyter/lint_dirty.ipynb", tool = "ruff"),
    "jupyter_type_clean.typecheck": struct(clean = _TESTDATA + "jupyter/clean.ipynb", finding = "invalid-assignment"),
    "jupyter_type_dirty.typecheck": struct(dirty = _TESTDATA + "jupyter/typecheck_dirty.ipynb", tool = "ty"),
    "shell_binary_with_dep.lint": struct(clean = "sources_dep.sh", tool = "shellcheck"),
    "shell_clean.lint": struct(clean = _TESTDATA + "real_clean.sh", finding = "SC2086"),
    "shell_escaped_dollar.format": struct(clean = "escaped_dollar.sh", tool = "shfmt"),
    "shell_escaped_dollar.lint": struct(clean = "escaped_dollar.sh", tool = "shellcheck"),
    "shell_dirty.lint": struct(dirty = "//tools/coverage/conformance:lint_dirty.sh", tool = "shellcheck"),
    "shell_library_with_dep.lint": struct(clean = "sources_dep.sh", tool = "shellcheck"),
    "xml_csproj_dirty.lint": struct(dirty = "lint_dirty.csproj", tool = "xml_check"),
    "xml_csproj_unformatted.format": struct(dirty = "unformatted.csproj", tool = "prettier"),
    "xml_fsproj_dirty.lint": struct(dirty = "lint_dirty.fsproj", tool = "xml_check"),
    "xml_fsproj_unformatted.format": struct(dirty = "unformatted.fsproj", tool = "prettier"),
}

def _path(source):
    label = native.package_relative_label(source)
    return label.package + "/" + label.name

def _result_test(name, check, config, dirty = None, tool = None, tools = [], clean = None, finding = None, not_on = []):
    """Tests that each tool of the check target reports the dirty file and no other, or that the check target checks the clean file without the finding and without any finding of the tools."""
    tool_ids = tools or ([tool] if tool else [])
    result_text_test(
        name = name,
        absent = ["Fatal error"] + ([finding] if finding else []),
        clean = [{"tool": id, "path": _path(clean)} for id in tool_ids] if clean else [],
        config = config,
        contains = [_path(dirty or clean)],
        reported = [{"tool": id, "path": _path(dirty)} for id in tool_ids] if dirty else [],
        subject = ":" + check,
        target_compatible_with = except_on(not_on),
    )

def _formats_nothing_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    groups = target[OutputGroupInfo]
    asserts.equals(env, [], groups.dx_results.to_list() if "dx_results" in groups else [])
    return analysistest.end(env)

_formats_nothing_test = analysistest.make(_formats_nothing_impl)

def _classes_impl(env, target):
    asserts.equals(env, env.ctx.attr.classes, sorted(target[QualitySourcesInfo].direct_sources.keys()))

_classes_test = target_test(_classes_impl, attrs = {"classes": attr.string_list(doc = "The file classes of the library.")})

def check_target_tests(name):
    """Tests that each file library has a check of each kind, that those run every tool of its file classes and no other, and that they report a dirty file."""
    kinds = {}
    for language, row in _LIBRARIES.items():
        owner = language + "_unformatted"
        every_class = language + "_every_class"
        if native.existing_rule(owner) == None:
            row.library(name = owner, testonly = True, srcs = [row.dirty], aspect_hints = getattr(row, "hints", []), tags = ["manual"])
        row.library(name = every_class, testonly = True, srcs = getattr(row, "classes", [row.dirty]), tags = ["manual"])
        if hasattr(row, "misspelled"):
            row.library(name = language + "_misspelled", testonly = True, srcs = [row.misspelled], tags = ["manual"])
        kinds[language] = declared_check_kinds(owner)
        check_tools_tests(name = every_class, only_classes = source_library_classes(language), owner = every_class)
        _classes_test(name = every_class + "_classes", size = "small", classes = sorted(source_library_classes(language)), target_under_test = ":" + every_class)
        _result_test(owner + "_result", owner + "." + getattr(row, "kind", "format"), getattr(row, "config", "default"), dirty = row.dirty, tool = row.tool, not_on = getattr(row, "not_on", []))
    html_template_library(name = "html_template_unconfigured", testonly = True, srcs = [_SPLIT + "unformatted.jinja"], tags = ["manual"])
    _formats_nothing_test(
        name = "html_template_unconfigured_format_test",
        target_under_test = ":html_template_unconfigured.format",
    )
    for check, row in _FURTHER_CHECKS.items():
        _result_test(check.replace(".", "_") + "_result", check, getattr(row, "config", "default"), **{key: getattr(row, key) for key in ["dirty", "tool", "tools", "clean", "finding"] if hasattr(row, key)})
    starlark_test(
        name = name,
        mode = "unit",
        checks = [expect_equal(language + "_library declares every kind of check", declared, sorted(CAPABILITIES)) for language, declared in kinds.items()],
    )
