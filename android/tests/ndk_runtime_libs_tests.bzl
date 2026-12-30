"""Analysis tests for the shared libraries the NDK tools load."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//android/private/library:sdk_api.bzl", "SDK_HOST_COMPATIBLE_WITH")
load("//android/private/sdk:ndk_repo.bzl", "NDK_RUNTIME_LIBS")
load("//android/private/sdk:repos.bzl", "NDK_PREBUILT", "NDK_TOOL_SUFFIX", "ndk_repositories")
load("//core:platform_analysistest.bzl", "platform_analysistest")

visibility(["//android/tests/fixtures/native_lib"])

_NDK_TOOLS = ["clang", "ld.lld", "llvm-ar", "llvm-strip"]

def _ndk_tool_host(path):
    for host, repo in sorted(ndk_repositories().items()):
        for tool in _NDK_TOOLS:
            if "+%s/" % repo in path and path.endswith("/" + NDK_PREBUILT[host] + "/bin/" + tool + NDK_TOOL_SUFFIX[host]):
                return host
    return None

def _ndk_runtime_libs_impl(ctx):
    env = analysistest.begin(ctx)
    runs = []
    for action in analysistest.target_actions(env):
        hosts = [_ndk_tool_host(f.path) for f in action.inputs.to_list()]
        hosts = [host for host in hosts if host != None]
        if hosts:
            runs.append((action, hosts[0]))
    asserts.true(env, len(runs) > 0, "no action stages an NDK tool")
    mnemonics = [action.mnemonic for action, _ in runs]
    for mnemonic in ctx.attr.mnemonics:
        asserts.true(env, mnemonic in mnemonics, "no %s action stages an NDK tool" % mnemonic)
    for action, host in runs:
        staged = [f.path for f in action.inputs.to_list()]
        for lib in NDK_RUNTIME_LIBS[host]:
            want = "/" + NDK_PREBUILT[host] + "/" + lib
            found = [path for path in staged if path.endswith(want)]
            asserts.true(env, len(found) > 0, "%s stages a %s NDK tool without %s" % (action.mnemonic, host, lib))
    return analysistest.end(env)

_ndk_runtime_libs_test = platform_analysistest(
    _ndk_runtime_libs_impl,
    attrs = {"mnemonics": attr.string_list(doc = "Action mnemonics that must run an NDK tool.")},
    config_settings = {
        "//command_line_option:platforms": [str(Label("//android:arm64-v8a"))],
    },
)

def ndk_stages_runtime_libs_test(name, target_under_test, mnemonics):
    """Asserts every action that stages an NDK tool also stages the libraries the tools load."""
    _ndk_runtime_libs_test(name = name, size = "small", target_under_test = target_under_test, mnemonics = mnemonics, target_compatible_with = SDK_HOST_COMPATIBLE_WITH)
