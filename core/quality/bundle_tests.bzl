"""Tests that a bundle aspect matches the member shard aspects it replaces."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//ansible/private/quality:ansible.bzl", _ANSIBLE_ALL = "MEMBER", _ANSIBLE_HOOKS = "HOOKS")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//python/private/quality:python.bzl", "real_python_format_aspect", "real_python_lint_aspect", "real_python_typecheck_aspect", _PYTHON_MEMBER = "MEMBER")
load("//rust/private/quality:rust.bzl", "real_rust_format_aspect", "real_rust_lint_aspect", "real_rust_typecheck_aspect", _RUST_MEMBER = "MEMBER")
load("//zig/private/quality:zig.bzl", "real_zig_lint_aspect", _ZIG_MEMBER = "MEMBER")
load(":families/core.bzl", "real_biome_format_aspect", "real_biome_lint_aspect", "real_docstrfmt_format_aspect", "real_format_aspect", "real_lint_aspect", "real_typecheck_aspect", "real_vale_lint_aspect", _BIOME_MEMBER = "BIOME_MEMBER", _CORE_MEMBER = "MEMBER", _DOCSTRFMT_MEMBER = "DOCSTRFMT_MEMBER", _VALE_MEMBER = "VALE_MEMBER")
load(":families/text.bzl", "real_text_lint_aspect", _TEXT_MEMBER = "MEMBER")
load(":families/yaml.bzl", _YAML_ALL = "MEMBER", _YAML_HOOKS = "HOOKS")
load(":real_core.bzl", "real_bundle_error", "real_config", "real_make_bundle_aspect", "real_member", "real_merged_toolchains", "real_split_groups")

visibility(["//core/quality/..."])

_FORMAT_MEMBERS = [_CORE_MEMBER, _BIOME_MEMBER, _DOCSTRFMT_MEMBER, _RUST_MEMBER]
_LINT_MEMBERS = [_CORE_MEMBER, _BIOME_MEMBER, _VALE_MEMBER, _RUST_MEMBER, _TEXT_MEMBER]

_FORMAT_BUNDLE = real_make_bundle_aspect(["format"], _FORMAT_MEMBERS)
_LINT_BUNDLE = real_make_bundle_aspect(["lint"], _LINT_MEMBERS)
_PRODUCER_BUNDLE = real_make_bundle_aspect(["lint"], [_CORE_MEMBER, _TEXT_MEMBER, _ZIG_MEMBER])
_CHECK_BUNDLE = real_make_bundle_aspect(["format", "lint", "typecheck"], [_CORE_MEMBER, _BIOME_MEMBER, _DOCSTRFMT_MEMBER, _VALE_MEMBER, _RUST_MEMBER, _TEXT_MEMBER])
_PYTHON_CHECK_BUNDLE = real_make_bundle_aspect(["format", "lint", "typecheck"], [_CORE_MEMBER, _PYTHON_MEMBER])

def _fake_cfg(shard, suffix, attrs):
    return real_config({}, {shard: {"capability": "lint", "doc": shard, "shard": shard, "suffix": suffix, "extra_attrs": attrs}})

_MEMBER_A = real_member(_fake_cfg("a", "-a", {"_dup": attr.label(), "unsafe_fixes": attr.label()}))
_MEMBER_B = real_member(_fake_cfg("b", "-b", {"_dup": attr.label(), "unsafe_fixes": attr.label()}))
_MEMBER_C = real_member(_fake_cfg("c", "-c", {"unsafe_fixes": attr.label()}))
_MEMBER_D = real_member(_fake_cfg("d", "-a", {}))

_YAML_MEMBER = real_member(_YAML_ALL.cfg, ["real_yaml_format"])
_ANSIBLE_MEMBER = real_member(_ANSIBLE_ALL.cfg, ["real_ansible_format"])

def _file(path):
    return struct(short_path = path)

def _yamlfmt_runs(hooks, resolved, shared):
    """Lists the (path) sources one yamlfmt hook leaves to its shard."""
    kept = hooks["yamlfmt"](None, None, resolved, "format", "t", shared).resolved
    return [path for stage in kept if stage["tool"] == "yamlfmt" for path in stage["sources"]]

_MIXED_STAGES = [{"classes": ["ansible", "yaml"], "sources": ["play.yml", "plain.yaml"], "tool": "yamlfmt"}]
_MIXED_SHARED = struct(direct_files = {"ansible": [_file("play.yml")], "yaml": [_file("plain.yaml")]})
_YAML_ONLY_SHARED = struct(direct_files = {"yaml": [_file("plain.yaml")]})

def _split(name, capability, contained = True):
    return struct(shard = struct(name = name, capability = capability), self_contained = contained)

def _batches(splits, crate_shards = {}):
    """Lists each plan and parse batch as its shard names."""
    return [[split.shard.name for split in group] for group in real_split_groups(splits, crate_shards)]

_THREE = [_split("f", "format"), _split("l", "lint"), _split("t", "typecheck")]

def bundle_unit_tests(name):
    """Instantiates the bundle validation checks."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("real families bundle without an attr collision", "", real_bundle_error(["lint"], _LINT_MEMBERS)),
            expect_equal("an attr both members declare is a collision", "b and a both declare attr _dup", real_bundle_error(["lint"], [_MEMBER_A, _MEMBER_B])),
            expect_equal("a tool attr that both members run is not a collision", "", real_bundle_error(["format"], [_YAML_MEMBER, _ANSIBLE_MEMBER])),
            expect_equal("base attrs and unsafe_fixes may repeat", "", real_bundle_error(["lint"], [_MEMBER_A, _MEMBER_C])),
            expect_equal("a member runs only the shards of the bundle's capability", "needs at least one lint shard", real_bundle_error(["lint"], [real_member(_CORE_MEMBER.cfg, ["real_format"])])),
            expect_equal("the core member runs no tool shard", ["real_format", "real_lint", "real_typecheck"], sorted(_CORE_MEMBER.shards)),
            expect_equal("a core tool member runs its own shards", ["real_biome_format", "real_biome_lint"], sorted(_BIOME_MEMBER.shards)),
            expect_equal("shards sharing an output suffix are rejected", "d and a share the output suffix -a", real_bundle_error(["lint"], [_MEMBER_A, _MEMBER_D])),
            expect_equal("a toolchain any member requires stays mandatory", [(str(Label("//t:a")), True), (str(Label("//t:b")), False)], [(str(t.toolchain_type), t.mandatory) for t in real_merged_toolchains([[config_common.toolchain_type("//t:a", mandatory = False)], [config_common.toolchain_type("//t:b", mandatory = False), config_common.toolchain_type("//t:a")]])]),
            expect_equal("the yaml shard formats only the non-ansible files", ["plain.yaml"], _yamlfmt_runs(_YAML_HOOKS, _MIXED_STAGES, _MIXED_SHARED)),
            expect_equal("the ansible shard formats only the ansible files", ["play.yml"], _yamlfmt_runs(_ANSIBLE_HOOKS, _MIXED_STAGES, _MIXED_SHARED)),
            expect_equal("each file gets exactly one yamlfmt run across both shards", ["plain.yaml", "play.yml"], sorted(_yamlfmt_runs(_YAML_HOOKS, _MIXED_STAGES, _MIXED_SHARED) + _yamlfmt_runs(_ANSIBLE_HOOKS, _MIXED_STAGES, _MIXED_SHARED))),
            expect_equal("the ansible shard drops its yamlfmt stage when no ansible file is present", [], _yamlfmt_runs(_ANSIBLE_HOOKS, [{"classes": ["yaml"], "sources": ["plain.yaml"], "tool": "yamlfmt"}], _YAML_ONLY_SHARED)),
            expect_equal("an empty bundle is rejected", "needs at least one lint shard", real_bundle_error(["lint"], [])),
            expect_equal("a check bundle needs a shard of every capability", "needs at least one typecheck shard", real_bundle_error(["format", "lint", "typecheck"], [_TEXT_MEMBER, _BIOME_MEMBER])),
            expect_equal("the same suffix under two capabilities is no clash", "", real_bundle_error(["format", "lint", "typecheck"], [_CORE_MEMBER, _RUST_MEMBER])),
            expect_equal("self-contained capabilities share one plan and parse", [["f", "l", "t"]], _batches(_THREE)),
            expect_equal("a capability reading another target's outputs keeps its own batch", [["f", "l"], ["t"]], _batches(_THREE[:2] + [_split("t", "typecheck", False)])),
            expect_equal("one outside reader moves its whole capability out", [["f"], ["l", "l2"]], _batches([_split("f", "format"), _split("l", "lint"), _split("l2", "lint", False)])),
            expect_equal("crate-following format keeps its own batch", [["l", "t"], ["f"]], _batches(_THREE, {"f": True})),
            expect_equal("a lone capability stays one batch", [["l", "l2"]], _batches([_split("l", "lint"), _split("l2", "lint", False)])),
        ],
    )

def _flag(argv, name):
    return argv[argv.index(name) + 1] if name in argv else None

def _summary(env):
    """Lists each shard run of a quality action as its mnemonic, shard and result basename."""
    actions = analysistest.target_under_test(env).actions
    parsed = {}
    for action in actions:
        if action.mnemonic == "DxQualityParse":
            argv = action.argv
            for (index, arg) in enumerate(argv):
                if arg == "--capture":
                    group = argv[index - 2:index + 6]
                    parsed[_flag(group, "--capture")] = (_flag(group, "--shard"), _flag(group, "--output").rsplit("/", 1)[-1])
    rows = []
    for action in actions:
        if action.mnemonic.startswith("DxRealQuality"):
            outputs = action.outputs.to_list()
            splits = [parsed[f.path] for f in outputs if f.path in parsed]
            for (shard, result) in splits:
                rows.append(action.mnemonic + " " + shard + " -> " + result)
            if not splits:
                rows.append(action.mnemonic + " " + _flag(action.argv, "--shard") + " -> " + ",".join([f.basename for f in outputs]))
    return sorted(rows)

def _results(env):
    """Lists the result basenames, each prefixed by its capability when a multi-capability bundle keeps it in dx_results_<capability>."""
    groups = analysistest.target_under_test(env)[OutputGroupInfo]
    if "dx_results" in groups:
        return sorted([f.basename for f in groups.dx_results.to_list()])
    return sorted([capability + ": " + f.basename for capability in ["format", "lint", "typecheck"] if "dx_results_" + capability in groups for f in groups["dx_results_" + capability].to_list()])

FORMAT_ROWS = [
    "DxRealQualityFormat real_format -> fixture_real_mixed-real-format.pb",
    "DxRealQualityFormat real_rust_format -> fixture_real_mixed-real-format-rust.pb",
]

LINT_ROWS = [
    "DxRealQualityLint real_lint -> fixture_real_mixed-real-lint.pb",
    "DxRealQualityLint real_rust_lint -> fixture_real_mixed-real-lint-rust.pb",
    "DxRealQualityLint real_text_lint -> fixture_real_mixed-real-lint-text.pb",
]

TYPECHECK_ROWS = [
    "DxRealQualityTypecheck real_rust_typecheck -> fixture_real_mixed-real-typecheck-rust.pb",
]

CHECK_ROWS = sorted(FORMAT_ROWS + LINT_ROWS + TYPECHECK_ROWS)

CHECK_BATCHES = 2

PYTHON_CHECK_ROWS = [
    "DxRealQualityFormat real_python_format -> fixture_real_python-real-format-py.pb",
    "DxRealQualityLint real_python_lint -> fixture_real_python-real-lint-py.pb",
    "DxRealQualityTypecheck real_python_typecheck -> fixture_real_python-real-typecheck-py.pb",
]

def _results_of(rows, by_capability):
    if by_capability:
        return sorted([row.split(" ", 1)[0].removeprefix("DxRealQuality").lower() + ": " + row.rsplit(" -> ", 1)[1] for row in rows])
    return sorted([row.rsplit(" -> ", 1)[1] for row in rows])

def _rows_impl(rows, batches, by_capability):
    def _impl(ctx):
        env = analysistest.begin(ctx)
        asserts.equals(env, rows, _summary(env))
        asserts.equals(env, _results_of(rows, by_capability), _results(env))
        if batches:
            actions = analysistest.target_under_test(env).actions
            for mnemonic in ["DxQualityPlan", "DxQualityParse"]:
                asserts.equals(env, batches, len([a for a in actions if a.mnemonic == mnemonic]), "the bundle runs its split shards in %d %s" % (batches, mnemonic))
        return analysistest.end(env)

    return _impl

def bundle_rows_test(rows, aspects, batches = 0, by_capability = False):
    """Makes an analysis test that the aspects produce exactly the quality action rows, in batches plan and parse actions when set."""
    return analysistest.make(_rows_impl(rows, batches, by_capability), extra_target_under_test_aspects = aspects)

def _one_producer_impl(ctx):
    env = analysistest.begin(ctx)
    producers = {}
    batched = {}
    for action in analysistest.target_under_test(env).actions:
        if action.mnemonic not in ["DxQualityPlan", "DxQualityParse", "DxRealQualityLint"]:
            continue
        outputs = sorted([f.path for f in action.outputs.to_list()])
        if len(outputs) > 1:
            batched[action.mnemonic] = True
        key = action.mnemonic + " " + " ".join(action.argv) + " -> " + " ".join(outputs)
        for path in outputs:
            if key not in producers.setdefault(path, []):
                producers[path].append(key)
    wanted = ["DxQualityPlan", "DxQualityParse"] + (["DxRealQualityLint"] if ctx.attr.exec_batched else [])
    asserts.equals(env, wanted, [mnemonic for mnemonic in wanted if batched.get(mnemonic)], "the bundle batches its split shards")
    asserts.equals(env, [], sorted([path for path, keys in producers.items() if len(keys) > 1]), "plan, exec and parse outputs with more than one producing action")
    return analysistest.end(env)

_one_producer_test = analysistest.make(
    _one_producer_impl,
    attrs = {"exec_batched": attr.bool(doc = "The split shards share a toolchain, so one exec action runs them all.")},
    extra_target_under_test_aspects = [_PRODUCER_BUNDLE, real_lint_aspect, real_text_lint_aspect, real_zig_lint_aspect],
)

_SEPARATE_FORMAT = [real_format_aspect, real_biome_format_aspect, real_docstrfmt_format_aspect, real_rust_format_aspect]
_SEPARATE_LINT = [real_lint_aspect, real_biome_lint_aspect, real_vale_lint_aspect, real_rust_lint_aspect, real_text_lint_aspect]
_SEPARATE_TYPECHECK = [real_typecheck_aspect, real_rust_typecheck_aspect]

_separate_format_test = bundle_rows_test(FORMAT_ROWS, _SEPARATE_FORMAT)
_bundle_format_test = bundle_rows_test(FORMAT_ROWS, [_FORMAT_BUNDLE], batches = 1)
_separate_lint_test = bundle_rows_test(LINT_ROWS, _SEPARATE_LINT)
_bundle_lint_test = bundle_rows_test(LINT_ROWS, [_LINT_BUNDLE], batches = 1)
_separate_check_test = bundle_rows_test(CHECK_ROWS, _SEPARATE_FORMAT + _SEPARATE_LINT + _SEPARATE_TYPECHECK)
_bundle_check_test = bundle_rows_test(CHECK_ROWS, [_CHECK_BUNDLE], batches = CHECK_BATCHES, by_capability = True)
_separate_python_check_test = bundle_rows_test(PYTHON_CHECK_ROWS, [real_format_aspect, real_lint_aspect, real_typecheck_aspect, real_python_format_aspect, real_python_lint_aspect, real_python_typecheck_aspect])
_bundle_python_check_test = bundle_rows_test(PYTHON_CHECK_ROWS, [_PYTHON_CHECK_BUNDLE], batches = 1, by_capability = True)

def _crate_format_impl(ctx):
    env = analysistest.begin(ctx)
    groups = analysistest.target_under_test(env)[OutputGroupInfo]
    asserts.equals(env, CRATE_FORMAT_RESULTS, sorted([f.basename for f in groups.dx_results_format.to_list()]), "a rust test's format results hold its crate's")
    asserts.equals(env, [], [f.basename for f in groups.dx_results_typecheck.to_list() if f.basename.startswith("fake_format-")], "only format follows the crate")
    return analysistest.end(env)

CRATE_FORMAT_RESULTS = ["fake_format-real-format-rust.pb"]

_crate_format_test = analysistest.make(_crate_format_impl, extra_target_under_test_aspects = [_CHECK_BUNDLE])

def bundle_analysis_tests(name):
    """Instantiates the bundle tests; the bundle and its separate members must match one shared expectation."""
    target = "//core/quality/testdata:fixture_real_mixed"
    _separate_format_test(name = name + "_separate_format", target_under_test = target)
    _bundle_format_test(name = name + "_bundle_format", target_under_test = target)
    _separate_lint_test(name = name + "_separate_lint", target_under_test = target)
    _bundle_lint_test(name = name + "_bundle_lint", target_under_test = target)
    _separate_check_test(name = name + "_separate_check", target_under_test = target)
    _bundle_check_test(name = name + "_bundle_check", target_under_test = target)
    _separate_python_check_test(name = name + "_separate_python_check", target_under_test = "//core/quality/testdata:fixture_real_python")
    _bundle_python_check_test(name = name + "_bundle_python_check", target_under_test = "//core/quality/testdata:fixture_real_python")
    _crate_format_test(name = name + "_crate_format", target_under_test = "//core/quality/testdata:fake_format_test")
    _one_producer_test(name = name + "_one_producer_zig", target_under_test = "//zig/tests/fixtures/hello:greet")
    _one_producer_test(name = name + "_one_producer_mixed", target_under_test = target, exec_batched = True)
    tests = ["_separate_format", "_bundle_format", "_separate_lint", "_bundle_lint", "_separate_check", "_bundle_check", "_separate_python_check", "_bundle_python_check", "_crate_format", "_one_producer_zig", "_one_producer_mixed"]
    native.test_suite(name = name, tests = [name + test for test in tests])
