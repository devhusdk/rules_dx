"""Tests that consumers differing only in the runtime reset settings share one configured cc toolchain."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cc_toolchain", "use_cc_toolchain")
load("//config:runtime_reset.bzl", "RUNTIME_RESET_CARRIED", "RUNTIME_RESET_SETTINGS", "transition_settings")

ToolchainProbeInfo = provider(
    doc = "Make variables, generated file roots and tool repositories of the resolved cc toolchain.",
    fields = ["cc", "roots", "tools"],
)

def _toolchain_probe_impl(ctx):
    files = find_cc_toolchain(ctx).all_files.to_list()
    return [ToolchainProbeInfo(
        cc = ctx.var.get("CC"),
        roots = sorted({
            file.root.path: None
            for file in files
            if not file.is_source
        }.keys()),
        tools = sorted({
            file.owner.repo_name.rpartition("+")[2]: None
            for file in files
            if "llvm-toolchain-minimal-" in file.owner.repo_name
        }.keys()),
    )]

toolchain_probe = rule(
    implementation = _toolchain_probe_impl,
    toolchains = use_cc_toolchain(),
)

def _build_settings(table):
    return {
        setting: value
        for setting, value in transition_settings(table).items()
        if not setting.startswith("//command_line_option:")
    }

_PLAIN = _build_settings(RUNTIME_RESET_SETTINGS)

_CARRIED = _build_settings(RUNTIME_RESET_CARRIED)

def _plain_impl(_settings, _attr):
    return _PLAIN

def _carried_impl(_settings, _attr):
    return _CARRIED

_plain_transition = transition(
    implementation = _plain_impl,
    inputs = [],
    outputs = _PLAIN.keys(),
)

_carried_transition = transition(
    implementation = _carried_impl,
    inputs = [],
    outputs = _CARRIED.keys(),
)

ToolchainRootsInfo = provider(
    doc = "The cc toolchain probe reached from two configurations.",
    fields = ["carried", "plain"],
)

def _toolchain_roots_impl(ctx):
    return [ToolchainRootsInfo(
        carried = ctx.attr.carried[0][ToolchainProbeInfo],
        plain = ctx.attr.plain[0][ToolchainProbeInfo],
    )]

toolchain_roots = rule(
    implementation = _toolchain_roots_impl,
    attrs = {
        "carried": attr.label(cfg = _carried_transition, providers = [ToolchainProbeInfo]),
        "plain": attr.label(cfg = _plain_transition, providers = [ToolchainProbeInfo]),
    },
)

def _toolchain_reset_test_impl(ctx):
    env = analysistest.begin(ctx)
    roots = analysistest.target_under_test(env)[ToolchainRootsInfo]
    asserts.true(env, roots.plain.cc)
    asserts.true(env, roots.plain.roots)
    asserts.equals(env, roots.plain.cc, roots.carried.cc)
    asserts.equals(env, roots.plain.roots, roots.carried.roots)
    return analysistest.end(env)

toolchain_reset_test = analysistest.make(_toolchain_reset_test_impl)

_EXEC_PLATFORMS = "//command_line_option:extra_execution_platforms"

_EXEC_CASES = [
    struct(
        cpu = "aarch64",
        exec_platforms = ["linux_x86_64", "linux_aarch64"],
        tools = "llvm-toolchain-minimal-linux-arm64",
    ),
    struct(
        cpu = "x86_64",
        exec_platforms = ["linux_aarch64", "linux_x86_64"],
        tools = "llvm-toolchain-minimal-linux-amd64",
    ),
]

def _exec_platforms_impl(_settings, attr):
    return {_EXEC_PLATFORMS: attr.exec_platforms}

_exec_platforms_transition = transition(
    implementation = _exec_platforms_impl,
    inputs = [],
    outputs = [_EXEC_PLATFORMS],
)

def _toolchain_exec_impl(ctx):
    return [ctx.attr.probe[0][ToolchainProbeInfo]]

_toolchain_exec = rule(
    implementation = _toolchain_exec_impl,
    attrs = {
        "exec_platforms": attr.string_list(mandatory = True),
        "probe": attr.label(cfg = _exec_platforms_transition, providers = [ToolchainProbeInfo]),
    },
)

def _toolchain_exec_test_impl(ctx):
    env = analysistest.begin(ctx)
    probe = analysistest.target_under_test(env)[ToolchainProbeInfo]
    asserts.equals(env, [ctx.attr.tools], probe.tools)
    return analysistest.end(env)

_toolchain_exec_test = analysistest.make(
    _toolchain_exec_test_impl,
    attrs = {"tools": attr.string(mandatory = True)},
)

def toolchain_reset_tests(name):
    """Declares the reset test and a test per execution platform that the reset cc toolchain carries the tools of that platform.

    Each exec probe can only run on the last of its execution platforms, so a toolchain
    that the reset moved to the first one would carry the wrong tools.

    Args:
        name: Name of the test suite.
    """
    toolchain_probe(name = name + "_probe", tags = ["manual"])
    toolchain_roots(
        name = name + "_roots",
        carried = ":%s_probe" % name,
        plain = ":%s_probe" % name,
        tags = ["manual"],
    )
    toolchain_reset_test(
        name = name + "_shared",
        size = "small",
        target_under_test = ":%s_roots" % name,
    )
    tests = [":%s_shared" % name]
    for case in _EXEC_CASES:
        probe = "%s_%s_probe" % (name, case.cpu)
        toolchain_probe(
            name = probe,
            exec_compatible_with = ["@platforms//cpu:" + case.cpu],
            tags = ["manual"],
        )
        _toolchain_exec(
            name = probe + "_exec",
            exec_platforms = [str(Label("@llvm//platforms:" + platform)) for platform in case.exec_platforms],
            probe = ":" + probe,
            tags = ["manual"],
        )
        _toolchain_exec_test(
            name = "%s_%s" % (name, case.cpu),
            size = "small",
            target_under_test = ":%s_exec" % probe,
            tools = case.tools,
        )
        tests.append(":%s_%s" % (name, case.cpu))
    native.test_suite(name = name, tests = tests)
