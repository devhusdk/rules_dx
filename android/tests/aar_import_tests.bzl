"""Tests that an AAR is processed once for all ABIs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("@rules_android//rules:rules.bzl", "aar_import")
load("//android/private/library:defs.bzl", "SDK_COMPATIBLE_WITH")
load("//android/private/packaging:repos.bzl", "ABI_PLATFORMS")
load("//core/testing:defs.bzl", "target_test")

visibility(["//android/tests/fixtures/android_library"])

_OUTPUT_PATHS = "//command_line_option:experimental_output_paths"

_PLATFORMS = "//command_line_option:platforms"

_per_abi_transition = transition(
    implementation = lambda _settings, _attr: {
        abi: {_OUTPUT_PATHS: "strip", _PLATFORMS: [platform]}
        for abi, platform in ABI_PLATFORMS.items()
    },
    inputs = [],
    outputs = [_OUTPUT_PATHS, _PLATFORMS],
)

_PerAbiInfo = provider(
    doc = "One target built for every ABI.",
    fields = {"targets": "The configured targets, one per ABI."},
)

def _per_abi_impl(ctx):
    targets = ctx.split_attr.target.values()
    return [
        DefaultInfo(files = depset(transitive = [target[DefaultInfo].files for target in targets])),
        _PerAbiInfo(targets = targets),
    ]

_per_abi = rule(
    implementation = _per_abi_impl,
    doc = "Builds target for every ABI with path mapping on.",
    attrs = {
        "target": attr.label(mandatory = True, cfg = _per_abi_transition, doc = "The target to build."),
        "_platforms": attr.label_list(default = [Label(platform) for platform in ABI_PLATFORMS.values()], providers = [platform_common.PlatformInfo]),
    },
)

def _commands(target):
    """Returns the arguments and environment of every command target runs, by mnemonic and first output."""
    return {
        (action.mnemonic, action.outputs.to_list()[0].short_path): (action.argv, action.env)
        for action in target.actions
        if action.argv
    }

def _shared_actions_impl(env, subject):
    """Fails unless the ABIs differ only in the native library filter and in the jar stamp of rules_java, which is not path mapped."""
    commands = [_commands(target) for target in subject[_PerAbiInfo].targets]
    asserts.true(env, len(commands) > 1, "want an import per ABI")
    for other in commands[1:]:
        asserts.equals(env, sorted(commands[0]), sorted(other), "the ABIs run other actions")
        differing = {key[0]: None for key, command in commands[0].items() if other.get(key) != command}
        asserts.equals(env, ["AarNativeLibsFilter", "JavaIjar"], sorted(differing), "actions that run once per ABI")

_shared_actions_test = target_test(_shared_actions_impl)

def aar_import_tests(name, aar, package, size = "small"):
    """Fails when importing aar runs an action once per ABI although its output does not depend on the ABI, or when the import does not build for every ABI."""
    aar_import(name = name, testonly = True, aar = aar, package = package, target_compatible_with = SDK_COMPATIBLE_WITH)
    _per_abi(name = name + "_per_abi", testonly = True, target = name, target_compatible_with = SDK_COMPATIBLE_WITH)
    _shared_actions_test(name = name + "_shared_actions_test", size = size, target_under_test = name + "_per_abi", target_compatible_with = SDK_COMPATIBLE_WITH)
    build_test(name = name + "_build", size = size, targets = [name + "_per_abi"], target_compatible_with = SDK_COMPATIBLE_WITH)
