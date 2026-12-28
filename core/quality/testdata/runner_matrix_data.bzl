"""Matrix data cases."""

load(":runner_matrix_tests.bzl", "matrix_case")

visibility("private")

_SCHEMA_FORMATS = {
    "json": '{{"$schema": "{schema}", "a": {value}}}\n',
    "jsonc": '// a comment\n{{"$schema": "{schema}", "a": {value}}}\n',
    "toml": "#:schema {schema}\na = {value}\n",
    "yaml": "# yaml-language-server: $schema={schema}\na: {value}\n",
}

def _schema_case(source_class, kind, schema, value = '"x"', resolves = [], file = None):
    rel = "../core/quality/testdata/schema_check/" + schema if resolves else schema
    return matrix_case(
        name = "matrix_%s_typecheck_%s" % (source_class, kind),
        capability = "typecheck",
        tool = "schema_check",
        binary = "//core/quality/schema_check:quality_schema_check",
        source_class = source_class,
        generated = {
            "matrix/%s.%s" % (file or "%s_schema_%s" % (source_class, kind), source_class): _SCHEMA_FORMATS[source_class].format(schema = rel, value = value),
        },
        platforms = ["linux_x86_64", "windows_x86_64"],
        resolves = [":schema_check/" + name for name in resolves],
    )

SCHEMA_CASES = [
    case
    for source_class in _SCHEMA_FORMATS
    for case in [
        _schema_case(source_class, "pass", "schema.json", value = "1", resolves = ["schema.json"]),
        _schema_case(source_class, "fail", "schema.json", resolves = ["schema.json"]),
        _schema_case(source_class, "missing_schema_fail", "./never-staged.json"),
        _schema_case(source_class, "remote_schema_warning", "https://schemas.invalid/never-fetched.json"),
        _schema_case(source_class, "outer_ref_pass", "outer_ref.schema.json", value = "1", resolves = ["inner_ref.schema.json", "outer_ref.schema.json"]),
        _schema_case(source_class, "outer_ref_fail", "outer_ref.schema.json", resolves = ["inner_ref.schema.json", "outer_ref.schema.json"]),
        _schema_case(source_class, "unlisted_ref_fail", "outer_ref.schema.json", value = "1", resolves = ["outer_ref.schema.json"]),
        _schema_case(source_class, "glob_name_fail", "schema.json", resolves = ["schema.json"], file = "[id]"),
    ]
]

DATA_CASES = SCHEMA_CASES + [
    matrix_case(
        name = "matrix_starlark_lint_pass",
        capability = "lint",
        tool = "buildifier",
        binary = "@dx_tools//:buildifier",
        source_class = "starlark",
        src = ":real_clean.bzl",
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_starlark_lint_undocumented_arg_pass",
        capability = "lint",
        tool = "buildifier",
        binary = "@dx_tools//:buildifier",
        source_class = "starlark",
        generated = {
            "matrix/starlark_undocumented_arg.bzl": "\"\"\"Doubles numbers.\"\"\"\n\ndef double(number):\n    \"\"\"Doubles a number.\n\n    The caller passes an integer.\n    \"\"\"\n    first = number\n    second = first\n    third = second\n    fourth = third\n    fifth = fourth\n    return fifth * 2\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_starlark_lint_fail",
        capability = "lint",
        tool = "buildifier",
        binary = "@dx_tools//:buildifier",
        source_class = "starlark",
        generated = {
            "matrix/starlark_dirty.bzl": "x=1\n\ndef f():\n    unused = 1\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_starlark_format_pass",
        capability = "format",
        tool = "buildifier",
        binary = "@dx_tools//:buildifier",
        source_class = "starlark",
        src = ":real_clean.bzl",
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_starlark_format_fail",
        rewrites = True,
        capability = "format",
        tool = "buildifier",
        binary = "@dx_tools//:buildifier",
        source_class = "starlark",
        generated = {
            "matrix/starlark_dirty.bzl": "x=1\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_starlark_lint_syntax_error",
        capability = "lint",
        tool = "buildifier",
        binary = "@dx_tools//:buildifier",
        source_class = "starlark",
        generated = {
            "matrix/syntax/BUILD.bazel": "load(\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_starlark_format_syntax_error",
        capability = "format",
        tool = "buildifier",
        binary = "@dx_tools//:buildifier",
        source_class = "starlark",
        generated = {
            "matrix/syntax/BUILD.bazel": "load(\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_toml_lint_pass",
        capability = "lint",
        tool = "taplo",
        binary = "//core/quality/tools/taplo:taplo",
        source_class = "toml",
        src = ":real_clean.toml",
        platforms = ["linux_x86_64"],
        toolfile_tools = ["taplo"],
        toolfile_srcs = ["//core/quality/schema:taplo_lint.schema.json"],
        toolfile_rels = ["dx-taplo-lint/schema.json"],
    ),
    matrix_case(
        name = "matrix_toml_lint_remote_schema_pass",
        capability = "lint",
        tool = "taplo",
        binary = "//core/quality/tools/taplo:taplo",
        source_class = "toml",
        generated = {
            "matrix/toml_lint_remote_schema.toml": "#:schema https://schemas.invalid/never-fetched.json\na = 1\n",
        },
        platforms = ["linux_x86_64"],
        toolfile_tools = ["taplo"],
        toolfile_srcs = ["//core/quality/schema:taplo_lint.schema.json"],
        toolfile_rels = ["dx-taplo-lint/schema.json"],
    ),
    matrix_case(
        name = "matrix_toml_lint_unformatted_pass",
        capability = "lint",
        tool = "taplo",
        binary = "//core/quality/tools/taplo:taplo",
        source_class = "toml",
        generated = {
            "matrix/toml_dirty.toml": "a=1\n",
        },
        platforms = ["linux_x86_64"],
        toolfile_tools = ["taplo"],
        toolfile_srcs = ["//core/quality/schema:taplo_lint.schema.json"],
        toolfile_rels = ["dx-taplo-lint/schema.json"],
    ),
    matrix_case(
        name = "matrix_toml_format_pass",
        capability = "format",
        tool = "taplo",
        binary = "//core/quality/tools/taplo:taplo",
        source_class = "toml",
        src = ":real_clean.toml",
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_toml_format_fail",
        rewrites = True,
        capability = "format",
        tool = "taplo",
        binary = "//core/quality/tools/taplo:taplo",
        source_class = "toml",
        generated = {
            "matrix/toml_dirty.toml": "a=1\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_toml_tombi_lint_pass",
        capability = "lint",
        tool = "tombi",
        binary = "@dx_tools//:tombi",
        source_class = "toml",
        src = ":real_clean.toml",
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_toml_tombi_lint_fail",
        capability = "lint",
        tool = "tombi",
        binary = "@dx_tools//:tombi",
        source_class = "toml",
        generated = {
            "matrix/toml_tombi_lint.toml": "[a]\nx = 1\n\n[b]\n\n[a.c]\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_toml_tombi_format_pass",
        capability = "format",
        tool = "tombi",
        binary = "@dx_tools//:tombi",
        source_class = "toml",
        src = ":real_clean.toml",
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_toml_tombi_format_fail",
        rewrites = True,
        capability = "format",
        tool = "tombi",
        binary = "@dx_tools//:tombi",
        source_class = "toml",
        generated = {
            "matrix/toml_dirty.toml": "a=1\n",
        },
        platforms = ["linux_x86_64"],
    ),
]
