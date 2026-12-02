"""Tests that a bundle aspect matches the member shard aspects it replaces."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load(":families/core.bzl", _BIOME_MEMBER = "BIOME_MEMBER", _CORE_MEMBER = "MEMBER", _DOCSTRFMT_MEMBER = "DOCSTRFMT_MEMBER", _VALE_MEMBER = "VALE_MEMBER", "real_biome_format_aspect", "real_biome_lint_aspect", "real_docstrfmt_format_aspect", "real_format_aspect", "real_lint_aspect", "real_vale_lint_aspect")
load("//rust/private/quality:rust.bzl", _RUST_MEMBER = "MEMBER", "real_rust_format_aspect", "real_rust_lint_aspect")
load(":families/text.bzl", _TEXT_MEMBER = "MEMBER", "real_text_lint_aspect")
load("//ansible/private/quality:ansible.bzl", _ANSIBLE_ALL = "MEMBER", _ANSIBLE_HOOKS = "HOOKS")
load(":families/yaml.bzl", _YAML_ALL = "MEMBER", _YAML_HOOKS = "HOOKS")
load(":real_core.bzl", "real_bundle_error", "real_config", "real_make_bundle_aspect", "real_member", "real_merged_toolchains")

visibility(["//core/quality/..."])

_FORMAT_MEMBERS = [_CORE_MEMBER, _BIOME_MEMBER, _DOCSTRFMT_MEMBER, _RUST_MEMBER]
_LINT_MEMBERS = [_CORE_MEMBER, _BIOME_MEMBER, _VALE_MEMBER, _RUST_MEMBER, _TEXT_MEMBER]

_FORMAT_BUNDLE = real_make_bundle_aspect("format", _FORMAT_MEMBERS)
_LINT_BUNDLE = real_make_bundle_aspect("lint", _LINT_MEMBERS)

def _fake_cfg(shard, suffix, attrs):
    return real_config({}, {shard: {"capability": "lint", "doc": shard, "shard": shard, "suffix": suffix, "extra_attrs": attrs}})

_MEMBER_A = real_member(_fake_cfg("a", "-a", {"_dup": attr.label(), "_config_tier": attr.label()}))
_MEMBER_B = real_member(_fake_cfg("b", "-b", {"_dup": attr.label(), "_config_tier": attr.label()}))
_MEMBER_C = real_member(_fake_cfg("c", "-c", {"_config_tier": attr.label()}))
_MEMBER_D = real_member(_fake_cfg("d", "-a", {}))

_YAML_MEMBER = real_member(_YAML_ALL.cfg, ["real_yaml_format"])
_ANSIBLE_MEMBER = real_member(_ANSIBLE_ALL.cfg, ["real_ansible_format"])

def _file(path):
    return struct(short_path = path)

def _yamlfmt_runs(hooks, resolved, shared):
    """Lists the (path) sources one yamlfmt hook leaves to its shard."""
    kept = hooks["yamlfmt"](None, None, resolved, "format", "t", shared).resolved
    return [path for stage in kept if stage["tool"] == "yamlfmt" for path in stage["sources"]]

# One yamlfmt stage spans every class the policy authorizes; the yaml and ansible shards both see all of it.
_MIXED_STAGES = [{"classes": ["ansible", "yaml"], "sources": ["play.yml", "plain.yaml"], "tool": "yamlfmt"}]
_MIXED_SHARED = struct(direct_files = {"ansible": [_file("play.yml")], "yaml": [_file("plain.yaml")]})
_YAML_ONLY_SHARED = struct(direct_files = {"yaml": [_file("plain.yaml")]})

def bundle_unit_tests(name):
    """Instantiates the bundle validation checks."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("real families bundle without an attr collision", "", real_bundle_error("lint", _LINT_MEMBERS)),
            expect_equal("an attr both members declare is a collision", "b and a both declare attr _dup", real_bundle_error("lint", [_MEMBER_A, _MEMBER_B])),
            expect_equal("a tool attr that both members run is not a collision", "", real_bundle_error("format", [_YAML_MEMBER, _ANSIBLE_MEMBER])),
            expect_equal("base attrs, unsafe_fixes and _config_tier may repeat", "", real_bundle_error("lint", [_MEMBER_A, _MEMBER_C])),
            expect_equal("a member runs only the shards of the bundle's capability", "needs at least one lint shard", real_bundle_error("lint", [real_member(_CORE_MEMBER.cfg, ["real_format"])])),
            expect_equal("the core member runs no tool shard", ["real_format", "real_lint", "real_typecheck"], sorted(_CORE_MEMBER.shards)),
            expect_equal("a core tool member runs its own shards", ["real_biome_format", "real_biome_lint"], sorted(_BIOME_MEMBER.shards)),
            expect_equal("shards sharing an output suffix are rejected", "d and a share the output suffix -a", real_bundle_error("lint", [_MEMBER_A, _MEMBER_D])),
            expect_equal("a toolchain any member requires stays mandatory", ["//t:a", "//t:b"], [str(t) for t in real_merged_toolchains([["//t:a"], ["//t:b", "//t:a"]])]),
            expect_equal("the yaml shard formats only the non-ansible files", ["plain.yaml"], _yamlfmt_runs(_YAML_HOOKS, _MIXED_STAGES, _MIXED_SHARED)),
            expect_equal("the ansible shard formats only the ansible files", ["play.yml"], _yamlfmt_runs(_ANSIBLE_HOOKS, _MIXED_STAGES, _MIXED_SHARED)),
            expect_equal("each file gets exactly one yamlfmt run across both shards", ["plain.yaml", "play.yml"], sorted(_yamlfmt_runs(_YAML_HOOKS, _MIXED_STAGES, _MIXED_SHARED) + _yamlfmt_runs(_ANSIBLE_HOOKS, _MIXED_STAGES, _MIXED_SHARED))),
            expect_equal("the ansible shard drops its yamlfmt stage when no ansible file is present", [], _yamlfmt_runs(_ANSIBLE_HOOKS, [{"classes": ["yaml"], "sources": ["plain.yaml"], "tool": "yamlfmt"}], _YAML_ONLY_SHARED)),
            expect_equal("an empty bundle is rejected", "needs at least one lint shard", real_bundle_error("lint", [])),
        ],
    )

def _summary(env):
    """Lists each quality action as its mnemonic, argv basenames and output basenames."""
    rows = []
    for action in analysistest.target_under_test(env).actions:
        if action.mnemonic.startswith("DxRealQuality"):
            argv = [arg.rsplit("/", 1)[-1] for arg in action.argv]
            outputs = [f.basename for f in action.outputs.to_list()]
            rows.append(action.mnemonic + " " + " ".join(argv) + " -> " + ",".join(outputs))
    return sorted(rows)

def _results(env):
    return sorted([f.basename for f in analysistest.target_under_test(env)[OutputGroupInfo].dx_results.to_list()])

FORMAT_ROWS = [
    "DxRealQualityFormat quality_runner --request fixture_real_mixed-real-format-request.json --output fixture_real_mixed-real-format.pb --shard real_format -> fixture_real_mixed-real-format.pb",
    "DxRealQualityFormat quality_runner --request fixture_real_mixed-real-format-rust-request.json --output fixture_real_mixed-real-format-rust.pb --shard real_rust_format -> fixture_real_mixed-real-format-rust.pb",
]

LINT_ROWS = [
    "DxRealQualityLint quality_runner --request fixture_real_mixed-real-lint-request.json --output fixture_real_mixed-real-lint.pb --shard real_lint -> fixture_real_mixed-real-lint.pb",
    "DxRealQualityLint quality_runner --request fixture_real_mixed-real-lint-rust-request.json --output fixture_real_mixed-real-lint-rust.pb --shard real_rust_lint -> fixture_real_mixed-real-lint-rust.pb",
    "DxRealQualityLint quality_runner --request fixture_real_mixed-real-lint-text-request.json --output fixture_real_mixed-real-lint-text.pb --shard real_text_lint -> fixture_real_mixed-real-lint-text.pb",
]

def _results_of(rows):
    return sorted([row.rsplit(" -> ", 1)[1] for row in rows])

def _rows_impl(rows):
    def _impl(ctx):
        env = analysistest.begin(ctx)
        asserts.equals(env, rows, _summary(env))
        asserts.equals(env, _results_of(rows), _results(env))
        return analysistest.end(env)

    return _impl

def bundle_rows_test(rows, aspects):
    """Makes an analysis test that the aspects produce exactly the quality action rows."""
    return analysistest.make(_rows_impl(rows), extra_target_under_test_aspects = aspects)

_separate_format_test = bundle_rows_test(FORMAT_ROWS, [real_format_aspect, real_biome_format_aspect, real_docstrfmt_format_aspect, real_rust_format_aspect])
_bundle_format_test = bundle_rows_test(FORMAT_ROWS, [_FORMAT_BUNDLE])
_separate_lint_test = bundle_rows_test(LINT_ROWS, [real_lint_aspect, real_biome_lint_aspect, real_vale_lint_aspect, real_rust_lint_aspect, real_text_lint_aspect])
_bundle_lint_test = bundle_rows_test(LINT_ROWS, [_LINT_BUNDLE])

def bundle_analysis_tests(name):
    """Instantiates the bundle tests; the bundle and its separate members must match one shared expectation."""
    target = "//core/quality/testdata:fixture_real_mixed"
    _separate_format_test(name = name + "_separate_format", target_under_test = target)
    _bundle_format_test(name = name + "_bundle_format", target_under_test = target)
    _separate_lint_test(name = name + "_separate_lint", target_under_test = target)
    _bundle_lint_test(name = name + "_bundle_lint", target_under_test = target)
    native.test_suite(name = name, tests = [name + "_separate_format", name + "_bundle_format", name + "_separate_lint", name + "_bundle_lint"])
