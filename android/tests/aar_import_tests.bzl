"""Tests that the actions importing an AAR run the same command on the same inputs for all ABIs, and that resources compile with path mapping on."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("@rules_android//rules:rules.bzl", "aar_import")
load("//android/private/library:sdk_api.bzl", "SDK_HOST_COMPATIBLE_WITH")
load("//android/private/packaging:repos.bzl", "ABI_PLATFORMS")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_key.bzl", "except_on")
load("//core/testing:defs.bzl", "target_test")
load("//python:defs.bzl", "python_test")

visibility(["//android/tests/fixtures/android_library"])

_PLATFORMS = "//command_line_option:platforms"

_NATIVE_LIBS_ACTION = "AarNativeLibsFilter"

_per_abi_transition = transition(
    implementation = lambda _settings, _attr: {
        abi: {_PLATFORMS: [platform]}
        for abi, platform in ABI_PLATFORMS.items()
    },
    inputs = [],
    outputs = [_PLATFORMS],
)

_PerAbiInfo = provider(
    doc = "One target built for every ABI.",
    fields = {"targets": "The configured targets, by ABI."},
)

def _per_abi_impl(ctx):
    targets = ctx.split_attr.target
    return [
        DefaultInfo(files = depset(transitive = [target[DefaultInfo].files for target in targets.values()])),
        _PerAbiInfo(targets = targets),
    ]

_per_abi = rule(
    implementation = _per_abi_impl,
    doc = "Builds target for every ABI.",
    attrs = {
        "target": attr.label(mandatory = True, cfg = _per_abi_transition, doc = "The target to build."),
        "_platforms": attr.label_list(default = [Label(platform) for platform in ABI_PLATFORMS.values()], providers = [platform_common.PlatformInfo]),
    },
)

def _aar_impl(ctx):
    aar = ctx.actions.declare_file(ctx.label.name + ".aar")
    files = {path: target[DefaultInfo].files.to_list()[0] for target, path in ctx.attr.entries.items()}
    for abi in ABI_PLATFORMS:
        library = ctx.actions.declare_file("%s/%s.so" % (ctx.label.name, abi))
        ctx.actions.write(library, abi)
        files["jni/%s/libbanner.so" % abi] = library
    args = ctx.actions.args()
    args.add("c").add(aar)
    for path, file in files.items():
        args.add(file, format = path + "=%s")
    ctx.actions.run(
        executable = ctx.executable._zipper,
        arguments = [args],
        inputs = files.values(),
        outputs = [aar],
        mnemonic = "PackAar",
    )
    return [DefaultInfo(files = depset([aar]))]

_aar = rule(
    implementation = _aar_impl,
    doc = "Packs an AAR with a native library for every ABI, whose content is the name of the ABI.",
    attrs = {
        "entries": attr.label_keyed_string_dict(mandatory = True, allow_files = True, cfg = no_coverage_transition, doc = "The files of the AAR and their paths in it, built without coverage as those of a published AAR are."),
        "_zipper": attr.label(default = Label("@bazel_tools//tools/zip:zipper"), executable = True, cfg = "exec"),
    },
)

def _commands(target):
    """Returns the arguments, environment and input names of every command target runs, by mnemonic and first output."""
    return {
        (action.mnemonic, action.outputs.to_list()[0].short_path): (action.argv, action.env, sorted([f.short_path for f in action.inputs.to_list()]))
        for action in target.actions
        if action.argv
    }

def _shared_actions_impl(env, subject):
    """Fails unless the ABIs differ only in the native library filter."""
    commands = [_commands(target) for target in subject[_PerAbiInfo].targets.values()]
    asserts.true(env, len(commands) > 1, "want an import per ABI")
    for other in commands[1:]:
        asserts.equals(env, sorted(commands[0]), sorted(other), "the ABIs run other actions")
        differing = {key[0]: None for key, command in commands[0].items() if other.get(key) != command}
        asserts.equals(env, [_NATIVE_LIBS_ACTION], sorted(differing), "actions that run once per ABI")

_shared_actions_test = target_test(_shared_actions_impl)

def _shared_inputs(target):
    """Returns the inputs of the actions of target that all ABIs should share, by path."""
    return {
        f.path: f
        for action in target.actions
        if action.argv and action.mnemonic != _NATIVE_LIBS_ACTION
        for f in action.inputs.to_list()
    }

def _native_libs(target):
    """Returns the archive of the native libraries target imports."""
    return [action.outputs.to_list()[0] for action in target.actions if action.mnemonic == _NATIVE_LIBS_ACTION][0]

def _link(ctx, path, target_file):
    """Links target_file at path, so the files of all ABIs fit in one runfiles tree."""
    declare = ctx.actions.declare_directory if target_file.is_directory else ctx.actions.declare_file
    link = declare("%s/%s" % (ctx.label.name, path))
    ctx.actions.symlink(output = link, target_file = target_file)
    return link

def _per_abi_files_impl(ctx):
    targets = ctx.attr.imports[_PerAbiInfo].targets
    inputs = {abi: _shared_inputs(target) for abi, target in targets.items()}
    links = []
    manifest = {"inputs": {}, "native_libs": {}}
    for abi, target in targets.items():
        own = [f for path, f in inputs[abi].items() if not all([path in paths for paths in inputs.values()])]
        input_links = {f.short_path: _link(ctx, "%s/%d" % (abi, index), f) for index, f in enumerate(own)}
        native_libs = _link(ctx, abi + "/native_libs.zip", _native_libs(target))
        links += input_links.values() + [native_libs]
        manifest["inputs"][abi] = {name: link.short_path for name, link in input_links.items()}
        manifest["native_libs"][abi] = native_libs.short_path
    manifest_file = ctx.actions.declare_file(ctx.label.name + "/manifest.json")
    ctx.actions.write(manifest_file, json.encode(manifest))
    return [OutputGroupInfo(links = depset(links), manifest = depset([manifest_file]))]

_per_abi_files = rule(
    implementation = _per_abi_files_impl,
    doc = "Links, for every ABI, the native libraries and the inputs of the shared actions that the ABI builds itself, and lists the links in a manifest.",
    attrs = {"imports": attr.label(mandatory = True, providers = [_PerAbiInfo], doc = "The import of an AAR for every ABI.")},
)

def aar_import_tests(name, entries, package, size = "small"):
    """Fails when an action that imports an AAR of entries runs another command or reads other bytes per ABI although its output does not depend on the ABI, when an ABI gets the native library of another, or when the import does not build for every ABI."""
    _aar(name = name + "_aar", testonly = True, entries = entries, target_compatible_with = SDK_HOST_COMPATIBLE_WITH)
    aar_import(name = name, testonly = True, aar = name + "_aar", package = package, target_compatible_with = SDK_HOST_COMPATIBLE_WITH)
    _per_abi(name = name + "_per_abi", testonly = True, target = name, target_compatible_with = SDK_HOST_COMPATIBLE_WITH)

    # Why: the preset sets --experimental_output_paths=strip on Linux and macOS only, so on Windows each ABI runs these actions on its own (#23334).
    _shared_actions_test(name = name + "_shared_actions_test", size = size, target_under_test = name + "_per_abi", target_compatible_with = SDK_HOST_COMPATIBLE_WITH + except_on(["@platforms//os:windows"]))
    _per_abi_files(name = name + "_per_abi_files", testonly = True, imports = name + "_per_abi", target_compatible_with = SDK_HOST_COMPATIBLE_WITH)
    for group in ["links", "manifest"]:
        native.filegroup(name = name + "_" + group, testonly = True, srcs = [name + "_per_abi_files"], output_group = group, target_compatible_with = SDK_HOST_COMPATIBLE_WITH)
    python_test(
        name = name + "_shared_inputs_test",
        size = size,
        srcs = ["test_aar_import.py"],
        data = [name + "_links", name + "_manifest"],
        dep_group = "dx-python-tools-test",
        env = {"MANIFEST": "$(rootpath %s_manifest)" % name},
        # Why: Windows keeps the configuration in output paths, so the ABIs share no action there.
        args = select({"@platforms//os:windows": ["-k", "own_native_library"], "//conditions:default": []}),
        target_compatible_with = SDK_HOST_COMPATIBLE_WITH,
        deps = ["@dx_quality_pypi//pytest"],
    )
    build_test(name = name + "_build", size = size, targets = [name + "_per_abi"], target_compatible_with = SDK_HOST_COMPATIBLE_WITH)

def _compiled_resources_impl(ctx):
    outputs = [action.outputs for action in ctx.attr.library.actions if action.mnemonic == "CompileAndroidResources"]
    if not outputs:
        fail("%s compiles no resources" % ctx.attr.library.label)
    return [DefaultInfo(files = depset(transitive = outputs))]

_compiled_resources = rule(
    implementation = _compiled_resources_impl,
    doc = "Builds only the compiled resources of an Android library.",
    attrs = {"library": attr.label(mandatory = True, doc = "The Android library.")},
)

def compiled_resources_test(name, library, size = "small"):
    """Fails when the resources of library do not compile with path mapping on."""
    _compiled_resources(name = name + "_resources", testonly = True, library = library, target_compatible_with = SDK_HOST_COMPATIBLE_WITH)
    _per_abi(name = name + "_per_abi", testonly = True, target = name + "_resources", target_compatible_with = SDK_HOST_COMPATIBLE_WITH)
    build_test(name = name, size = size, targets = [name + "_per_abi"], target_compatible_with = SDK_HOST_COMPATIBLE_WITH)
