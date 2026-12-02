"""Tags and platform constraints for tests that run a nested Bazel server."""

load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")

NESTED_BAZEL_TAGS = [
    "no-coverage",
    "resources:cpu:2",
    "resources:memory:2560",
    "resources:nested_bazel:1",
]

NESTED_BAZEL_NETWORK_TAGS = NESTED_BAZEL_TAGS + ["requires-network", "network-consumer"]

NESTED_BAZEL_SIZES = ["large", "enormous"]

def nested_bazel_size(name, size = None):
    """Returns the size of nested Bazel test `name`: large by default, enormous when asked, never smaller (docs/design/nested-tests.md)."""
    size = size or "large"
    if size not in NESTED_BAZEL_SIZES:
        fail("%s: a nested Bazel test is size large or enormous, not %r" % (name, size))
    return size

_NESTED_BAZEL_BIN = str(Label("//tools/testing:nested_bazel_bin"))

_NESTED_BAZEL_SHIM = str(Label("//tools/testing:nested_bazel_shim"))

NESTED_BAZEL_DATA = [_NESTED_BAZEL_BIN, _NESTED_BAZEL_SHIM]

NESTED_BAZEL_ENV = {
    "DX_NESTED_BAZEL_PINNED": "$(rlocationpath " + _NESTED_BAZEL_BIN + ")",
    "DX_NESTED_BAZEL_SHIM": "$(rlocationpath " + _NESTED_BAZEL_SHIM + ")",
}

_CONSUMER_MAVEN_LOCK = str(Label("//tools/testing/fixtures/consumer_maven:" + LOCK_REGISTRY["maven"]["lock"]))

CONSUMER_MAVEN_DATA = [_CONSUMER_MAVEN_LOCK]

CONSUMER_MAVEN_ENV = {
    "DX_CONSUMER_MAVEN_LOCK": "$(rlocationpath " + _CONSUMER_MAVEN_LOCK + ")",
}

NESTED_BAZEL_NETWORK_ENV = NESTED_BAZEL_ENV | {"DX_NESTED_BAZEL_NETWORK": "1"}

_BUILT_TOOLS = {
    "DX_BUILT_DX": str(Label("//cli/cli:dx")),
    "DX_BUILT_GAZELLE": str(Label("//tools/testing/nested:built_gazelle")),
    "DX_BUILT_LAUNCHER": str(Label("//cli/launcher:exec_launcher")),
    "DX_BUILT_RUNTIME": str(Label("//cli/runtime:dx_runtime")),
}

BUILT_TOOLS_DATA = sorted(_BUILT_TOOLS.values())

BUILT_TOOLS_ENV = {var: "$(rlocationpath " + label + ")" for var, label in _BUILT_TOOLS.items()}
