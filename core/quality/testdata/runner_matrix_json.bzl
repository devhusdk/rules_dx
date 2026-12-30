"""Matrix JSON cases."""

load(":runner_matrix_tests.bzl", "BIOME_BINARY", "matrix_case")

visibility("private")

JSON_CASES = [
    matrix_case(
        name = "matrix_json_lint_pass",
        capability = "lint",
        tool = "biome",
        binary = BIOME_BINARY,
        source_class = "json",
        src = ":real_clean.json",
    ),
    matrix_case(
        name = "matrix_json_lint_fail",
        capability = "lint",
        tool = "biome",
        binary = BIOME_BINARY,
        source_class = "json",
        generated = {
            "matrix/json_dup.json": "{\"a\": 1, \"a\": 2}\n",
        },
    ),
    matrix_case(
        name = "matrix_jsonc_lint_pass",
        capability = "lint",
        tool = "biome",
        binary = BIOME_BINARY,
        source_class = "jsonc",
        generated = {
            "matrix/jsonc_clean.jsonc": "// a comment\n{\"a\": 1}\n",
        },
    ),
    matrix_case(
        name = "matrix_jsonc_lint_fail",
        capability = "lint",
        tool = "biome",
        binary = BIOME_BINARY,
        source_class = "jsonc",
        generated = {
            "matrix/jsonc_dup.jsonc": "// a comment\n{\"a\": 1, \"a\": 2}\n",
        },
    ),
    matrix_case(
        name = "matrix_json_format_pass",
        capability = "format",
        tool = "biome",
        binary = BIOME_BINARY,
        source_class = "json",
        generated = {
            "matrix/json_clean.json": "{\n\t\"a\": 1\n}\n",
        },
    ),
]
