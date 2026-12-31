"""Tests for the Swift toolchains."""

load("@bazel_linux_packages//apt/private:deb_download.bzl", "deb_download")
load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@dx_pins_data//:pins_data.bzl", "PINS")
load("@rules_swift//swift:providers.bzl", "SwiftToolchainInfo")
load("@rules_swift//swift/internal/extensions:standalone_toolchain.bzl", "get_download_url")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_actions_test")
load("//core:platform_key.bzl", "arch_name")
load("//core/testing:defs.bzl", "expect_equal", "expect_true", "load_tests", "starlark_test")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")
load(":archives.bzl", "SWIFT_HOST_LIBS", "SWIFT_LINUX_CPUS", "swift_linux_impl", "swift_linux_unused")
load(":extensions.bzl", "swift_toolchain_build")
load(":repos.bzl", "swift_libs_build", "swift_linux_stub_build", "swift_linux_stub_filegroups", "swift_toolchain_pair")
load(":windows.bzl", "SWIFT_WINDOWS", "swift_windows_stub_build")

visibility(["//swift/tests", "//swift/tests/fixtures/cross"])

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
    """Asserts a cross toolchain links the target runtime and runs exec tools, under --//config:cross_tests only."""
    exec_cell, target_cell = ["linux_" + arch_name(cpu) for cpu in (exec_cpu, target_cpu)]
    _cross_runtime_test(
        name = name,
        size = "small",
        exec_root = Label("@dx_swift_linux_%s//:files" % exec_cpu).repo_root,
        target_root = Label("@dx_swift_linux_%s//:files" % target_cpu).repo_root,
        # Why: a cross toolchain exists for the Linux archives only.
        target_compatible_with = ["@platforms//os:linux", "@platforms//cpu:" + target_cpu] + cross_tests_compatible_with(runner = target_cell),
        target_under_test = "@dx_swift_toolchain_impl//:swift_toolchain_" + swift_toolchain_pair(exec_cell, target_cell),
        **kwargs,
    )

def _linux_runtime_check(env, actions):
    cpu = env.ctx.attr.cpu
    root = Label("@dx_swift_linux_%s//:files" % cpu).repo_root + "/usr/"
    link_libs = Label("@dx_swift_libs_linux_%s//:host_libs" % cpu).repo_root + "/link_libs"
    compiles = [action for action in actions if action.mnemonic == "SwiftCompile"]
    links = [action for action in actions if action.mnemonic == "CppLink"]
    asserts.true(env, compiles and links, "no SwiftCompile or no CppLink action")
    for action in compiles:
        asserts.true(env, "-Xwrapped-swift=-resource-dir=" + root + "lib/swift" in action.argv, "SwiftCompile does not name the resource directory of the runtime")
    for action in links:
        inputs = [file.path for file in action.inputs.to_list()]
        asserts.equals(env, [], [flag for flag in ["-L" + link_libs, "-lgcc_eh"] if flag not in action.argv], "flags the link lacks")
        asserts.equals(env, [], [lib for lib in ["libcurl.so", "libgcc_eh.a", "libxml2.so", "libz.a"] if link_libs + "/" + lib not in inputs], "libraries the link does not read")
        archives = [arg.split("/")[-1] for arg in action.argv if arg.endswith(("/libstdc++.a", "/libc++.a"))]
        asserts.equals(env, "libstdc++.a", archives[0] if archives else None, "the first C++ standard library of the link")
        asserts.equals(env, [], [path for path in inputs if path.startswith(root + "bin/")], "Swift tools the link reads")

_CPU_ATTRS = {"cpu": attr.string(mandatory = True, doc = "The cpu of the Swift archive the binary links.")}

_linux_dynamic_runtime_test = platform_actions_test(_linux_runtime_check, attrs = _CPU_ATTRS)

_linux_static_runtime_test = platform_actions_test(
    _linux_runtime_check,
    attrs = _CPU_ATTRS,
    config_settings = {"//command_line_option:features": ["swift.static_stdlib"]},
)

def swift_linux_runtime_tests(name, target_under_test):
    """Asserts a Linux binary compiles against and links the runtime and libraries of its cpu, with the dynamic and the static runtime."""
    tests = []
    for runtime, runtime_test in {"dynamic": _linux_dynamic_runtime_test, "static": _linux_static_runtime_test}.items():
        for cpu in SWIFT_LINUX_CPUS.values():
            tests.append("%s_%s_%s" % (name, runtime, cpu))
            runtime_test(
                name = tests[-1],
                size = "small",
                cpu = cpu,
                # Why: expects the files of the Linux toolchain of this cpu, which only that host resolves.
                target_compatible_with = ["@platforms//os:linux", "@platforms//cpu:" + cpu],
                target_under_test = target_under_test,
            )
    native.test_suite(name = name, tests = tests)

def _tool_inputs_impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, "SwiftCompile")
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
        root = Label("@dx_swift_linux_%s//:files" % cpu).repo_root,
        # Why: expects the files of the Linux toolchain of this cpu, which only that host resolves.
        target_compatible_with = ["@platforms//os:linux", "@platforms//cpu:" + cpu],
        target_under_test = target_under_test,
        **kwargs,
    )

_AARCH64_ROOT = Label("@dx_swift_linux_aarch64//:files").repo_root
_X86_64_ROOT = Label("@dx_swift_linux_x86_64//:files").repo_root

def _target_inputs_check(env, actions):
    for mnemonic in ["SwiftCompile", "CppLink"]:
        found = [action for action in actions if action.mnemonic == mnemonic]
        asserts.true(env, len(found) > 0, "no %s action" % mnemonic)
        for action in found:
            inputs = [file.path for file in action.inputs.to_list()]
            asserts.equals(env, [], [path for path in inputs if path.startswith(_AARCH64_ROOT + "/usr/bin/")], mnemonic + " takes a tool of the aarch64 archive")
            asserts.true(env, [path for path in inputs if path.startswith(_AARCH64_ROOT + "/usr/lib/swift/linux/")], mnemonic + " takes nothing of the aarch64 runtime")
            if mnemonic == "CppLink":
                asserts.equals(env, [], [path for path in inputs if path.startswith(_X86_64_ROOT + "/")], "CppLink takes files of the x86_64 archive")

_target_inputs_test = platform_actions_test(
    _target_inputs_check,
    config_settings = {"//command_line_option:platforms": [str(Label("//tools/platforms:linux_arm64"))]},
)

def swift_target_inputs_test(name, target_under_test, **kwargs):
    """Asserts an x86_64 build of a binary for linux_arm64 reads the aarch64 archive's runtime and none of its tools, under --//config:cross_tests only."""
    _target_inputs_test(
        name = name,
        size = "small",
        # Why: expects the files of the Linux toolchain of this cpu, which only that host resolves.
        target_compatible_with = ["@platforms//os:linux", "@platforms//cpu:x86_64"] + cross_tests_compatible_with(),
        target_under_test = target_under_test,
        **kwargs,
    )

def _windows_stub_targets(cpu):
    return ["files", "runtime_dlls", "swift_toolchain_exec"] + ["usr/bin/{}.exe".format(tool) for tool in ["llvm-cov", "llvm-profdata", "swift-format", "swiftc"]] + [
        "usr/lib/clang/21/lib/{}/clang_rt.profile.lib".format(SWIFT_WINDOWS[cpu].triple),
    ]

def _windows_checks():
    pins = PINS["dx_swift_format"]["swift_windows"]
    checks = [
        expect_equal("windows cells", sorted(pins["cells"].keys()), sorted([windows.cell for windows in SWIFT_WINDOWS.values()])),
        expect_equal("windows distinct digests", len({cell["sha256"]: True for cell in pins["cells"].values()}), len(pins["cells"])),
    ]
    for cpu, windows in sorted(SWIFT_WINDOWS.items()):
        stub = swift_windows_stub_build(cpu, pins["version"])
        checks.extend([
            expect_equal(
                cpu + " pin is the installer rules_swift downloads",
                pins["cells"][windows.cell]["urls"],
                [get_download_url(pins["version"], windows.platform)],
            ),
            expect_equal(cpu + " stub missing targets", [target for target in _windows_stub_targets(cpu) if repr(target) not in stub], []),
        ])
    return checks

swift_windows_repo_test = load_tests(_windows_checks)

def _macos_checks():
    pins = PINS["dx_swift_format"]["swift_macos"]
    return [
        expect_equal("macos pin is the package rules_swift downloads", {cell: pin["urls"] for cell, pin in pins["cells"].items()}, {cell: [get_download_url(pins["version"], "xcode")] for cell in ["macos_arm64"]}),
    ]

swift_macos_repo_test = load_tests(_macos_checks)

def _linux_fetch_fake(target_only, events):
    def path(target):
        if type(target) == "Label":
            events.append("look up " + target.name)
            return struct(dirname = struct(get_child = lambda child: struct(get_child = lambda lib: child + "/" + lib)))
        return struct(exists = False, readdir = lambda: [])

    def copy(src, _dest, watch_src = "auto"):
        events.append(("copy " if watch_src == "no" else "copy and watch ") + src)

    def ignore(*_args, **_kwargs):
        return None

    return struct(
        attr = struct(cell = "linux_x86_64", libs = Label("//swift/private/toolchain:BUILD.bazel"), sha256 = "abc", target_only = target_only, urls = ["https://a.test/swift.tar.gz"], version = "1.0"),
        copy = copy,
        delete = ignore,
        download_and_extract = lambda **_kwargs: events.append("extract"),
        file = ignore,
        name = "fake",
        path = path,
        repo_metadata = ignore,
        symlink = ignore,
        watch = lambda path: events.append("watch " + path),
    )

def _linux_fetch_checks():
    full = []
    swift_linux_impl(_linux_fetch_fake(False, full))
    target_only = []
    swift_linux_impl(_linux_fetch_fake(True, target_only))
    return [
        expect_equal(
            "the Linux toolchain finds and watches every host library before it extracts",
            full,
            ["look up BUILD.bazel"] + ["watch host_libs/" + lib for lib in SWIFT_HOST_LIBS] + ["extract"] + ["copy host_libs/" + lib for lib in SWIFT_HOST_LIBS],
        ),
        expect_equal("the target-only Linux toolchain reads no host library, so a new one does not fetch it again", target_only, ["extract"]),
    ]

_STUB_FILEGROUPS = ["files", "swift_target_inputs", "swift_tool_inputs", "linux_dynamic_runtime", "linux_static_runtime"]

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
        expect_equal("the Linux toolchain drops LLDB, the editor servers, the WebAssembly runtime, the Apple baselines and the embedded library of other systems", swift_linux_unused([
            "usr/bin/clang-21",
            "usr/bin/lld",
            "usr/bin/lldb",
            "usr/bin/lldb-server",
            "usr/bin/sourcekit-lsp",
            "usr/bin/swift-package",
            "usr/bin/wasmkit",
            "usr/lib/libIndexStore.so",
            "usr/lib/libclang.so.21.0",
            "usr/lib/liblldb.so.21.0",
            "usr/lib/swift/FrameworkABIBaseline",
            "usr/lib/swift/embedded/Swift.swiftmodule",
            "usr/lib/swift/embedded/Swift.swiftmodule/aarch64-unknown-linux-gnu.swiftmodule",
            "usr/lib/swift/embedded/Swift.swiftmodule/arm64-apple-ios.swiftmodule",
            "usr/lib/swift/embedded/Swift.swiftmodule/armv8.1m.main-none-none-eabi.swiftmodule",
            "usr/lib/swift/embedded/Swift.swiftmodule/x86_64-unknown-linux-gnu.swiftmodule",
            "usr/lib/swift/embedded/libcxxshim.h",
            "usr/lib/swift/embedded/wasm32-unknown-none-wasm",
            "usr/lib/swift/embedded/x86_64-unknown-linux-gnu",
        ]), [
            "usr/bin/lldb",
            "usr/bin/lldb-server",
            "usr/bin/sourcekit-lsp",
            "usr/bin/wasmkit",
            "usr/lib/liblldb.so.21.0",
            "usr/lib/swift/FrameworkABIBaseline",
            "usr/lib/swift/embedded/Swift.swiftmodule/arm64-apple-ios.swiftmodule",
            "usr/lib/swift/embedded/Swift.swiftmodule/armv8.1m.main-none-none-eabi.swiftmodule",
            "usr/lib/swift/embedded/wasm32-unknown-none-wasm",
        ]),
    ]
    for cpu in SWIFT_LINUX_CPUS.values():
        stub = swift_linux_stub_build(cpu)
        checks.append(expect_true("stub {} has no sysroot repo".format(cpu), "sysroot_linux" not in stub))
        checks.append(expect_equal("stub {} missing paths".format(cpu), [p for p in _stub_paths(cpu) if repr(p) not in stub], []))
        checks.append(expect_equal("stub {} dynamic runtime has non-library files".format(cpu), [p for p in swift_linux_stub_filegroups(cpu)["linux_dynamic_runtime"] if ".so" not in p.split("/")[-1]], []))
        checks.append(expect_equal("stub {} missing filegroups".format(cpu), [n for n in _STUB_FILEGROUPS if repr(n) not in stub], []))
    return checks

def _sysroot_packages_checks():
    """Asserts the sysroot reads its lock without the package lists and keeps no archive it has installed."""
    stored = {}
    installed = []
    source = {"architectures": ["amd64"], "components": ["main"], "suites": ["jammy"], "uri": "https://a.test/ubuntu"}
    lock = {
        "version": 2,
        "input_data": {"architectures": ["amd64"], "packages": ["libc6-dev"], "sources": [source]},
        "packages": [
            {"name": "libc6-dev", "version": "1", "arch": "amd64", "sha256": "abc", "url": "https://a.test/libc6-dev.deb", "dependencies": []},
        ],
    }

    def read(path):
        if type(path) != "Label":
            fail("reads {} from a package list repository".format(path))
        return json.encode(lock)

    def download(_url, sha256, output, block):
        if sha256 != "abc" or block:
            fail("downloads without the checksum or one at a time")
        stored[output] = True
        return struct(wait = lambda: None)

    def extract(_archive, output):
        stored[output + "/data.tar.zst"] = True

    def delete(path):
        for name in stored.keys():
            if name == path or name.startswith(path + "/"):
                stored.pop(name)

    rctx = struct(
        attr = struct(
            apparent_name = "sysroot",
            architecture = "amd64",
            index = "sysroot_index",
            input_data = json.encode({"architectures": ["amd64"], "packages": ["libc6-dev"]}),
            lockfile = Label("//swift/private/toolchain:ubuntu22.04_amd64_sysroot.lock.json"),
            source_data = {"sysroot_repository": json.encode(source)},
            sources = ["sysroot_repository"],
        ),
        delete = delete,
        download = download,
        extract = extract,
        name = "sysroot",
        path = lambda path: struct(exists = type(path) == "Label" or path in stored),
        read = read,
        report_progress = lambda _message: None,
        watch = lambda _path: None,
    )
    lockf = deb_download.read_lock(rctx)
    deb_download.install_packages(rctx, lockf, lambda key, _path: installed.append(key))
    return [
        expect_equal("the sysroot installs the packages of its lock", len(installed), 1),
        expect_equal("the sysroot keeps no package archive", stored.keys(), []),
    ]

def swift_linux_repo_test(name, size):
    """Asserts the Linux repository declares every target the toolchain consumes."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = [expect_true("linux cpus", len(SWIFT_LINUX_CPUS) == 2)] + _linux_stub_checks() + _linux_fetch_checks() + _sysroot_packages_checks(),
        file_checks = {
            "//swift/private/toolchain:archives.bzl": "\n".join([
                "name = \"files\",",
                "name = \"swift_tool_inputs\",",
                "name = \"linux_dynamic_runtime\",",
                "name = \"linux_static_runtime\",",
                "\"libz.so.1\",",
            ]),
            "//swift/private/toolchain:repos.bzl": "\n".join([
                "name = \"host_libs\",",
                "name = \"runtime_libs\",",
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

_LINUX_TOOLCHAINS = ["swift_toolchain_" + pair for pair in [
    "linux_arm64",
    "linux_arm64_to_linux_x86_64",
    "linux_x86_64",
    "linux_x86_64_to_linux_arm64",
    "macos_arm64_to_linux_arm64",
    "macos_arm64_to_linux_x86_64",
]]

def swift_toolchain_repo_test(name, size):
    """Asserts the toolchain repository declares a toolchain for a Linux target on every host that builds for it."""
    toolchains = swift_toolchain_build()
    declared = [line.split("\"")[1] for line in toolchains.splitlines() if line.startswith("    name = ")]
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = [expect_equal("toolchain repository declares every linux toolchain", sorted(declared), _LINUX_TOOLCHAINS)],
    )
