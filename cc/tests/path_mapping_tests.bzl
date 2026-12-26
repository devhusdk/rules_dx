"""Tests that llvm runtime and consumer compiles are path mapped and match across two configurations, while links and archives stay unmapped, except the archives of clang-cl toolchains, whose members llvm-lib names by the path it is given."""

load("@bazel_skylib//lib:selects.bzl", "selects")
load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_cc//cc:action_names.bzl", "ACTION_NAMES")
load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_ATTRS", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//cc/private/toolchain:apple_platforms.bzl", "APPLE_PLATFORMS", "apple_constraints")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//core:platform_key.bzl", "except_on", "only_on")
load("//core/testing:defs.bzl", "target_test")
load("//python:defs.bzl", "python_test")

visibility("private")

_PATH_MAPPING = "supports-path-mapping"

_UNREAD_SETTING = str(Label(":path_mapping_unread"))

_WINDOWS_MSVC_ABI = str(Label("@llvm//constraints/windows/abi:msvc"))

_PLATFORMS = "//command_line_option:platforms"

_MIN_PARAM_FILE_SIZE = "//command_line_option:min_param_file_size"

_RUNTIME_LIBRARIES = [
    Label("@llvm-project//compiler-rt:builtins"),
    Label("@llvm-project//libcxx:libcxx"),
    Label("@llvm-project//libcxxabi:libcxxabi"),
    Label("@llvm-project//libunwind:libunwind"),
]

_CONSUMER_LIBRARIES = [
    Label(":mapped_consumer"),
]

_MAPPED_ACTIONS = [
    ACTION_NAMES.c_compile,
    ACTION_NAMES.cpp_compile,
    ACTION_NAMES.assemble,
    ACTION_NAMES.preprocess_assemble,
    ACTION_NAMES.objc_compile,
    ACTION_NAMES.objcpp_compile,
    ACTION_NAMES.clif_match,
]

_CONSUMER_MAPPED_ACTIONS = _MAPPED_ACTIONS + [
    ACTION_NAMES.cpp_header_parsing,
    ACTION_NAMES.cpp_module_compile,
    ACTION_NAMES.cpp_module_codegen,
]

_XCODE_MAPPED_ACTIONS = [action for action in _CONSUMER_MAPPED_ACTIONS if action not in [ACTION_NAMES.clif_match, ACTION_NAMES.cpp_module_codegen]]

_LINK_ACTIONS = [
    ACTION_NAMES.cpp_link_static_library,
    ACTION_NAMES.cpp_link_executable,
    ACTION_NAMES.cpp_link_dynamic_library,
    ACTION_NAMES.lto_backend,
    ACTION_NAMES.linkstamp_compile,
    ACTION_NAMES.validate_static_library,
]

_UNMAPPED_ACTIONS = _LINK_ACTIONS + [
    ACTION_NAMES.cpp_header_parsing,
    ACTION_NAMES.cpp_module_compile,
    ACTION_NAMES.cpp_module_codegen,
]

def _features(ctx):
    """Returns the feature configuration of the cc toolchain ctx resolves."""
    return cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = find_cc_toolchain(ctx),
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )

def _requirements(features):
    """Returns the execution requirements a feature configuration gives each action name it enables."""
    return {
        action: cc_common.get_execution_requirements(feature_configuration = features, action_name = action)
        for action in _CONSUMER_MAPPED_ACTIONS + _LINK_ACTIONS
        if cc_common.action_is_enabled(feature_configuration = features, action_name = action)
    }

_GNU_DRIVERS = ["clang", "clang++", "header-parser", "wrapped_clang", "wrapped_clang_pp"]

_CL_DRIVER = "clang-cl"

_CL_MAPPED_ACTIONS = [
    ACTION_NAMES.c_compile,
    ACTION_NAMES.cpp_compile,
    ACTION_NAMES.assemble,
    ACTION_NAMES.preprocess_assemble,
    ACTION_NAMES.cpp_header_parsing,
    ACTION_NAMES.cpp_link_static_library,
]

_SOURCE_EXTENSIONS = ["c", "cc", "cpp", "S", "s"]

_RuntimeCompilesInfo = provider(
    doc = "The runtime and consumer libraries under a target, each with the driver and objects of its compiles and the execution requirements of its toolchain.",
    fields = ["libraries"],
)

def _driver_name(path):
    """Returns the name of the compiler driver at path."""
    return path.rpartition("/")[2].removesuffix(".exe")

def _driver(action):
    """Returns the name of the compiler driver a compile action runs."""
    return _driver_name(action.argv[0])

def _source(action):
    """Returns the extension of the source file a compile action compiles."""
    sources = [f.extension for f in action.inputs.to_list() if f.extension in _SOURCE_EXTENSIONS and f.path in action.argv]
    return sources[0] if len(sources) == 1 else repr(sources)

def _runtime_compiles_impl(target, ctx):
    if target.label in _RUNTIME_LIBRARIES + _CONSUMER_LIBRARIES:
        compiles = {}
        for action in target.actions:
            if action.mnemonic == "CppCompile":
                outputs = action.outputs.to_list()
                dotd = [f for f in outputs if f.extension == "d"]
                module_maps = [f for f in action.inputs.to_list() if f.extension in ["cppmap", "modulemap"] and not f.is_source]
                compiles[outputs[0].short_path] = struct(action = action, dotd = dotd[0] if dotd else None, module_maps = module_maps)
        library = struct(
            label = target.label,
            consumer = target.label in _CONSUMER_LIBRARIES,
            drivers = sorted({_driver(compile.action): None for compile in compiles.values()}.keys()),
            compiles = compiles,
            requirements = _requirements(_features(ctx)),
        )
        return [_RuntimeCompilesInfo(libraries = [library])]
    libraries = []
    for name in dir(ctx.rule.attr):
        value = getattr(ctx.rule.attr, name)
        for dep in value if type(value) == "list" else [value]:
            if type(dep) == "Target" and _RuntimeCompilesInfo in dep:
                libraries += dep[_RuntimeCompilesInfo].libraries
    return [_RuntimeCompilesInfo(libraries = libraries)] if libraries else []

_runtime_compiles = aspect(
    implementation = _runtime_compiles_impl,
    doc = "Finds the compiles of the runtime and consumer libraries below a target.",
    attr_aspects = ["*"],
    attrs = CC_TOOLCHAIN_ATTRS,
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(mandatory = False),
)

def _unread_transition(value):
    """Returns a transition that sets a setting no runtime reads to value, the platform to the one the rule names, and the length from which commands use a param file to 0 if the rule asks for param files."""
    return transition(
        implementation = lambda settings, attr: {
            _UNREAD_SETTING: value,
            _PLATFORMS: [attr.platform] if attr.platform else settings[_PLATFORMS],
            _MIN_PARAM_FILE_SIZE: 0 if attr.param_files else settings[_MIN_PARAM_FILE_SIZE],
        },
        inputs = [_PLATFORMS, _MIN_PARAM_FILE_SIZE],
        outputs = [_UNREAD_SETTING, _PLATFORMS, _MIN_PARAM_FILE_SIZE],
    )

_RuntimePairInfo = provider(doc = "Runtime libraries in two configurations that differ only in a setting no runtime reads.", fields = ["first", "second"])

def _libraries(runtimes):
    """Returns the runtime libraries below runtimes."""
    return [library for runtime in runtimes for library in runtime[_RuntimeCompilesInfo].libraries]

def _expected_actions(library):
    """Returns the actions the toolchain of a library maps, and those it leaves unmapped."""
    if library.drivers == [_CL_DRIVER]:
        return _CL_MAPPED_ACTIONS, [action for action in _LINK_ACTIONS if action not in _CL_MAPPED_ACTIONS]
    if library.consumer:
        return _CONSUMER_MAPPED_ACTIONS, _LINK_ACTIONS
    return _MAPPED_ACTIONS, _UNMAPPED_ACTIONS

def _compiles(libraries):
    """Returns the compiles, by object, of the libraries."""
    compiles = {}
    for library in libraries:
        compiles |= library.compiles
    return compiles

def _link(ctx, which, path, target_file):
    """Links target_file at path under a directory named which, so both configurations fit in one runfiles tree."""
    link = ctx.actions.declare_file("%s/%s/%s" % (ctx.label.name, which, path.removeprefix("../")))
    ctx.actions.symlink(output = link, target_file = target_file)
    return link

def _dependency_files(ctx, which, libraries):
    """Links the dependency file and the generated module maps of each mapped compile under a directory named which, and lists the links in a manifest."""
    compiles = sorted(_compiles(libraries).items())
    links = [_link(ctx, which, output + ".d", compile.dotd) for output, compile in compiles if compile.dotd]
    module_maps = {module_map.short_path: module_map for _, compile in compiles for module_map in compile.module_maps}
    module_map_links = [_link(ctx, which, path, module_map) for path, module_map in sorted(module_maps.items())]
    manifest = ctx.actions.declare_file("%s/%s.json" % (ctx.label.name, which))
    ctx.actions.write(manifest, json.encode({
        "files": [link.short_path for link in links],
        "module_maps": [link.short_path for link in module_map_links],
        "reads_module_maps": any([library.drivers != [_CL_DRIVER] for library in libraries]),
    }))
    return manifest, depset(links + module_map_links + [manifest])

def _runtime_pair_impl(ctx):
    first = _libraries(ctx.attr.runtimes)
    second = _libraries(ctx.attr.moved_runtimes)
    first_manifest, first_files = _dependency_files(ctx, "first", first)
    second_manifest, second_files = _dependency_files(ctx, "second", second)
    return [
        _RuntimePairInfo(first = first, second = second),
        OutputGroupInfo(
            first = first_files,
            first_manifest = depset([first_manifest]),
            second = second_files,
            second_manifest = depset([second_manifest]),
        ),
    ]

_runtime_pair = rule(
    implementation = _runtime_pair_impl,
    doc = "Builds runtimes in two configurations whose runtime output directories differ.",
    attrs = {
        "moved_runtimes": attr.label_list(cfg = _unread_transition("moved"), aspects = [_runtime_compiles], doc = "The runtimes in the second configuration."),
        "param_files": attr.bool(doc = "Whether every command that supports a param file uses one."),
        "platform": attr.label(doc = "The platform of the runtimes, the target platform when not set."),
        "runtimes": attr.label_list(cfg = _unread_transition(""), aspects = [_runtime_compiles], doc = "The runtimes in the first configuration."),
    },
)

def _roots(compiles):
    """Returns the output roots of compiles."""
    return {compile.action.outputs.to_list()[0].root.path: None for compile in compiles.values()}

def _runtime_pair_test_impl(env, subject):
    pair = subject[_RuntimePairInfo]
    for libraries in [pair.first, pair.second]:
        asserts.equals(env, sorted([str(label) for label in _RUNTIME_LIBRARIES + _CONSUMER_LIBRARIES]), sorted([str(library.label) for library in libraries]), "a runtime or consumer library was not found below the targets")
        for library in libraries:
            asserts.true(env, library.compiles, "%s has no compile, so nothing below it can be checked" % library.label)
            asserts.true(env, library.drivers == [_CL_DRIVER] or all([driver in _GNU_DRIVERS for driver in library.drivers]), "%s compiles with a driver no toolchain tags: %s" % (library.label, library.drivers))
            if library.consumer:
                asserts.equals(env, library.drivers != [_CL_DRIVER], any([compile.module_maps for compile in library.compiles.values()]), "%s: clang reads module maps and clang-cl does not" % library.label)
            requirements = library.requirements
            mapped, unmapped = _expected_actions(library)
            for action in mapped:
                asserts.true(env, _PATH_MAPPING in requirements[action], "%s %s is not path mapped: %s" % (library.label, action, requirements[action]))
            for action in unmapped:
                asserts.false(env, _PATH_MAPPING in requirements.get(action, []), "%s %s is path mapped, but names some inputs or outputs by unmapped path" % (library.label, action))
    first, second = _compiles(pair.first), _compiles(pair.second)
    asserts.equals(env, sorted(first.keys()), sorted(second.keys()), "the runtimes compile other sources in the second configuration")
    kinds = {_source(compile.action): None for compile in first.values()}
    asserts.equals(env, ["S", "c", "cpp"], sorted([kind for kind in kinds if kind in ["S", "c", "cpp"]]), "the runtimes do not compile C, C++ and assembly: " + repr(kinds.keys()))
    first_roots, second_roots = _roots(first), _roots(second)
    asserts.equals(env, [], [root for root in first_roots if root in second_roots], "the two configurations share an output directory, so they cannot show a cache miss")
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

_RequirementsInfo = provider(
    doc = "The C++ compiler driver of the cc toolchain and its execution requirements by action name.",
    fields = ["driver", "requirements"],
)

def _consumer_requirements_impl(ctx):
    features = _features(ctx)
    compiler = cc_common.get_tool_for_action(feature_configuration = features, action_name = ACTION_NAMES.cpp_compile)
    return [_RequirementsInfo(driver = _driver_name(compiler), requirements = _requirements(features))]

_consumer_requirements = rule(
    implementation = _consumer_requirements_impl,
    doc = "Reports the execution requirements of the cc toolchain a consumer target resolves.",
    attrs = CC_TOOLCHAIN_ATTRS,
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(),
)

def _assert_consumer_links(env, toolchain):
    mapped = _CL_MAPPED_ACTIONS if toolchain.driver == _CL_DRIVER else []
    for action, requirements in toolchain.requirements.items():
        if action in _LINK_ACTIONS:
            asserts.equals(env, action in mapped, _PATH_MAPPING in requirements, "consumer %s of a %s toolchain: only a clang-cl archive is path mapped, but it has %s" % (action, toolchain.driver, requirements))

def _consumer_links_impl(env, target):
    _assert_consumer_links(env, target[_RequirementsInfo])

consumer_links_test = target_test(
    _consumer_links_impl,
    config_settings = {"//command_line_option:experimental_output_paths": "strip"},
)

def _msvc_consumer_links_impl(env, target):
    toolchain = target[_RequirementsInfo]
    asserts.equals(env, _CL_DRIVER, toolchain.driver, "a Windows MSVC target compiles with another driver")
    _assert_consumer_links(env, toolchain)

msvc_consumer_links_test = platform_target_test(
    _msvc_consumer_links_impl,
    config_settings = {
        "//command_line_option:experimental_output_paths": "strip",
        _PLATFORMS: str(Label("//tools/platforms:windows_x86_64")),
    },
)

def _consumer_compiles_mapped_impl(env, target):
    requirements = target[_RequirementsInfo].requirements
    for action in _XCODE_MAPPED_ACTIONS:
        asserts.true(env, _PATH_MAPPING in requirements.get(action, []), "consumer %s is not path mapped: %s" % (action, requirements.get(action)))

consumer_compiles_mapped_test = target_test(
    _consumer_compiles_mapped_impl,
    config_settings = {"//command_line_option:experimental_output_paths": "strip"},
)

def _xcode_compiles(name):
    """Declares a setting that matches where the hub resolves Xcode's toolchain before llvm, a macOS execution platform and an Apple target, and returns its name."""
    for arch in APPLE_PLATFORMS:
        native.config_setting(name = "%s_%s_target" % (name, arch), constraint_values = apple_constraints(arch))
    selects.config_setting_group(name = name + "_apple_target", match_any = ["%s_%s_target" % (name, arch) for arch in APPLE_PLATFORMS])
    selects.config_setting_group(name = name + "_xcode_compiles", match_all = [Label("//core/exec:macos"), name + "_apple_target"])
    return name + "_xcode_compiles"

def dependency_files_test(name, runtimes, size = "small", platform = None, param_files = False, target_compatible_with = [], compiles_compatible_with = [], **kwargs):
    """Fails when the compiles below runtimes, built for platform and with param files if param_files is set, name a configuration path or read other files or module maps in a second configuration. Where compiles_compatible_with does not hold, the compiles are analyzed but do not run."""
    _runtime_pair(name = name + "_pair", runtimes = runtimes, moved_runtimes = runtimes, platform = platform, param_files = param_files, testonly = True, target_compatible_with = target_compatible_with, **kwargs)
    for group in ["first", "first_manifest", "second", "second_manifest"]:
        native.filegroup(name = name + "_" + group, srcs = [name + "_pair"], output_group = group, testonly = True, target_compatible_with = target_compatible_with + compiles_compatible_with, **kwargs)
    python_test(
        name = name,
        size = size,
        srcs = ["path_mapping_test.py"],
        data = [name + "_first", name + "_first_manifest", name + "_second", name + "_second_manifest"],
        dep_group = "dx-python-tools-test",
        env = {
            "FIRST": "$(rootpath %s_first_manifest)" % name,
            "SECOND": "$(rootpath %s_second_manifest)" % name,
        },
        target_compatible_with = target_compatible_with + compiles_compatible_with,
        deps = ["@dx_quality_pypi//pytest"],
        **kwargs,
    )

def path_mapping_tests(name, runtimes, consumer, size = "small"):
    """Fails when the compiles below runtimes and consumer, or below consumer alone where Xcode's toolchain compiles, are not path mapped when they run or differ between two configurations, or a link, or an archive outside a clang-cl toolchain, is path mapped. clang-cl cannot compile the runtimes, so on Windows MSVC targets their compiles do not run."""
    xcode_compiles = _xcode_compiles(name)
    llvm_only, xcode_only = except_on([xcode_compiles]), only_on([xcode_compiles])
    dependency_files_test(name = name + "_dependency_files", runtimes = runtimes + [consumer], size = size, target_compatible_with = llvm_only, compiles_compatible_with = except_on([_WINDOWS_MSVC_ABI]))
    runtime_pair_test(name = name + "_runtime", target_under_test = name + "_dependency_files_pair", size = size, target_compatible_with = llvm_only)
    dependency_files_test(name = name + "_xcode_dependency_files", runtimes = [consumer], size = size, target_compatible_with = xcode_only)
    _consumer_requirements(name = name + "_toolchain", testonly = True)
    consumer_links_test(name = name + "_consumer", target_under_test = name + "_toolchain", size = size)
    msvc_consumer_links_test(name = name + "_msvc_consumer", target_under_test = name + "_toolchain", size = size)
    consumer_compiles_mapped_test(name = name + "_xcode_consumer", target_under_test = name + "_toolchain", size = size, target_compatible_with = xcode_only)
    native.test_suite(
        name = name,
        tests = [name + "_runtime", name + "_dependency_files", name + "_xcode_dependency_files", name + "_consumer", name + "_msvc_consumer", name + "_xcode_consumer"],
    )
