"""Tests that a bundle aspect matches the member shard aspects it replaces."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//ansible/private/quality:ansible.bzl", _ANSIBLE_ALL = "MEMBER")
load("//cc/private/quality:cc.bzl", _CC_MEMBER = "MEMBER")
load("//core/quality/testdata:request_args.bzl", "action_requests", "check_unsafe_runs", "config_free")
load("//core/quality/testdata:unregistered_subject.bzl", "elixir_bytecode", "unregistered_subject")
load("//core/testing:defs.bzl", "expect_equal", "output_group_contents", "starlark_test", "target_test")
load("//erlang/private/quality:beam.bzl", _BEAM_MEMBER = "MEMBER")
load("//go/private/quality:go.bzl", _GO_MEMBER = "MEMBER")
load("//java/private/quality:jvm.bzl", _JVM_MEMBER = "MEMBER")
load("//javascript/private/quality:js.bzl", _JS_MEMBER = "MEMBER")
load("//rust/private/quality:rust.bzl", "real_rust_format_aspect", "real_rust_lint_aspect", _RUST_MEMBER = "MEMBER")
load("//zig/private/quality:zig.bzl", "real_zig_lint_aspect", _ZIG_MEMBER = "MEMBER")
load(":adapters.bzl", "REAL_ADAPTERS")
load(":compile_check.bzl", "COMPILE_CHECK_MNEMONICS")
load(":families/core.bzl", "real_biome_format_aspect", "real_biome_lint_aspect", "real_docstrfmt_format_aspect", "real_format_aspect", "real_lint_aspect", "real_vale_lint_aspect", _BIOME_MEMBER = "BIOME_MEMBER", _CORE_MEMBER = "MEMBER", _DOCSTRFMT_MEMBER = "DOCSTRFMT_MEMBER", _VALE_MEMBER = "VALE_MEMBER")
load(":families/shell.bzl", _SHELL_MEMBER = "MEMBER")
load(":families/text.bzl", "real_text_lint_aspect", _TEXT_MEMBER = "MEMBER")
load(":families/yaml.bzl", _YAML_ALL = "MEMBER")
load(":pipeline.bzl", "restrict_pipeline_classes")
load(":real_core.bzl", "RealClassInfo", "real_bundle_error", "real_classify_aspect", "real_config", "real_make_bundle_aspect", "real_make_guard_aspect", "real_member", "real_member_of_classes", "real_merged_config", "real_merged_toolchains", "real_shard_requires", "real_tool_table_error")

visibility(["//core/quality/..."])

_FORMAT_MEMBERS = [_CORE_MEMBER, _BIOME_MEMBER, _DOCSTRFMT_MEMBER, _RUST_MEMBER]
_LINT_MEMBERS = [_CORE_MEMBER, _BIOME_MEMBER, _VALE_MEMBER, _RUST_MEMBER, _TEXT_MEMBER]

_FORMAT_BUNDLE = real_make_bundle_aspect("format", _FORMAT_MEMBERS)
_LINT_BUNDLE = real_make_bundle_aspect("lint", _LINT_MEMBERS)
_PRODUCER_BUNDLE = real_make_bundle_aspect("lint", [_CORE_MEMBER, _TEXT_MEMBER, _ZIG_MEMBER])

def _fake_cfg(shard, suffix, attrs, capability = "lint"):
    """A config whose one tool lints, in a shard of the capability."""
    return real_config(
        {"ldc": {"capabilities": ["lint"], "kind": "upstream", "resources": "light"}},
        {shard: {"capability": capability, "doc": shard, "suffix": suffix, "extra_attrs": attrs}},
        shard = shard,
    )

_MEMBER_A = real_member(_fake_cfg("a", "-a", {"_dup": attr.label()}))
_MEMBER_B = real_member(_fake_cfg("b", "-b", {"_dup": attr.label()}))
_MEMBER_C = real_member(_fake_cfg("c", "-c", {}))
_MEMBER_D = real_member(_fake_cfg("d", "-a", {}))

_YAML_MEMBER = real_member(_YAML_ALL.cfg, ["real_yaml_format"])
_ANSIBLE_MEMBER = real_member(_ANSIBLE_ALL.cfg, ["real_ansible_format"])

def _trivy_cfg(family, resources = "light"):
    """A family config whose lint shard runs trivy_config on the family's own class."""
    row = {
        "flag": "trivy",
        "capabilities": ["lint"],
        "classes": [family],
        "kind": "file",
        "resources": resources,
        "shard": family,
    }
    return real_config({"trivy_config": row}, {"real_" + family + "_lint": {"capability": "lint", "doc": family, "shard": family}})

_TRIVY_MERGED = real_merged_config([_trivy_cfg("terraform"), _trivy_cfg("bicep"), _trivy_cfg("kubernetes")])
_YAML_MERGED = real_merged_config([_ANSIBLE_ALL.cfg, _YAML_ALL.cfg])

def _hosted_member(family, tool):
    """A family member whose lint shard runs the tool in the JVM host and whose format shard runs none."""
    row = {
        "capabilities": ["lint"],
        "jvm_entry": "a.B.main",
        "kind": "executable",
        "resources": "light",
        "shard": family,
    }
    return real_member(real_config({tool: row}, {family + "_" + capability: {"capability": capability, "doc": family, "shard": family} for capability in ["format", "lint"]}))

_HOSTED_A = _hosted_member("a", "pmd")
_HOSTED_B = _hosted_member("b", "spotbugs")

def _shard_tools(cfg):
    return {name: shard["tools"] for name, shard in cfg.shards.items()}

def _tools_of_classes(member, capability, classes):
    return _shard_tools(real_member_of_classes(member, capability, classes).cfg)

def _lint_attrs(classes):
    """Lists the attrs of the core lint shard that belong to a tool, for a check of these classes."""
    shards = real_member_of_classes(_CORE_MEMBER, "lint", classes).cfg.shards
    return [attr for attr in sorted(shards["real_lint"]["attrs"]) if attr.startswith("_actionlint") or attr.startswith("_taplo")]

def _cc_typecheck_requires(classes):
    """Counts the aspects that the C++ typecheck shard requires for a check of these classes."""
    return len(real_shard_requires(real_member_of_classes(_CC_MEMBER, "typecheck", classes).cfg.shards["real_cc_typecheck"]))

def _yamlfmt_runs(member, resolved, direct_paths):
    """Lists the sources that one member formats with yamlfmt."""
    kept = restrict_pipeline_classes(resolved, member.cfg.tool_classes, direct_paths)
    return [path for stage in kept if stage["tool"] == "yamlfmt" for path in stage["sources"]]

_MIXED_STAGES = [{"classes": ["ansible", "yaml"], "sources": ["play.yml", "plain.yaml"], "tool": "yamlfmt"}]
_MIXED_PATHS = {"ansible": ["play.yml"], "yaml": ["plain.yaml"]}
_YAML_ONLY_PATHS = {"yaml": ["plain.yaml"]}

def bundle_unit_tests(name):
    """Instantiates the bundle validation checks."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("real families bundle without an attr collision", "", real_bundle_error("lint", _LINT_MEMBERS)),
            expect_equal("an attr both members declare is a collision", "b and a both declare attr _dup", real_bundle_error("lint", [_MEMBER_A, _MEMBER_B])),
            expect_equal("a tool attr that both members run is not a collision", "", real_bundle_error("format", [_YAML_MEMBER, _ANSIBLE_MEMBER])),
            expect_equal("base attrs may repeat", "", real_bundle_error("lint", [_MEMBER_A, _MEMBER_C])),
            expect_equal("only a shard with a hosted JVM tool depends on the JVM host, so the other shards fetch no JDK", ["a_lint"], [name for name, shard in _HOSTED_A.cfg.shards.items() if "_jvm_host" in shard["attrs"]]),
            expect_equal("two shards may share the JVM host", "", real_bundle_error("lint", [_HOSTED_A, _HOSTED_B])),
            expect_equal("a member runs only the shards of the bundle's capability", "needs at least one lint shard", real_bundle_error("lint", [real_member(_CORE_MEMBER.cfg, ["real_format"])])),
            expect_equal("the core member runs no tool shard", ["real_format", "real_lint", "real_typecheck"], sorted(_CORE_MEMBER.shards)),
            expect_equal("a core tool member runs its own shards", ["real_biome_format", "real_biome_lint"], sorted(_BIOME_MEMBER.shards)),
            expect_equal("shards sharing an output suffix are rejected", "d and a share the output suffix -a", real_bundle_error("lint", [_MEMBER_A, _MEMBER_D])),
            expect_equal("a toolchain any member requires stays mandatory", [(str(Label("//t:a")), True), (str(Label("//t:b")), False)], [(str(t.toolchain_type), t.mandatory) for t in real_merged_toolchains([[config_common.toolchain_type("//t:a", mandatory = False)], [config_common.toolchain_type("//t:b", mandatory = False), config_common.toolchain_type("//t:a")]])]),
            expect_equal("the yaml shard formats only the non-ansible files", ["plain.yaml"], _yamlfmt_runs(_YAML_ALL, _MIXED_STAGES, _MIXED_PATHS)),
            expect_equal("the ansible shard formats only the ansible files", ["play.yml"], _yamlfmt_runs(_ANSIBLE_ALL, _MIXED_STAGES, _MIXED_PATHS)),
            expect_equal("each file gets exactly one yamlfmt run across both shards", ["plain.yaml", "play.yml"], sorted(_yamlfmt_runs(_YAML_ALL, _MIXED_STAGES, _MIXED_PATHS) + _yamlfmt_runs(_ANSIBLE_ALL, _MIXED_STAGES, _MIXED_PATHS))),
            expect_equal("the yaml and ansible members split the classes of yamlfmt", REAL_ADAPTERS["yamlfmt"]["format"], sorted(_YAML_ALL.cfg.tool_classes["yamlfmt"] + _ANSIBLE_ALL.cfg.tool_classes["yamlfmt"])),
            expect_equal("the ansible shard drops its yamlfmt stage when no ansible file is present", [], _yamlfmt_runs(_ANSIBLE_ALL, [{"classes": ["yaml"], "sources": ["plain.yaml"], "tool": "yamlfmt"}], _YAML_ONLY_PATHS)),
            expect_equal("a check of some classes keeps only the shards and tools that run on them", {"real_biome_lint": ["biome"]}, _tools_of_classes(_BIOME_MEMBER, "lint", ["jsx", "go"])),
            expect_equal("a tool that runs on the classes only for another capability is left out", {}, _tools_of_classes(_BIOME_MEMBER, "typecheck", ["jsx"])),
            expect_equal("a tool is left out for a class that its family does not run it on", [["real_ansible_format"], []], [_tools_of_classes(_ANSIBLE_MEMBER, "format", [class_id]).keys() for class_id in ["ansible", "yaml"]]),
            expect_equal("an attr that one core tool needs goes with that tool", [["_actionlint", "_actionlint_shellcheck"], ["_taplo", "_taplo_config", "_taplo_lint_schema"]], [_lint_attrs([class_id]) for class_id in ["github_workflow", "toml"]]),
            expect_equal("an aspect that one tool reads goes with that tool", [1, 2], [_cc_typecheck_requires(classes) for classes in [["c", "cpp"], ["c", "cuda"]]]),
            expect_equal("a check of some classes still follows the crate of a test", True, real_member_of_classes(real_member(_RUST_MEMBER.cfg, follows_crate = True), "format", ["rust"]).follows_crate),
            expect_equal("a consumer, which cannot edit the registry, gets no guard", None, real_make_guard_aspect(_GUARDED_MEMBERS, own_repo = "rules_dx+")),
            expect_equal("an empty bundle is rejected", "needs at least one lint shard", real_bundle_error("lint", [])),
            expect_equal("a shard without a tool is rejected, also next to one that runs a tool", "e runs no tool", real_bundle_error("format", [_YAML_MEMBER, real_member(_fake_cfg("e", "-e", {}, "format"))])),
            expect_equal("every family that wires trivy_config keeps it in its own shard", {"real_bicep_lint": ["trivy_config"], "real_kubernetes_lint": ["trivy_config"], "real_terraform_lint": ["trivy_config"]}, _shard_tools(_TRIVY_MERGED)),
            expect_equal("a tool several families wire covers the union of their classes", ["bicep", "kubernetes", "terraform"], _TRIVY_MERGED.tools["trivy_config"]["classes"]),
            expect_equal("merged family configs pass the table check", "", real_tool_table_error(_TRIVY_MERGED)),
            expect_equal("both yaml and ansible keep yamlfmt in their format shard", [True, True], ["yamlfmt" in _shard_tools(_YAML_MERGED)[name] for name in ["real_ansible_format", "real_yaml_format"]]),
            expect_equal("the merged view runs no hooks", ([], {}), (_YAML_MERGED.hook_order, _YAML_MERGED.context_hooks)),
            expect_equal("families that wire one tool differently are rejected", "real aspects: table tool 'trivy_config' differs between families outside classes and shard", real_tool_table_error(real_merged_config([_trivy_cfg("terraform"), _trivy_cfg("bicep", "medium")]))),
            expect_equal("two families declaring one shard are rejected", "real aspects: two families declare shard 'real_bicep_lint'", real_tool_table_error(real_merged_config([_trivy_cfg("bicep"), _trivy_cfg("bicep")]))),
        ],
    )

def _flag(argv, name):
    return argv[argv.index(name) + 1] if name in argv else None

def _summary(env):
    """Lists each shard run of a quality action as its mnemonic, shard and result basename."""
    actions = analysistest.target_under_test(env).actions
    parsed = {}
    rows = []
    for action in actions:
        if action.mnemonic == "DxQualityParse":
            argv = action.argv
            if action_requests(action):
                rows.append(action.mnemonic + " " + _flag(argv, "--shard") + " -> " + ",".join([f.basename for f in action.outputs.to_list()]))
            for (index, arg) in enumerate(argv):
                if arg == "--capture":
                    group = argv[index - 2:index + 6]
                    parsed[config_free(_flag(group, "--capture"))] = (_flag(group, "--shard"), _flag(group, "--output").rsplit("/", 1)[-1])
    for action in actions:
        if action.mnemonic.startswith("DxRealQuality"):
            outputs = action.outputs.to_list()
            splits = [parsed[config_free(f.path)] for f in outputs if config_free(f.path) in parsed]
            for (shard, result) in splits:
                rows.append(action.mnemonic + " " + shard + " -> " + result)
    return sorted(rows)

def _results(env, group):
    return sorted([f.basename for f in analysistest.target_under_test(env)[OutputGroupInfo][group].to_list()])

FORMAT_ROWS = [
    "DxRealQualityFormat real_format -> fixture_real_mixed-real-format.pb",
    "DxRealQualityFormat real_rust_format -> fixture_real_mixed-real-format-rust.pb",
]

LINT_ROWS = [
    "DxRealQualityLint real_lint -> fixture_real_mixed-real-lint.pb",
    "DxRealQualityLint real_rust_lint -> fixture_real_mixed-real-lint-rust.pb",
    "DxRealQualityLint real_text_lint -> fixture_real_mixed-real-lint-text.pb",
]

_UNSAFE_SHARDS = ["real_rust_lint"]

def _unsafe_rows(rows):
    """Returns the rows of the runs with unsafe fixes, by the row of the safe run."""
    return {row: row.removesuffix(".pb") + "-unsafe.pb" for row in rows if row.split(" ")[1] in _UNSAFE_SHARDS}

def _results_of(rows):
    return sorted([row.rsplit(" -> ", 1)[1] for row in rows])

def _rows_impl(rows, bundle):
    def _impl(ctx):
        env = analysistest.begin(ctx)
        unsafe = _unsafe_rows(rows)
        asserts.equals(env, sorted(rows + unsafe.values()), _summary(env))
        asserts.equals(env, _results_of(rows), _results(env, "dx_results"))
        asserts.equals(env, _results_of([unsafe.get(row, row) for row in rows]), _results(env, "dx_results_unsafe"))
        if bundle:
            actions = analysistest.target_under_test(env).actions
            toolchains = len([a for a in actions if a.mnemonic.startswith("DxRealQuality")])
            for mnemonic in ["DxQualityPlan", "DxQualityParse"]:
                asserts.equals(env, toolchains, len([a for a in actions if a.mnemonic == mnemonic and (mnemonic == "DxQualityPlan" or not action_requests(a))]), "the bundle runs the split shards of each toolchain in one " + mnemonic)
        return analysistest.end(env)

    return _impl

def bundle_rows_test(rows, aspects, bundle = False):
    """Makes an analysis test that the aspects produce exactly the quality action rows, and those of the unsafe runs."""
    return analysistest.make(_rows_impl(rows, bundle), extra_target_under_test_aspects = aspects)

def _one_producer_impl(ctx):
    env = analysistest.begin(ctx)
    producers = {}
    batched = {}
    for action in analysistest.target_under_test(env).actions:
        if action.mnemonic not in ["DxQualityPlan", "DxQualityParse", "DxRealQualityLint"]:
            continue
        outputs = sorted([f.path for f in action.outputs.to_list()])
        if len([path for path in outputs if not path.endswith("-parse-plan.json")]) > 1:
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

_QUALITY_STEPS = ["DxQualityParse", "DxQualityPlan", "DxRealQualityLint"]
_DEPENDENCY_BUNDLE = real_make_bundle_aspect("lint", [_JVM_MEMBER, _TEXT_MEMBER])

def _dependency_reads_impl(env, target):
    makers = [f.owner for f in env.ctx.files.dependency]
    readers = {}
    for action in target.actions:
        if action.mnemonic not in _QUALITY_STEPS:
            continue
        reads = any([f.owner in makers for f in action.inputs.to_list()])
        for f in action.outputs.to_list():
            for shard in env.ctx.attr.shards:
                if f.basename.startswith("%s-real-lint-%s" % (target.label.name, shard)):
                    readers.setdefault(shard, {}).setdefault(action.mnemonic, {})[reads] = True
    wanted = {shard: {"DxQualityParse": [True], "DxQualityPlan": [True], "DxRealQualityLint": [shard in env.ctx.attr.readers]} for shard in env.ctx.attr.shards}
    asserts.equals(env, wanted, {shard: {step: sorted(steps[step]) for step in sorted(steps)} for shard, steps in sorted(readers.items())}, "which steps of each shard take files of the dependency")

_DEPENDENCY_READS = {
    "attrs": {
        "dependency": attr.label(doc = "A dependency of the target under test, which makes the files its dependents read."),
        "readers": attr.string_list(doc = "The shards whose exec takes files that the dependency makes; the plan and the parse are shared by all shards."),
        "shards": attr.string_list(doc = "All shards of the bundle that run on the target."),
    },
    "extra_target_under_test_aspects": [_DEPENDENCY_BUNDLE],
}
_dependency_reads_test = target_test(_dependency_reads_impl, **_DEPENDENCY_READS)
_built_tool_dependency_reads_test = target_test(
    _dependency_reads_impl,
    config_settings = {str(Label("//config:tool_typos")): str(Label("//core/quality/plan:quality_plan"))},
    **_DEPENDENCY_READS,
)

_separate_format_test = bundle_rows_test(FORMAT_ROWS, [real_format_aspect, real_biome_format_aspect, real_docstrfmt_format_aspect, real_rust_format_aspect])
_bundle_format_test = bundle_rows_test(FORMAT_ROWS, [_FORMAT_BUNDLE], bundle = True)
_separate_lint_test = bundle_rows_test(LINT_ROWS, [real_lint_aspect, real_biome_lint_aspect, real_vale_lint_aspect, real_rust_lint_aspect, real_text_lint_aspect])
_bundle_lint_test = bundle_rows_test(LINT_ROWS, [_LINT_BUNDLE], bundle = True)

_ClassifiedInfo = provider(doc = "Whether real_classify_aspect ran on a target.", fields = {"classified": "bool"})

def _classified_probe_impl(target, _ctx):
    return [_ClassifiedInfo(classified = RealClassInfo in target)]

_classified_probe = aspect(
    implementation = _classified_probe_impl,
    doc = "Requires real_classify_aspect the way the bundle aspects do and reports whether it ran.",
    requires = [real_classify_aspect],
)

def _classified_impl(expected):
    def check(env, target):
        asserts.equals(env, expected, target[_ClassifiedInfo].classified)

    return check

_classified_test = target_test(_classified_impl(True), extra_target_under_test_aspects = [_classified_probe])
_unclassified_test = target_test(_classified_impl(False), extra_target_under_test_aspects = [_classified_probe])

_GUARDED_MEMBERS = [_BEAM_MEMBER, _CC_MEMBER, _RUST_MEMBER, _ZIG_MEMBER]
_GUARD = real_make_guard_aspect(_GUARDED_MEMBERS)
_GUARDED_BUNDLE = real_make_bundle_aspect("lint", _GUARDED_MEMBERS, _GUARD)

_JS_BUNDLE = real_make_bundle_aspect("format", [_BIOME_MEMBER, _JS_MEMBER, _CC_MEMBER])
_SHELL_BUNDLE = real_make_bundle_aspect("format", [_SHELL_MEMBER])
_RUST_CHECK = real_make_bundle_aspect("format", [_RUST_MEMBER], require_tools = True)
_CC_BUNDLE = real_make_bundle_aspect("format", [_CC_MEMBER])
_CGO_BUNDLE = real_make_bundle_aspect("lint", [_CC_MEMBER, _GO_MEMBER, _TEXT_MEMBER])

def _unrecognized_impl(expected):
    def check(env, target):
        asserts.equals(env, expected, output_group_contents(target, "dx_unrecognized"))

    return check

def _tool_sources(target, tool):
    """Returns the sources of each stage that runs the tool on the target."""
    plans = [request for action in target.actions if action.mnemonic == "DxQualityPlan" for request in action_requests(action)]
    return [stage["sources"] for request in plans for stage in request.doc["stages"] if stage["tool"] == tool]

def _biome_impl(source, runs = 1):
    def check(env, target):
        asserts.equals(env, [[source]] * runs, _tool_sources(target, "biome"))

    return check

_JS_LINT_BUNDLE = real_make_bundle_aspect("lint", [_BIOME_MEMBER, _JS_MEMBER])

def _unsafe_impl(tool):
    def check(env, target):
        check_unsafe_runs(env, target, tool)

    return check

_unsafe_biome_test = target_test(_unsafe_impl("biome"), extra_target_under_test_aspects = [_JS_LINT_BUNDLE])
_unsafe_clippy_test = target_test(_unsafe_impl("clippy"), extra_target_under_test_aspects = [_LINT_BUNDLE])
_plain_js_library_test = target_test(_biome_impl("javascript/tests/conformance/format_dirty.js"), extra_target_under_test_aspects = [_JS_BUNDLE])
_plain_js_binary_test = target_test(_biome_impl("javascript/tests/conformance/lint_dirty.js", runs = 2), extra_target_under_test_aspects = [_JS_LINT_BUNDLE])
_plain_ts_project_test = target_test(_biome_impl("typescript/tests/conformance/format_dirty.ts"), extra_target_under_test_aspects = [_JS_BUNDLE])

def _cgo_impl(env, target):
    """Checks typos reads every source of a plain cgo target and the C files that get no clang-tidy are named."""
    text = [f.basename for f in target[OutputGroupInfo].dx_results.to_list() if f.basename.endswith("-text.pb")]
    asserts.equals(env, ["upstream_cgo-real-lint-text.pb"], text)
    asserts.equals(env, [["go/tests/fixtures/cgo/add.c", "go/tests/fixtures/cgo/add.h", "go/tests/fixtures/cgo/cgo.go"]], _tool_sources(target, "typos"))
    asserts.equals(
        env,
        ["clang_tidy on go/tests/fixtures/cgo/add.c go/tests/fixtures/cgo/add.h: skipped, the target has no C or C++ compile command; put them in a cc_library, which a Go target lists in cdeps, to check them\n"],
        output_group_contents(target, "dx_skips"),
    )

_cgo_test = target_test(_cgo_impl, extra_target_under_test_aspects = [_CGO_BUNDLE])

_names_unrecognized_test = target_test(_unrecognized_impl(["attribute_shapes\tcore/quality/testdata/real_dirty.js\n"]), extra_target_under_test_aspects = [_JS_BUNDLE])
_names_web_test = target_test(_unrecognized_impl(["attribute_shapes\tcore/quality/testdata/real_clean.graphql\nattribute_shapes\tcore/quality/testdata/real_clean.html\n"]), extra_target_under_test_aspects = [_JS_BUNDLE])
_names_every_shape_test = target_test(
    _unrecognized_impl(["".join(["attribute_shapes\tcore/quality/testdata/" + name + "\n" for name in ["real_clean.js", "real_clean.jsx", "real_clean.ts", "real_clean.tsx", "real_dirty.js"]])]),
    extra_target_under_test_aspects = [_JS_BUNDLE],
)
_CARRIED = ["rust_library\tcore/quality/testdata/real_clean.js\n"]
_names_carried_test = target_test(_unrecognized_impl(_CARRIED), extra_target_under_test_aspects = [_JS_BUNDLE])
_check_names_carried_test = target_test(_unrecognized_impl(_CARRIED), extra_target_under_test_aspects = [_RUST_CHECK])
_names_attributes_test = target_test(
    _unrecognized_impl(["attribute_shapes\tcore/quality/testdata/real_clean.js\nattribute_shapes\tcore/quality/testdata/real_dirty.js\n"]),
    extra_target_under_test_aspects = [_JS_BUNDLE],
)
_names_nothing_test = target_test(_unrecognized_impl([]), extra_target_under_test_aspects = [_JS_BUNDLE])
_names_no_dependency_test = target_test(_unrecognized_impl([]), extra_target_under_test_aspects = [_SHELL_BUNDLE])
_names_no_unselected_language_test = target_test(_unrecognized_impl([]), extra_target_under_test_aspects = [_CC_BUNDLE])

_names_unrecognized_part_test = target_test(_unrecognized_impl(["js_library\tcore/quality/testdata/real_clean.c\n"]), extra_target_under_test_aspects = [_JS_BUNDLE])

_CheckedInfo = provider(doc = "The targets behind a wrapper that a bundle checks.", fields = {"names": "depset of target names"})

def _checked_probe_impl(target, ctx):
    checked = OutputGroupInfo in target and len(getattr(target[OutputGroupInfo], "dx_results", depset()).to_list()) > 0
    deps = [getattr(ctx.rule.attr, name, None) for name in _WRAPPED_ATTRS]
    return [_CheckedInfo(names = depset(
        [target.label.name] if checked else [],
        transitive = [dep[_CheckedInfo].names for dep in deps if type(dep) == "Target" and _CheckedInfo in dep],
    ))]

_WRAPPED_ATTRS = ["ts_project", "upstream"]

_checked_probe = aspect(
    implementation = _checked_probe_impl,
    attr_aspects = _WRAPPED_ATTRS,
    doc = "Lists the targets that the JavaScript format bundle checks among a wrapper and the private targets behind it.",
    requires = [_JS_BUNDLE],
)

def _checked_once_impl(env, target):
    asserts.equals(env, [target.label.name], sorted(target[_CheckedInfo].names.to_list()))

_checked_once_test = target_test(_checked_once_impl, extra_target_under_test_aspects = [_checked_probe])

_JS_TYPECHECK_BUNDLE = real_make_bundle_aspect("typecheck", [_JS_MEMBER])

def _unconfigured_impl(sources):
    def _impl(env, target):
        asserts.equals(env, [], [action.mnemonic for action in target.actions if action.mnemonic == "TscDiagnostics"])
        asserts.equals(
            env,
            ["tsc on " + " ".join(sources) + ": skipped, give the target one tsconfig.json, in srcs or as a ts_config in deps, to type-check them\n"],
            output_group_contents(target, "dx_skips"),
        )

    return _impl

_unconfigured_test = target_test(
    _unconfigured_impl(["typescript/tests/fixtures/typecheck_config/src/alias.ts", "typescript/tests/fixtures/typecheck_config/src/lib/label.ts"]),
    extra_target_under_test_aspects = [_JS_TYPECHECK_BUNDLE],
)

_several_configs_test = target_test(
    _unconfigured_impl(["javascript/tests/fixtures/typecheck/PlainLabel.vue"]),
    extra_target_under_test_aspects = [_JS_TYPECHECK_BUNDLE],
)

def _unrecognized_tests(name):
    _names_unrecognized_part_test(name = name + "_part_test", size = "small", target_under_test = "//core/quality/testdata:fixture_unrecognized_part")
    for case, test in {"carried": _names_carried_test, "carried_check": _check_names_carried_test}.items():
        test(name = name + "_" + case + "_test", size = "small", target_under_test = "//core/quality/testdata:fixture_unrecognized_carried")
    _names_attributes_test(name = name + "_attributes_test", size = "small", target_under_test = "//core/quality/testdata:fixture_unrecognized_js_names")
    _names_unrecognized_test(name = name + "_named_test", size = "small", target_under_test = "//core/quality/testdata:fixture_unrecognized_js")
    _names_no_unselected_language_test(name = name + "_unselected_test", size = "small", target_under_test = "//core/quality/testdata:fixture_unrecognized_js")
    _names_no_dependency_test(name = name + "_dependency_test", size = "small", target_under_test = "//core/quality/testdata:fixture_packaged_script")
    _names_every_shape_test(name = name + "_shapes_test", size = "small", target_under_test = "//core/quality/testdata:fixture_unrecognized_shapes")
    _names_web_test(name = name + "_web_test", size = "small", target_under_test = "//core/quality/testdata:fixture_unrecognized_web")
    silent = {
        "blocked": "//core/quality/testdata:fixture_unrecognized_js_blocked",
        "data": "//core/quality/testdata:fixture_unrecognized_js_data",
        "owned": "//core/quality/testdata:fixture_real_mixed",
        "recognized": "//core/quality/testdata:fixture_upstream_cc",
        "wrapped": "//core/quality/testdata:fixture_unrecognized_js_upstream",
    }
    for case, target in silent.items():
        _names_nothing_test(name = name + "_" + case + "_test", size = "small", target_under_test = target)
    return [name + "_" + case + "_test" for case in ["attributes", "carried", "carried_check", "dependency", "named", "part", "shapes", "unselected", "web"] + silent.keys()]

def _guard_fails_impl(ctx):
    env = analysistest.begin(ctx)
    for part in ["rule kind " + ctx.attr.problem, "carriers in core/quality/core_aspects.json"]:
        asserts.expect_failure(env, part)
    return analysistest.end(env)

def _guard_fails(aspect):
    return analysistest.make(
        _guard_fails_impl,
        attrs = {"problem": attr.string(doc = "The kind and the problem the failure names.")},
        expect_failure = True,
        extra_target_under_test_aspects = [aspect],
    )

_guard_fails_test = _guard_fails(_GUARD)
_guarded_bundle_fails_test = _guard_fails(_GUARDED_BUNDLE)

def _guard_passes_impl(env, target):
    asserts.true(env, DefaultInfo in target)

_guard_passes_test = target_test(_guard_passes_impl, extra_target_under_test_aspects = [_GUARD])

def _guard_tests(name):
    owns = "unregistered_subject owns quality sources that no check visits: core/quality/testdata/clean.rs"
    replays = "{} has compile actions that no check replays"
    subjects = {
        "cc_info": owns,
        "compile_action": replays.format("unregistered_subject"),
        "nothing": "",
        "sources": owns,
    }
    for carries in subjects:
        unregistered_subject(name = name + "_" + carries, srcs = ["//core/quality/testdata:plain"], carries = carries, mnemonic = COMPILE_CHECK_MNEMONICS[0], tags = ["manual"])
    elixir_bytecode(name = name + "_replayed_kind", tags = ["manual"])
    subjects["replayed_kind"] = replays.format("elixir_bytecode")
    tests = [name + "_registered_test"]
    _guard_passes_test(name = name + "_registered_test", size = "small", target_under_test = "//core/quality/testdata:fixture_real_mixed")
    for subject, problem in subjects.items():
        test = name + "_" + subject + "_test"
        tests.append(test)
        if problem == "":
            _guard_passes_test(name = test, size = "small", target_under_test = ":" + name + "_" + subject)
            continue
        _guard_fails_test(name = test, size = "small", problem = problem, target_under_test = ":" + name + "_" + subject)
        tests.append(name + "_" + subject + "_bundle_test")
        _guarded_bundle_fails_test(name = tests[-1], size = "small", problem = problem, target_under_test = ":" + name + "_" + subject)
    return tests

def bundle_analysis_tests(name):
    """Instantiates the bundle tests; the bundle and its separate members must match one shared expectation."""
    target = "//core/quality/testdata:fixture_real_mixed"
    _separate_format_test(name = name + "_separate_format", size = "small", target_under_test = target)
    _bundle_format_test(name = name + "_bundle_format", size = "small", target_under_test = target)
    _separate_lint_test(name = name + "_separate_lint", size = "small", target_under_test = target)
    _bundle_lint_test(name = name + "_bundle_lint", size = "small", target_under_test = target)
    _one_producer_test(name = name + "_one_producer_zig", size = "small", target_under_test = "//zig/tests/fixtures/hello:greet")
    _one_producer_test(name = name + "_one_producer_mixed", size = "small", target_under_test = target, exec_batched = True)
    dependency_reads = []
    for case, test, readers in [
        ("source_tool", _dependency_reads_test, ["jvm"]),
        ("built_tool", _built_tool_dependency_reads_test, ["jvm", "text"]),
    ]:
        dependency_reads.append(name + "_dependency_reads_" + case)
        test(
            name = dependency_reads[-1],
            size = "small",
            dependency = "//core/quality/tests/testdata/spotbugs_owned:dep",
            readers = readers,
            shards = ["jvm", "text"],
            target_under_test = "//core/quality/tests/testdata/spotbugs_owned:app",
        )
    _classified_test(name = name + "_classifies_admitted", size = "small", target_under_test = target)
    _unclassified_test(name = name + "_skips_inert", size = "small", target_under_test = "//core/quality/testdata:plain")
    guard_tests = _guard_tests(name + "_guard")
    _cgo_test(name = name + "_plain_cgo", size = "small", target_under_test = "//go/tests/fixtures/cgo:upstream_cgo")
    _unsafe_biome_test(name = name + "_unsafe_biome", size = "small", target_under_test = "//javascript/tests/conformance:upstream_lint_dirty")
    _unsafe_clippy_test(name = name + "_unsafe_clippy", size = "small", target_under_test = target)
    _plain_js_library_test(name = name + "_plain_js_library", size = "small", target_under_test = "//javascript/tests/conformance:upstream_format_dirty")
    _plain_js_binary_test(name = name + "_plain_js_binary", size = "small", target_under_test = "//javascript/tests/conformance:upstream_lint_dirty")
    _plain_ts_project_test(name = name + "_plain_ts_project", size = "small", target_under_test = "//typescript/tests/conformance:upstream_format_dirty")
    once = []
    for subject in ["app_main", "app_test"]:
        once.append(name + "_checks_" + subject + "_once")
        _checked_once_test(name = once[-1], size = "small", target_under_test = "//core/quality/testdata/eslint_typed_owned/app:" + subject)
    _unconfigured_test(name = name + "_unconfigured_ts", size = "small", target_under_test = "//typescript/tests/fixtures/typecheck_config:unconfigured")
    several = []
    for subject in ["several_configs", "several_configs_plain"]:
        several.append(name + "_" + subject)
        _several_configs_test(name = several[-1], size = "small", target_under_test = "//javascript/tests/fixtures/typecheck:" + subject)
    native.test_suite(name = name, tests = guard_tests + dependency_reads + once + several + _unrecognized_tests(name + "_unrecognized") + [name + "_unconfigured_ts", name + "_plain_cgo", name + "_unsafe_biome", name + "_unsafe_clippy", name + "_plain_js_library", name + "_plain_js_binary", name + "_plain_ts_project", name + "_separate_format", name + "_bundle_format", name + "_separate_lint", name + "_bundle_lint", name + "_one_producer_zig", name + "_one_producer_mixed", name + "_classifies_admitted", name + "_skips_inert"])
