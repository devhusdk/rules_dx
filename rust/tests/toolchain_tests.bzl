"""Identity tests pinning the authoritative toolchain binding."""

load("//core:platform_key.bzl", "platform_constraints")
load("//core/modules:versions.bzl", "RUSTFMT_VERSION", "RUST_VERSION")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//rust/private/toolchain:bindings.bzl", "CLIPPY_TOOLCHAIN_TYPE", "RUSTFMT_TOOLCHAIN_TYPE", "RUST_TOOLCHAIN_TYPE")

visibility("private")

_AT = "@"
_CLIPPY = "default_linux_x86_64_" + RUST_VERSION.replace(".", "_") + "_clippy_toolchain"
_RUSTC = "default_linux_x86_64_" + RUST_VERSION.replace(".", "_") + "_rust_toolchain"
_RUSTFMT = "rustfmt_linux_x86_64_" + RUSTFMT_VERSION.replace(".", "_")

EXPECTED_IDENTITY_OBSERVATIONS = """subject //rust/tests:identity_under_test
field clippy.owner=""" + _AT + """@rules_rs++toolchains+dx_rust_toolchains//rustc:""" + _CLIPPY + """
field clippy.path=external/rules_rs++toolchains+dx_rust_toolchains/rustc/""" + _CLIPPY + """/bin/clippy-driver
field rustc.owner=""" + _AT + """@rules_rs++toolchains+dx_rust_toolchains//rustc:""" + _RUSTC + """
field rustc.path=external/rules_rs++toolchains+dx_rust_toolchains/rustc/""" + _RUSTC + """/bin/rustc
field rustfmt.owner=""" + _AT + """@rules_rs++toolchains+""" + _RUSTFMT + """//:bin/rustfmt
field rustfmt.path=external/rules_rs++toolchains+""" + _RUSTFMT + """/bin/rustfmt"""

_LINUX_X86_64 = platform_constraints("linux_x86_64")

def toolchain_identity_tests(name, size = "small"):
    starlark_test(
        name = name + "_binding",
        size = size,
        mode = "load",
        checks = [
            expect_equal(
                "rustc binds to the main Rust toolchain type",
                RUST_TOOLCHAIN_TYPE,
                "@rules_rust//rust:toolchain_type",
            ),
            expect_equal(
                "clippy binds to the registered clippy toolchain type",
                CLIPPY_TOOLCHAIN_TYPE,
                "@rules_rust//rust/clippy:toolchain_type",
            ),
            expect_equal(
                "rustfmt binds to the registered rustfmt toolchain type",
                RUSTFMT_TOOLCHAIN_TYPE,
                "@rules_rust//rust/rustfmt:toolchain_type",
            ),
        ],
    )
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = ["//rust/tests:identity_under_test"],
        expected_observations = EXPECTED_IDENTITY_OBSERVATIONS,
        target_compatible_with = _LINUX_X86_64,
    )
