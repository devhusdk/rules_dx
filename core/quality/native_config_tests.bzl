"""Unit tests for typed native-config validation."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load(
    "//core/quality/private:native_config_impl.bzl",
    "CONFIG_REQUIRED_TOOLS",
    "CONFIG_TOOL_ALIASES",
    "DxNativeConfigInfo",
    "WORKSPACE_FILES_ROOT",
    "base_dirs",
    "bound_config_targets",
    "collect_native_configs",
    "missing_required_config_error",
    "native_config_error",
    "native_config_scratch_rel",
    "staged_config_rel",
)
load("//core/testing:defs.bzl", "expect_equal", "expect_match", "starlark_test", "target_test")

visibility(["//core/quality/tests"])

_HINTS = [
    struct(tool_id = "biome"),
    struct(tool_id = "buildifier"),
    struct(tool_id = "taplo"),
    struct(tool_id = "ruff"),
    struct(tool_id = "eslint"),
    struct(tool_id = "scalafmt"),
]

_TARGET_RUFF = {DxNativeConfigInfo: struct(tool_id = "ruff", name = "hint")}
_TARGET_POLICY_RUFF = {DxNativeConfigInfo: struct(tool_id = "ruff", name = "policy")}
_TARGET_DART = {DxNativeConfigInfo: struct(tool_id = "dart", name = "dart")}

def _names(targets):
    return {tool: t[DxNativeConfigInfo].name for tool, t in targets.items()}

def native_config_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "base_dirs binds file tools that ship a config only",
                [tool in base_dirs() for tool in ["actionlint", "clippy", "prettier", "kubeconform", "bicep", "ruff"]],
                [False, False, False, False, True, True],
            ),
            expect_equal(
                "native_config_scratch_rel keeps workspace paths and remaps external ones",
                [
                    native_config_scratch_rel("pkg/.prettierrc.json"),
                    native_config_scratch_rel(WORKSPACE_FILES_ROOT + ".vale/styles/Dx/Rule.yml"),
                    native_config_scratch_rel("../shared_prettier+/cfg/.prettierrc.json"),
                    native_config_scratch_rel("../+ext+x/a.json"),
                ],
                [
                    "pkg/.prettierrc.json",
                    ".vale/styles/Dx/Rule.yml",
                    "_external/shared_prettier+/cfg/.prettierrc.json",
                    "_external/+ext+x/a.json",
                ],
            ),
            expect_equal(
                "a config keeps a name its tool finds, so that others can extend it, and gets one otherwise",
                [
                    staged_config_rel("biome", rel)
                    for rel in ["biome.json", ".biome.json", "biome.jsonc", "web/.biome.jsonc", "web/strict.json", "strict.jsonc"]
                ],
                ["biome.json", ".biome.json", "biome.jsonc", "web/.biome.jsonc", "web/biome.json", "biome.jsonc"],
            ),
            expect_equal(
                "native_config_scratch_rel rejects remaining parent segments",
                [native_config_scratch_rel("../a/../../b"), native_config_scratch_rel("pkg/../../x")],
                [None, None],
            ),
            expect_equal(
                "native_config_error rejects a non-xml pmd ruleset",
                native_config_error("pmd", "cfg/pmd.yaml", True, []),
                "native_config (pmd): src must end in '.xml', got cfg/pmd.yaml",
            ),
            expect_equal(
                "native_config_error accepts an xml pmd ruleset",
                native_config_error("pmd", "cfg/pmd-ruleset.xml", True, []),
                "",
            ),
            expect_equal(
                "native_config_error accepts eslint module configs",
                [
                    native_config_error(
                        "eslint",
                        "cfg/eslint.config.mjs",
                        True,
                        [],
                    ),
                    native_config_error(
                        "eslint",
                        "cfg/eslint.config.cjs",
                        True,
                        [],
                    ),
                ],
                ["", ""],
            ),
            expect_equal(
                "native_config_error rejects an unsupported eslint transport",
                native_config_error(
                    "eslint",
                    "cfg/eslint.config.json",
                    True,
                    [],
                ),
                "native_config (eslint): src must end in one of " +
                "'.js', '.mjs', '.cjs', got cfg/eslint.config.json",
            ),
            expect_equal(
                "native_config_error rejects biome.yaml",
                native_config_error(
                    "biome",
                    "cfg/biome.yaml",
                    True,
                    [],
                ),
                "native_config (biome): src must end in one of '.json', '.jsonc', got cfg/biome.yaml",
            ),
            expect_equal(
                "native_config_error accepts a checked-in config",
                native_config_error(
                    "buildifier",
                    ".buildifier.json",
                    True,
                    [],
                ),
                "",
            ),
            expect_equal(
                "native_config_error accepts checked-in data",
                native_config_error(
                    "vale",
                    ".vale.ini",
                    True,
                    [struct(is_source = True, path = "styles/Test/Cotton.yml")],
                ),
                "",
            ),
            expect_equal(
                "native_config_error rejects an unknown tool",
                native_config_error("nope", "x.json", True, []).startswith("native_config: unknown tool 'nope': want one of "),
                True,
            ),
            expect_equal(
                "native_config_error requires a config",
                native_config_error("taplo", "", True, []),
                "native_config (taplo): src is required",
            ),
            expect_equal(
                "native_config_error rejects a generated config",
                native_config_error("taplo", "gen/taplo.toml", False, []),
                "native_config (taplo): src must be a checked-in source " +
                "file, got generated gen/taplo.toml",
            ),
            expect_equal(
                "native_config_error accepts a generated config with allow_generated",
                [
                    native_config_error(
                        "taplo",
                        "gen/taplo.toml",
                        False,
                        [],
                        True,
                    ),
                    native_config_error(
                        "ruff",
                        "gen/ruff.toml",
                        False,
                        [struct(is_source = False, path = "gen/extra.toml")],
                        True,
                    ),
                ],
                ["", ""],
            ),
            expect_equal(
                "native_config_error accepts generated data with allow_generated",
                native_config_error(
                    "vale",
                    ".vale.ini",
                    True,
                    [struct(is_source = False, path = "gen/Cotton.yml")],
                    True,
                ),
                "",
            ),
            expect_equal(
                "native_config_error keeps suffix checks for generated configs",
                native_config_error("vale", ".vale.json", False, [], True),
                "native_config (vale): src must end in '.ini', got .vale.json",
            ),
            expect_equal(
                "native_config_error rejects a config with the wrong suffix",
                native_config_error("vale", ".vale.json", True, []),
                "native_config (vale): src must end in '.ini', got .vale.json",
            ),
            expect_equal(
                "native_config_error rejects a generated data member",
                native_config_error(
                    "vale",
                    ".vale.ini",
                    True,
                    [struct(is_source = False, path = "gen/Cotton.yml")],
                ),
                "native_config (vale): data must be checked-in source " +
                "files, got generated gen/Cotton.yml",
            ),
            expect_equal(
                "collect_native_configs resolves hints in stage-tool order",
                collect_native_configs(
                    _HINTS,
                    ["taplo", "buildifier"],
                    "//q:t",
                ),
                {"buildifier": _HINTS[1], "taplo": _HINTS[2]},
            ),
            expect_equal(
                "collect_native_configs omits stage tools without a hint",
                collect_native_configs(_HINTS, ["vale", "taplo"], "//q:t"),
                {"taplo": _HINTS[2]},
            ),
            expect_equal(
                "collect_native_configs ignores hints outside the stages",
                collect_native_configs(_HINTS, ["taplo"], "//q:t"),
                {"taplo": _HINTS[2]},
            ),
            expect_equal(
                "bound_config_targets falls back to the policy and lets a hint win",
                _names(bound_config_targets(
                    struct(aspect_hints = [_TARGET_RUFF]),
                    {"dart": _TARGET_DART, "ruff": _TARGET_POLICY_RUFF},
                    "//q:t",
                )),
                {"dart": "dart", "ruff": "hint"},
            ),
            expect_equal(
                "bound_config_targets uses the policy for a rule without aspect_hints",
                _names(bound_config_targets(struct(), {"ruff": _TARGET_POLICY_RUFF}, "//q:t")),
                {"ruff": "policy"},
            ),
            expect_equal(
                "collect_native_configs uses a default when the target has no hint",
                collect_native_configs([], ["ruff"], "//q:t", {"ruff": _HINTS[3]}),
                {"ruff": _HINTS[3]},
            ),
            expect_equal(
                "collect_native_configs lets a hint win over a default",
                collect_native_configs([_HINTS[3]], ["ruff"], "//q:t", {"ruff": struct(tool_id = "ruff", other = True)}),
                {"ruff": _HINTS[3]},
            ),
            expect_equal(
                "collect_native_configs resolves helm through a kubeconform default",
                collect_native_configs([], ["helm"], "//q:t", {"kubeconform": struct(tool_id = "kubeconform")}),
                {"helm": struct(tool_id = "kubeconform")},
            ),
            expect_equal(
                "collect_native_configs is empty without hints",
                collect_native_configs([], ["taplo"], "//q:t"),
                {},
            ),
            expect_match(
                "missing_required_config_error uses the tool hint for kubeconform",
                missing_required_config_error("kubeconform", {}),
                "kubeconform needs a config. Declare kubernetes_schemas(",
            ),
            expect_equal(
                "collect_native_configs resolves helm through the kubeconform hint",
                collect_native_configs([struct(tool_id = "kubeconform")], ["helm", "kubeconform"], "//q:t"),
                {"helm": struct(tool_id = "kubeconform"), "kubeconform": struct(tool_id = "kubeconform")},
            ),
            expect_equal(
                "collect_native_configs gives helm nothing without the kubeconform hint",
                collect_native_configs([], ["helm"], "//q:t"),
                {},
            ),
            expect_match(
                "missing_required_config_error names kubernetes_schemas for helm",
                missing_required_config_error("helm", {}),
                "helm needs a config. Declare kubernetes_schemas(",
            ),
            expect_equal(
                "native_config rejects helm as a tool id",
                native_config_error("helm", "helm.json", True, []).startswith("native_config: unknown tool 'helm'"),
                True,
            ),
            expect_equal(
                "every required-config sample src passes native_config_error",
                [
                    tool
                    for tool in CONFIG_REQUIRED_TOOLS
                    if tool not in CONFIG_TOOL_ALIASES and native_config_error(tool, CONFIG_REQUIRED_TOOLS[tool].src, True, []) != ""
                ],
                [],
            ),
            expect_equal(
                "prettier config names are accepted or rejected by suffix",
                [
                    native_config_error("prettier", ".prettierrc", True, []),
                    native_config_error("prettier", "cfg/.prettierrc.json", True, []),
                    native_config_error("prettier", "cfg/prettier.config.mjs", True, []),
                    native_config_error("prettier", "cfg/prettier.config.ts", True, []) != "",
                ],
                ["", "", "", True],
            ),
            expect_equal(
                "missing_required_config_error leaves tools with a shipped config and bound tools alone",
                [
                    missing_required_config_error(tool, {})
                    for tool in ["biome", "buildifier", "eslint", "graphql_eslint", "ruff", "ty", "vale"]
                ] + [missing_required_config_error("kubeconform", {"kubeconform": _HINTS[0]})],
                ["", "", "", "", "", "", "", ""],
            ),
        ],
    )

def _owned_sources_impl(env, target):
    direct_sources = target[QualitySourcesInfo].direct_sources if QualitySourcesInfo in target else {}
    owned = {class_id: [f.short_path for f in files.to_list()] for class_id, files in direct_sources.items()}
    asserts.equals(env, env.ctx.attr.expected, owned)

_owned_sources_test = target_test(
    _owned_sources_impl,
    attrs = {"expected": attr.string_list_dict(doc = "File class to the paths the config target owns.")},
)

_CONFIGS = "//core/quality/configs/"

_OWNED_SOURCES = {
    "generated": ("//core/quality/tests/fixtures/consumer_policy:hidden_biome_config", {}),
    "json": (_CONFIGS + "biome:config", {"json": ["core/quality/configs/biome/config.json"]}),
    "mjs": (_CONFIGS + "eslint:config", {"javascript": ["core/quality/configs/eslint/config.mjs"]}),
    "other_package": ("//core/quality/tests:other_ruff_config", {}),
    "toml": (_CONFIGS + "ruff:config", {"toml": ["core/quality/configs/ruff/config.toml"]}),
    "unknown_class": (_CONFIGS + "vale:config", {}),
    "yml": (_CONFIGS + "ast_grep:config", {"yaml": ["core/quality/configs/ast_grep/config.yml"]}),
}

def native_config_analysis_tests(name, **kwargs):
    """Checks which config files a dx_tool_config owns as quality sources."""
    tests = []
    for case, (target, expected) in _OWNED_SOURCES.items():
        tests.append(name + "_" + case)
        _owned_sources_test(
            name = tests[-1],
            expected = expected,
            target_under_test = target,
            **kwargs,
        )
    native.test_suite(name = name, tests = tests)
