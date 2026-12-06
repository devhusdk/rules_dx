"""Matrix cases: every shipped config file is already formatted, so a format run changes nothing."""

load("//core/quality/configs:corpora.bzl", "CONFIG_JAVASCRIPT", "CONFIG_JSON", "CONFIG_TOML", "CONFIG_YAML", "config_labels")
load(":runner_matrix_file_family.bzl", "TFLINT_HEADER")
load(":runner_matrix_tests.bzl", "matrix_case")

visibility("private")

_NO_PLATFORMS = ["linux_x86_64"]

def _fixpoint_case(name, tool, binary, source_class, paths, config = None, **extra):
    sources = ",".join(["core/quality/configs/" + path for path in paths])
    return matrix_case(
        name = name,
        capability = "format",
        tool = tool,
        binary = binary,
        source_class = source_class,
        srcs = config_labels(paths),
        path = sources,
        config = config,
        platforms = _NO_PLATFORMS,
        expected_file = None,
        expected = "\n".join([
            "producer //core/quality/testdata:" + name,
            "capability FORMAT",
            "stages 1",
            "stage %s classes=%s sources=%s" % (tool, source_class, sources),
            "completed_rounds 1",
            "convergence STABLE",
            "initial 0",
            "terminal 0",
            "replacements 0",
            "",
        ]),
        **extra
    )

_HADOLINT_CLEAN = {"matrix/hadolint_config/Dockerfile": "FROM scratch\nCOPY hello /hello\nENTRYPOINT [\"/hello\"]\n"}
_HADOLINT_GUARD = {"matrix/hadolint_guard/Dockerfile": "FROM alpine:latest\nUSER root\n"}
_HADOLINT_STYLE = {"matrix/hadolint_style/Dockerfile": "FROM scratch\nRUN [\"/bin/a\"]\nRUN [\"/bin/b\"]\n"}
_TFLINT_DOCUMENTED = {
    "matrix/tflint_config/variables.tf": "variable \"name\" {\n  type        = string\n  description = \"Name.\"\n}\n",
    "matrix/tflint_config/main.tf": TFLINT_HEADER + "resource \"null_resource\" \"sample\" {\n  triggers = {\n    name = var.name\n  }\n}\n",
}
_SELENE_CLEAN = {"matrix/selene_config/add.lua": "local function add(a, b)\n    return a + b\nend\n\nprint(add(1, 2))\n"}
_SELENE_COMPLEX = {"matrix/selene_config/complex.lua": "local function classify(value)\n" + "".join(["    if value == %d then\n        return %d\n    end\n" % (i, i) for i in range(45)]) + "    return -1\nend\n\nprint(classify(1))\n"}
_DART_CLEAN = {"matrix/dart_config/main.dart": "/// Entry point.\nvoid main() {}\n"}
_SWIFT_CLEAN = {"matrix/swift_lint_config/add.swift": "func add(a: Int, b: Int) -> Int {\n  a + b\n}\n"}
_TRIVY_CLEAN = {"matrix/trivy_config/Dockerfile": "FROM scratch\nUSER 1000\nHEALTHCHECK NONE\n"}

def _lint_case(name, generated, source_class, tool, binary, config, **extra):
    return matrix_case(
        name = name,
        capability = "lint",
        tool = tool,
        binary = binary,
        source_class = source_class,
        generated = generated,
        config = config,
        **extra
    )

def _lint_cases():
    return [
        _lint_case(
            "matrix_dockerfile_lint_clean",
            _HADOLINT_CLEAN,
            "dockerfile",
            "hadolint",
            "@dx_tools//:hadolint",
            "//core/quality/configs/hadolint:config.yaml",
        ),
        _lint_case(
            "matrix_dockerfile_lint_style",
            _HADOLINT_STYLE,
            "dockerfile",
            "hadolint",
            "@dx_tools//:hadolint",
            "//core/quality/configs/hadolint:config.yaml",
        ),
        _lint_case(
            "matrix_terraform_lint_clean",
            _TFLINT_DOCUMENTED,
            "terraform",
            "tflint",
            "@dx_tools//:tflint",
            "//core/quality/configs/tflint:config.hcl",
            tool_env = ["tflint=CHECKPOINT_DISABLE=1"],
        ),
        _lint_case(
            "matrix_dockerfile_trivy_lint_clean",
            _TRIVY_CLEAN,
            "dockerfile",
            "trivy_config",
            "@dx_tools//:trivy",
            "//core/quality/configs/trivy_config:config.txt",
            toolfile_rels = [""],
        ),
        _lint_case(
            "matrix_lua_selene_clean",
            _SELENE_CLEAN,
            "lua",
            "selene",
            "//rust/private/quality/tools:selene",
            "//core/quality/configs/selene:config.toml",
            platforms = _NO_PLATFORMS,
        ),
        _lint_case(
            "matrix_lua_selene_complexity",
            _SELENE_COMPLEX,
            "lua",
            "selene",
            "//rust/private/quality/tools:selene",
            "//core/quality/configs/selene:config.toml",
            platforms = _NO_PLATFORMS,
        ),
        _lint_case(
            "matrix_dart_lint_clean",
            _DART_CLEAN,
            "dart",
            "dart",
            "//dart/private/tools:dart",
            "//core/quality/configs/dart:config.yaml",
            toolfile_tools = ["dart", "dart"],
            toolfile_srcs = ["//core/quality/configs/dart:config.yaml", "//core/quality/tests/testdata:dart_cfg/package_config.json"],
            toolfile_rels = ["analysis_options.yaml", ".dart_tool/package_config.json"],
            platforms = ["linux_arm64", "macos_arm64", "windows_x86_64"],
        ),
        _lint_case(
            "matrix_swift_lint_clean",
            _SWIFT_CLEAN,
            "swift",
            "swift_lint",
            "//swift/private/tools:swift_format",
            "//core/quality/configs/swift_lint:config.json",
            platforms = _NO_PLATFORMS,
        ),
    ]

CONFIGS_CASES = _lint_cases() + [
    matrix_case(
        name = "matrix_api_spec_lint_clean",
        capability = "lint",
        tool = "redocly",
        binary = "//javascript/private/quality/bin:redocly",
        source_class = "api_spec",
        srcs = ["//core/quality/tests/fixtures/consumer_policy:api_spec_module"],
        path = "core/quality/tests/fixtures/consumer_policy/api_spec_module/clean.yaml",
        config = "//core/quality/configs/redocly:config.yaml",
        tags = ["block-network"],
    ),
    _lint_case(
        "matrix_dockerfile_lint_guard",
        _HADOLINT_GUARD,
        "dockerfile",
        "hadolint",
        "@dx_tools//:hadolint",
        "//core/quality/configs/hadolint:config.yaml",
    ),
    _fixpoint_case("matrix_configs_javascript_format_pass", "biome", "@dx_tools//:biome", "javascript", CONFIG_JAVASCRIPT, "//:biome.json"),
    _fixpoint_case("matrix_configs_json_format_pass", "biome", "@dx_tools//:biome", "json", CONFIG_JSON, "//:biome.json"),
    _fixpoint_case("matrix_configs_toml_format_pass", "taplo", "@dx_tools//:taplo", "toml", CONFIG_TOML),
    _fixpoint_case("matrix_configs_toml_tombi_format_pass", "tombi", "@dx_tools//:tombi", "toml", CONFIG_TOML),
    _fixpoint_case("matrix_configs_yaml_format_pass", "yamlfmt", "@dx_tools//:yamlfmt", "yaml", CONFIG_YAML, args_tool = "yamlfmt", args_values = ["document_start"]),
]
