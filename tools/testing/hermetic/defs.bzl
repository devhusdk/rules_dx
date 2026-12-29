"""The compiler identities of the C++ fixtures and the nested Bazel test macro."""

load("//cc/private/toolchain:pins.bzl", "GCC_VERSION", "LLVM_CLANG_VERSION", "MSVC_CL_BUILD")
load("//rust:defs.bzl", "rust_test")
load("//tools/testing:nested_bazel.bzl", "NESTED_BAZEL_DATA", "NESTED_BAZEL_ENV", "NESTED_BAZEL_NETWORK_TAGS", "nested_bazel_size", "nested_bazel_timeout")

visibility(["//core/quality/artifacts/acquire_test", "//core/quality/workspace_repo_test", "//patches", "//patches/llvm/tests", "//tools/bazelrc", "//tools/ci", "//tools/prebuilt", "//tools/testing", "//tools/testing/consumer"])

COMPILER_PRODUCERS = {
    "gcc": "GCC: (GNU) " + GCC_VERSION,
    "llvm": "clang version " + LLVM_CLANG_VERSION,
    "msvc": "msvc 261." + MSVC_CL_BUILD,
}

MSVC_C_PRODUCER = "msvc 260." + MSVC_CL_BUILD

_HOST_TRUST_ENV = ["NODE_EXTRA_CA_CERTS", "SSL_CERT_FILE"]

def nested_bazel_test(name, *, data = None, env = None, env_inherit = None, size = None, tags = None, target_compatible_with = None, timeout = None, **kwargs):
    """Declares a rust_test that runs a nested Bazel with the shared tags and env; the nested Bazel reaches the network."""
    size = nested_bazel_size(name, size)
    rust_test(
        name = name,
        size = size,
        timeout = nested_bazel_timeout(size, timeout),
        data = (data or []) + NESTED_BAZEL_DATA,
        env = {"RUST_TEST_THREADS": "1"} | NESTED_BAZEL_ENV | (env or {}),
        env_inherit = _HOST_TRUST_ENV + (env_inherit or []),
        tags = NESTED_BAZEL_NETWORK_TAGS + (tags or []),
        target_compatible_with = target_compatible_with or [],
        **kwargs,
    )
