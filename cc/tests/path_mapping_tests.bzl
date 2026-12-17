"""Tests that llvm runtime compiles are path mapped and match across two configurations, while consumer C++ actions and runtime archives stay unmapped."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_ATTRS", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//core/private/testing:defs.bzl", "target_test")
load("//python:defs.bzl", "python_test")

_PATH_MAPPING = "supports-path-mapping"

_UNREAD_SETTING = str(Label(":path_mapping_unread"))

_RUNTIME_LIBRARIES = [
    Label("@llvm-project//compiler-rt:builtins"),
    Label("@llvm-project//libunwind:libunwind"),
]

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

_RuntimeCompilesInfo = provider(
    doc = "The compiles of the runtime libraries under a target, by object, and the execution requirements of their toolchain.",
    fields = ["compiles", "requirements"],
)

def _runtime_compiles_impl(target, ctx):
    if target.label in _RUNTIME_LIBRARIES:
        compiles = {}
        for action in target.actions:
            if action.mnemonic == "CppCompile":
                outputs = action.outputs.to_list()
                dotd = [f for f in outputs if f.extension == "d"]
                compiles[outputs[0].short_path] = struct(action = action, dotd = dotd[0] if dotd else None)
        return [_RuntimeCompilesInfo(compiles = compiles, requirements = [_requirements(ctx)])]
    compiles, requirements = {}, []
    for name in dir(ctx.rule.attr):
        value = getattr(ctx.rule.attr, name)
        for dep in value if type(value) == "list" else [value]:
            if type(dep) == "Target" and _RuntimeCompilesInfo in dep:
                compiles |= dep[_RuntimeCompilesInfo].compiles
                requirements += dep[_RuntimeCompilesInfo].requirements
    return [_RuntimeCompilesInfo(compiles = compiles, requirements = requirements)] if compiles else []

_runtime_compiles = aspect(
    implementation = _runtime_compiles_impl,
    doc = "Finds the compiles of the runtime libraries below a runtime.",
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

def _source(action):
    """Returns the source file a compile action compiles."""
    argv = action.argv
    return argv[argv.index("-c") + 1]

_RuntimePairInfo = provider(doc = "Runtime compiles in two configurations that differ only in a setting no runtime reads.", fields = ["first", "second"])

def _merged(runtimes):
    """Returns the runtime compiles below runtimes as one provider."""
    compiles, requirements = {}, []
    for runtime in runtimes:
        compiles |= runtime[_RuntimeCompilesInfo].compiles
        requirements += runtime[_RuntimeCompilesInfo].requirements
    return _RuntimeCompilesInfo(compiles = compiles, requirements = requirements)

def _dependency_files(ctx, which, compiles):
    """Links the dependency file of each compile under a directory named which, so both configurations fit in one runfiles tree."""
    links = []
    for output, compile in sorted(compiles.items()):
        link = ctx.actions.declare_file("%s/%s/%s.d" % (ctx.label.name, which, output.removeprefix("../")))
        ctx.actions.symlink(output = link, target_file = compile.dotd)
        links.append(link)
    return depset(links)

def _runtime_pair_impl(ctx):
    first = _merged(ctx.attr.runtimes)
    second = _merged(ctx.attr.moved_runtimes)
    return [
        _RuntimePairInfo(first = first, second = second),
        OutputGroupInfo(
            first = _dependency_files(ctx, "first", first.compiles),
            second = _dependency_files(ctx, "second", second.compiles),
        ),
    ]

_runtime_pair = rule(
    implementation = _runtime_pair_impl,
    doc = "Builds runtimes in two configurations whose runtime output directories differ.",
    attrs = {
        "moved_runtimes": attr.label_list(cfg = _unread_transition("moved"), aspects = [_runtime_compiles], doc = "The runtimes in the second configuration."),
        "runtimes": attr.label_list(cfg = _unread_transition(""), aspects = [_runtime_compiles], doc = "The runtimes in the first configuration."),
    },
)

def _runtime_pair_test_impl(env, subject):
    pair = subject[_RuntimePairInfo]
    for runtimes in [pair.first, pair.second]:
        asserts.equals(env, len(_RUNTIME_LIBRARIES), len(runtimes.requirements), "a runtime library was not found below the runtimes")
        for requirements in runtimes.requirements:
            for action in _MAPPED_ACTIONS:
                asserts.true(env, _PATH_MAPPING in requirements[action], "runtime %s is not path mapped: %s" % (action, requirements[action]))
            for action in _UNMAPPED_ACTIONS:
                asserts.false(env, _PATH_MAPPING in requirements.get(action, []), "runtime %s is path mapped, but names some inputs or outputs by unmapped path" % action)
    first, second = pair.first.compiles, pair.second.compiles
    asserts.equals(env, sorted(first.keys()), sorted(second.keys()), "the runtimes compile other sources in the second configuration")
    kinds = {_source(compile.action).rpartition(".")[2]: None for compile in first.values()}
    asserts.true(env, "cpp" in kinds and "c" in kinds, "the runtimes compile no C or no C++ source: " + repr(kinds.keys()))
    roots = {compile.action.outputs.to_list()[0].root.path: None for compile in first.values() + second.values()}
    asserts.equals(env, 2, len(roots), "the two configurations share an output directory, so they cannot show a cache miss: " + repr(roots.keys()))
    for output, compile in first.items():
        asserts.true(env, compile.dotd != None, "%s writes no dependency file" % output)
        asserts.equals(env, compile.action.env, second[output].action.env, "%s env differs between the configurations" % output)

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

def path_mapping_tests(name, runtimes, size = "small"):
    """Fails when the runtime compiles below runtimes are not path mapped when they run or differ between two configurations, or a consumer or archive action is path mapped."""
    _runtime_pair(name = name + "_pair", runtimes = runtimes, moved_runtimes = runtimes, testonly = True)
    runtime_pair_test(name = name + "_runtime", target_under_test = name + "_pair", size = size)
    for which in ["first", "second"]:
        native.filegroup(name = name + "_" + which, srcs = [name + "_pair"], output_group = which, testonly = True)
    python_test(
        name = name + "_dependency_files",
        size = size,
        srcs = ["path_mapping_test.py"],
        data = [name + "_first", name + "_second"],
        dep_group = "dx-python-tools-test",
        env = {
            "FIRST": "$(rootpaths %s_first)" % name,
            "SECOND": "$(rootpaths %s_second)" % name,
        },
        deps = ["@dx_quality_pypi//pytest"],
    )
    _consumer_requirements(name = name + "_toolchain", testonly = True)
    consumer_unmapped_test(name = name + "_consumer", target_under_test = name + "_toolchain", size = size)
    native.test_suite(
        name = name,
        tests = [name + "_runtime", name + "_dependency_files", name + "_consumer"],
    )
