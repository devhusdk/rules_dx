"""Analysis tests for which Rust tools a build resolves."""

load("//core:platform_key.bzl", "platform_constraints")
load("//core/modules:versions.bzl", "RUSTFMT_VERSION", "RUST_VERSION")
load("//core/testing:defs.bzl", "starlark_test")

visibility("private")

_AT = "@"
_CLIPPY = "default_linux_x86_64_" + RUST_VERSION.replace(".", "_") + "_clippy_toolchain"
_RUSTC = "default_linux_x86_64_" + RUST_VERSION.replace(".", "_") + "_rust_toolchain"
_RUSTFMT = "rustfmt_linux_x86_64_" + RUSTFMT_VERSION.replace(".", "_")

EXPECTED_IDENTITY_OBSERVATIONS = """subject //rust/tests:identity_under_test
field clippy.owner=""" + _AT + """@+rust+default_rust_toolchains//rustc:""" + _CLIPPY + """
field clippy.path=external/+rust+default_rust_toolchains/rustc/""" + _CLIPPY + """/bin/clippy-driver
field rustc.owner=""" + _AT + """@+rust+default_rust_toolchains//rustc:""" + _RUSTC + """
field rustc.path=external/+rust+default_rust_toolchains/rustc/""" + _RUSTC + """/bin/rustc
field rustfmt.owner=""" + _AT + """@+rust+""" + _RUSTFMT + """//:bin/rustfmt
field rustfmt.path=external/+rust+""" + _RUSTFMT + """/bin/rustfmt"""

# Why: the expected observations are the x86_64 Linux tool paths.
_LINUX_X86_64 = platform_constraints("linux_x86_64")

def toolchain_identity_tests(name, size = "small"):
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = ["//rust/tests:identity_under_test"],
        expected_observations = EXPECTED_IDENTITY_OBSERVATIONS,
        target_compatible_with = _LINUX_X86_64,
    )
