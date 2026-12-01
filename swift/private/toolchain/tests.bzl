"""Tests for the Swift toolchains."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/private:pins_data.bzl", "PINS")
load("@rules_swift//swift:providers.bzl", "SwiftToolchainInfo")
load("@rules_swift//swift/internal/extensions:standalone_toolchain.bzl", "get_download_url")
load("//core:toolchain.bzl", "hub_checks")
load("//core/private/testing:defs.bzl", "expect_equal", "expect_true", "starlark_test")
load(":extensions.bzl", "swift_hub", "swift_toolchain_build")
load(":repos.bzl", "SWIFT_LINUX_CPUS", "SWIFT_WINDOWS", "swift_libs_build", "swift_linux_stub_build", "swift_windows_stub_build")

def _link_flags(cc_info):
    return [
        flag
        for linker_input in cc_info.linking_context.linker_inputs.to_list()
        for flag in linker_input.user_link_flags
    ]

def _cross_runtime_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[SwiftToolchainInfo]
    target_runtime = ctx.attr.target_root + "/usr/lib/swift"
    exec_runtime = ctx.attr.exec_root + "/usr/lib/swift"
    for name in ("dynamic_runtime_cc_info", "static_runtime_cc_info"):
        flags = _link_flags(getattr(info, name))
        asserts.true(env, [flag for flag in flags if target_runtime in flag], name + " has no target runtime flag: " + str(flags))
        asserts.equals(env, [], [flag for flag in flags if exec_runtime in flag], name + " links the runtime of the exec cpu")
    asserts.equals(env, ctx.attr.exec_root + "/usr", info.root_dir)
    return analysistest.end(env)

_cross_runtime_test = analysistest.make(
    _cross_runtime_impl,
    attrs = {
        "exec_root": attr.string(mandatory = True, doc = "The root of the Swift archive the tools run from."),
        "target_root": attr.string(mandatory = True, doc = "The root of the Swift archive of the target cpu."),
    },
)

def swift_cross_runtime_test(name, exec_cpu, target_cpu, **kwargs):
    """Asserts a cross toolchain links the target runtime and runs exec tools."""
    _cross_runtime_test(
        name = name,
        size = "small",
        exec_root = Label("@dx_swift_linux_%s//:files" % exec_cpu).workspace_root,
        target_root = Label("@dx_swift_linux_%s//:files" % target_cpu).workspace_root,
        target_compatible_with = ["@platforms//os:linux", "@platforms//cpu:" + target_cpu],
        target_under_test = "@dx_swift_toolchain_impl//:swift_toolchain_%s_%s" % (exec_cpu, target_cpu),
        **kwargs
    )

def _tool_inputs_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [action for action in analysistest.target_actions(env) if action.mnemonic == "SwiftCompile"]
    asserts.true(env, len(actions) > 0, "no SwiftCompile action")
    for action in actions:
        inputs = [file.path for file in action.inputs.to_list()]
        for suffix in ctx.attr.expected:
            asserts.true(env, [path for path in inputs if path.endswith(ctx.attr.root + "/" + suffix)], "SwiftCompile does not take " + suffix + " as an input")
    return analysistest.end(env)

_tool_inputs_test = analysistest.make(
    _tool_inputs_impl,
    attrs = {
        "expected": attr.string_list(mandatory = True, doc = "Paths under the Swift archive root that every SwiftCompile action takes as inputs."),
        "root": attr.string(mandatory = True, doc = "The root of the Swift archive the tools run from."),
    },
)

def swift_tool_inputs_test(name, cpu, target_under_test, size = "small", **kwargs):
    """Asserts SwiftCompile takes the driver and tool libraries as inputs."""
    _tool_inputs_test(
        name = name,
        size = size,
        expected = [
            "usr/bin/swift-driver",
            "usr/bin/swift-frontend",
            "usr/lib/swift/host/compiler/lib_CompilerSwiftSyntax.so",
            "usr/lib/swift/linux/libswiftCore.so",
            "usr/lib/swift/linux/libuuid.so.1",
            "usr/lib/swift/linux/libsqlite3.so.0",
        ],
        root = Label("@dx_swift_linux_%s//:files" % cpu).workspace_root,
        target_compatible_with = ["@platforms//os:linux", "@platforms//cpu:" + cpu],
        target_under_test = target_under_test,
        **kwargs
    )

def _windows_stub_targets(cpu):
    return ["files", "runtime_dlls"] + ["usr/bin/{}.exe".format(tool) for tool in ["llvm-cov", "llvm-profdata", "swift-format", "swiftc"]] + [
        "usr/lib/clang/21/lib/{}/clang_rt.profile.lib".format(SWIFT_WINDOWS[cpu].triple),
    ]

def _windows_checks():
    pins = PINS["dx_swift_format"]["swift_windows"]
    checks = [
        expect_equal("windows cells", sorted(pins["cells"].keys()), sorted([windows.cell for windows in SWIFT_WINDOWS.values()])),
        expect_equal("windows distinct digests", len({cell["sha256"]: True for cell in pins["cells"].values()}), len(pins["cells"])),
    ]
    for cpu, windows in sorted(SWIFT_WINDOWS.items()):
        stub = swift_windows_stub_build(cpu)
        checks.extend([
            expect_equal(
                cpu + " pin is the installer rules_swift downloads",
                pins["cells"][windows.cell]["urls"],
                [get_download_url(pins["version"], windows.platform)],
            ),
            expect_equal(cpu + " stub missing targets", [target for target in _windows_stub_targets(cpu) if repr(target) not in stub], []),
        ])
    return checks

def swift_windows_repo_test(name, size):
    """Asserts rules_swift fetches the pinned Windows installer and the stub declares every target rules_dx consumes."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _windows_checks(),
    )

_STUB_FILEGROUPS = ["files", "swift_tool_inputs", "linux_dynamic_runtime", "linux_static_runtime"]

def _stub_paths(cpu):
    return [".swift-version"] + [
        "usr/bin/" + tool
        for tool in ["ld", "llvm-cov", "llvm-objdump", "llvm-profdata", "swift", "swift-autolink-extract", "swift-symbolgraph-extract", "swiftc"]
    ] + [
        "usr/lib/clang/21/lib/linux/libclang_rt.{}-{}.a".format(runtime, cpu)
        for runtime in ["asan", "asan_static", "fuzzer", "profile"]
    ]

def _linux_stub_checks():
    stub_libs = swift_libs_build(None)
    libs = swift_libs_build(Label("@dx_swift_sysroot_linux_x86_64//:files"))
    checks = [
        expect_true("libs stub has no sysroot repo", "sysroot_linux" not in stub_libs),
        expect_true("libs stub declares sysroot", "name = \"sysroot\"" in stub_libs),
        expect_true("libs declares sysroot", "name = \"sysroot\"" in libs),
        expect_true("libs sysroot points at the sysroot repo", "dx_swift_sysroot_linux_x86_64//:files" in libs),
    ]
    for cpu in SWIFT_LINUX_CPUS:
        stub = swift_linux_stub_build(cpu)
        checks.append(expect_true("stub {} has no sysroot repo".format(cpu), "sysroot_linux" not in stub))
        checks.append(expect_equal("stub {} missing paths".format(cpu), [p for p in _stub_paths(cpu) if repr(p) not in stub], []))
        checks.append(expect_equal("stub {} missing filegroups".format(cpu), [n for n in _STUB_FILEGROUPS if repr(n) not in stub], []))
    return checks

def swift_linux_repo_test(name, size):
    """Asserts the Linux repository declares every target the toolchain consumes."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = [expect_true("linux cpus", len(SWIFT_LINUX_CPUS) == 2)] + _linux_stub_checks(),
        file_checks = {
            "//swift/private/toolchain:repos.bzl": "\n".join([
                "name = \"files\",",
                "name = \"swift_tool_inputs\",",
                "name = \"linux_dynamic_runtime\",",
                "name = \"linux_static_runtime\",",
                "name = \"host_libs\",",
                "name = \"runtime_libs\",",
                "\"usr/bin/swift-driver\",",
                "\"usr/bin/swift-frontend\",",
                "\"libz.so.1\",",
            ]),
            "//swift/private/toolchain:toolchain.bzl": "\n".join([
                "//:swift_tool_inputs",
                "//:linux_dynamic_runtime",
                "//:linux_static_runtime",
                "//:host_libs",
                "//:sysroot",
            ]),
        },
    )

_HUB_ORDER = [
    "toolchain_aarch64_aarch64",
    "toolchain_aarch64_x86_64",
    "toolchain_windows_aarch64",
    "toolchain_windows_x86_64",
    "toolchain_x86_64_aarch64",
    "toolchain_x86_64_x86_64",
]

def _hub_checks():
    hub = swift_hub()
    toolchains = swift_toolchain_build()
    names = [line.split("\"")[1] for line in hub.splitlines() if line.startswith("    name = ")]
    declared = [line.split("\"")[1] for line in toolchains.splitlines() if line.startswith("    name = ")]
    return hub_checks(hub, "@rules_swift//toolchains:toolchain_type", len(_HUB_ORDER)) + [
        expect_equal("hub toolchain order", names, _HUB_ORDER),
        expect_true("hub names the generated linux toolchains", all([
            "@dx_swift_toolchain_impl//:swift_" + name + "\"" in hub
            for name in _HUB_ORDER
            if not name.startswith("toolchain_windows_")
        ])),
        expect_true("hub names rules_swift's windows toolchains", all([
            "@dx_swift_windows_" + cpu + "//:swift_toolchain_exec\"" in hub
            for cpu in SWIFT_WINDOWS
        ])),
        expect_equal(
            "toolchain repository declares every linux hub toolchain",
            sorted(declared),
            sorted(["swift_" + name for name in _HUB_ORDER if not name.startswith("toolchain_windows_")]),
        ),
    ]

def swift_toolchain_hub_test(name, size):
    """Asserts the hub declares every toolchain in order."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _hub_checks(),
    )
