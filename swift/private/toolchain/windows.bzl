"""The BUILD file that stands in for rules_swift's Windows toolchain repository on non-Windows hosts."""

visibility("private")

SWIFT_WINDOWS = {
    "aarch64": struct(cell = "windows_arm64", platform = "windows10-arm64", triple = "aarch64-unknown-windows-msvc"),
    "x86_64": struct(cell = "windows_x86_64", platform = "windows10", triple = "x86_64-unknown-windows-msvc"),
}

_SWIFT_WINDOWS_STUB_TOOLS = [
    "llvm-cov",
    "llvm-profdata",
    "swift",
    "swift-format",
    "swift-symbolgraph-extract",
    "swiftc",
]

_SWIFT_WINDOWS_STUB_BUILD = """load("{swift_toolchain_bzl}", "swift_toolchain")
load("{swift_tools_bzl}", "swift_tools")

package(default_visibility = ["//visibility:public"])

exports_files({files})

filegroup(
    name = "files",
    srcs = {files},
)

filegroup(
    name = "runtime_dlls",
    srcs = ["Runtimes/usr/bin/swiftCore.dll"],
)

swift_tools(
    name = "tools",
    additional_inputs = {files},
    swift_autolink_extract = "usr/bin/swiftc.exe",
    swift_driver = "usr/bin/swiftc.exe",
    swift_symbolgraph_extract = "usr/bin/swift-symbolgraph-extract.exe",
)

swift_toolchain(
    name = "swift_toolchain_exec",
    arch = "{cpu}",
    env = {{
        "PATH": "external/{repo}/Runtimes/usr/bin",
        "Path": "external/{repo}/Runtimes/usr/bin",
    }},
    os = "windows",
    parsed_version = "{version}",
    sdkroot = "external/{repo}/Platforms/Windows.platform/Developer/SDKs/Windows.sdk",
    swift_testing_version = "{version}",
    swift_tools = ":tools",
    tool_executable_suffix = ".exe",
    version_file = ".swift-version",
    xctest_version = "{version}",
)
"""

def swift_windows_stub_build(cpu, version):
    """Returns the BUILD file that stands in for rules_swift's Windows toolchain repository on any other host."""
    files = [".swift-version"] + ["usr/bin/{}.exe".format(tool) for tool in _SWIFT_WINDOWS_STUB_TOOLS] + [
        "usr/lib/clang/21/lib/{}/clang_rt.profile.lib".format(SWIFT_WINDOWS[cpu].triple),
        "Platforms/Windows.platform/Developer/SDKs/Windows.sdk/SDKSettings.json",
        "Runtimes/usr/bin/swiftCore.dll",
    ]
    return _SWIFT_WINDOWS_STUB_BUILD.format(
        cpu = cpu,
        files = repr(files),
        repo = "dx_swift_windows_" + cpu,
        swift_toolchain_bzl = Label("@rules_swift//swift/toolchains:swift_toolchain.bzl"),
        swift_tools_bzl = Label("@rules_swift//swift/toolchains:swift_tools.bzl"),
        version = version,
    )
