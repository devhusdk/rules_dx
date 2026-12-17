"""Analysis tests that llvm runtime compiles are path mapped and match across two configurations, while consumer C++ actions and runtime archives stay unmapped."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_ATTRS", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//core/private/testing:defs.bzl", "target_test")

_PATH_MAPPING = "supports-path-mapping"

_UNREAD_SETTING = str(Label(":path_mapping_unread"))

_BUILTINS = Label("@llvm-project//compiler-rt:builtins")

_MAPPED_ACTIONS = [ACTION_NAMES.c_compile, ACTION_NAMES.cpp_compile, ACTION_NAMES.assemble, ACTION_NAMES.preprocess_assemble]

_UNMAPPED_ACTIONS = [
    ACTION_NAMES.cpp_header_parsing,
    ACTION_NAMES.cpp_link_static_library,
    ACTION_NAMES.cpp_link_executable,
    ACTION_NAMES.cpp_link_dynamic_library,
    ACTION_NAMES.lto_backend,
    ACTION_NAMES.cpp_module_compile,
    ACTION_NAMES.cpp_module_codegen,
    ACTION_NAMES.linkstamp_compile,
    ACTION_NAMES.objcpp_compile,
    ACTION_NAMES.clif_match,
    ACTION_NAMES.validate_static_library,
]

def _requirements(ctx):
    """Returns the execution requirements the configured cc toolchain gives each action name it enables."""
    cc_toolchain = find_cc_toolchain(ctx)
    features = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc_toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    return {
        action: cc_common.get_execution_requirements(feature_configuration = features, action_name = action)
        for action in _MAPPED_ACTIONS + _UNMAPPED_ACTIONS
        if cc_common.action_is_enabled(feature_configuration = features, action_name = action)
    }

def _mapped(path):
    """Returns path with its configuration directory replaced by `cfg`, as --experimental_output_paths=strip rewrites it."""
    parts = path.split("bazel-out/")
    return "bazel-out/".join([parts[0]] + ["cfg/" + part.partition("/")[2] for part in parts[1:]])

_BuiltinsInfo = provider(
    doc = "The compiles of compiler-rt builtins under a target and the execution requirements of its toolchain.",
    fields = ["actions", "requirements"],
)

def _builtins_impl(target, ctx):
    if target.label == _BUILTINS:
        return [_BuiltinsInfo(actions = [a for a in target.actions if a.mnemonic == "CppCompile"], requirements = _requirements(ctx))]
    for name in dir(ctx.rule.attr):
        value = getattr(ctx.rule.attr, name)
        for dep in value if type(value) == "list" else [value]:
            if type(dep) == "Target" and _BuiltinsInfo in dep:
                return [dep[_BuiltinsInfo]]
    return []

_builtins = aspect(
    implementation = _builtins_impl,
    doc = "Finds compiler-rt builtins below a runtime.",
    attr_aspects = ["*"],
    attrs = CC_TOOLCHAIN_ATTRS,
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(mandatory = False),
)

def _unread_transition(value):
    """Returns a transition that sets a setting no runtime reads to value."""
    return transition(
        implementation = lambda _settings, _attr: {_UNREAD_SETTING: value},
        inputs = [],
        outputs = [_UNREAD_SETTING],
    )

_RuntimePairInfo = provider(doc = "Builtins below one runtime in two configurations that differ only in a setting it does not read.", fields = ["first", "second"])

def _runtime_pair_impl(ctx):
    return [_RuntimePairInfo(first = ctx.attr.runtime[0][_BuiltinsInfo], second = ctx.attr.moved_runtime[0][_BuiltinsInfo])]

_runtime_pair = rule(
    implementation = _runtime_pair_impl,
    doc = "Builds one runtime in two configurations whose runtime output directories differ.",
    attrs = {
        "moved_runtime": attr.label(cfg = _unread_transition("moved"), aspects = [_builtins], doc = "The runtime in the second configuration."),
        "runtime": attr.label(cfg = _unread_transition(""), aspects = [_builtins], doc = "The runtime in the first configuration."),
    },
)

def _compiles(builtins):
    """Returns the builtins CppCompile actions, by primary output."""
    return {a.outputs.to_list()[0].short_path: a for a in builtins.actions}

def _runtime_pair_test_impl(env, subject):
    pair = subject[_RuntimePairInfo]
    for builtins in [pair.first, pair.second]:
        for action in _MAPPED_ACTIONS:
            asserts.true(env, _PATH_MAPPING in builtins.requirements[action], "runtime %s is not path mapped: %s" % (action, builtins.requirements[action]))
        for action in _UNMAPPED_ACTIONS:
            asserts.false(env, _PATH_MAPPING in builtins.requirements.get(action, []), "runtime %s is path mapped, but names some inputs or outputs by unmapped path" % action)
    first = _compiles(pair.first)
    second = _compiles(pair.second)
    asserts.true(env, len(first) > 0, "the builtins run no CppCompile action")
    asserts.equals(env, sorted(first.keys()), sorted(second.keys()), "the builtins compile other sources in the second configuration")
    roots = {a.outputs.to_list()[0].root.path: None for a in first.values() + second.values()}
    asserts.equals(env, 2, len(roots), "the two configurations share an output directory, so they cannot show a cache miss: " + repr(roots.keys()))
    for output, action in first.items():
        other = second[output]
        asserts.equals(env, [_mapped(arg) for arg in action.argv], [_mapped(arg) for arg in other.argv], "%s argv differs once path mapped, so the two never share a cache entry" % output)
        asserts.equals(env, action.env, other.env, "%s env differs between the configurations" % output)

runtime_pair_test = target_test(
    _runtime_pair_test_impl,
    config_settings = {
        "//command_line_option:collect_code_coverage": False,
        "//command_line_option:experimental_output_paths": "strip",
    },
)

_RequirementsInfo = provider(doc = "The execution requirements of the cc toolchain, by action name.", fields = ["requirements"])

def _consumer_requirements_impl(ctx):
    return [_RequirementsInfo(requirements = _requirements(ctx))]

_consumer_requirements = rule(
    implementation = _consumer_requirements_impl,
    doc = "Reports the execution requirements of the cc toolchain a consumer target resolves.",
    attrs = CC_TOOLCHAIN_ATTRS,
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(),
)

def _consumer_unmapped_impl(env, target):
    for action, requirements in target[_RequirementsInfo].requirements.items():
        asserts.false(env, _PATH_MAPPING in requirements, "consumer %s is path mapped, but module maps and rules that copy toolchain requirements name unmapped paths" % action)

consumer_unmapped_test = target_test(
    _consumer_unmapped_impl,
    config_settings = {"//command_line_option:experimental_output_paths": "strip"},
)

def path_mapping_tests(name, runtime, size = "small"):
    """Fails when the builtins below runtime compile differently in two configurations once path mapped, or a consumer or archive action is path mapped."""
    _runtime_pair(name = name + "_pair", runtime = runtime, moved_runtime = runtime, testonly = True)
    runtime_pair_test(name = name + "_runtime", target_under_test = name + "_pair", size = size)
    _consumer_requirements(name = name + "_toolchain", testonly = True)
    consumer_unmapped_test(name = name + "_consumer", target_under_test = name + "_toolchain", size = size)
    native.test_suite(
        name = name,
        tests = [name + "_runtime", name + "_consumer"],
    )
