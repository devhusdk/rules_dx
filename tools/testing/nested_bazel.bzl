"""Tags and platform constraints for tests that run a nested Bazel server."""

load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")

visibility(["//core/tests", "//tools/testing/hermetic"])

NESTED_BAZEL_HEAP_MB = 1024

_NESTED_BAZEL_OVERHEAD_MB = 384

def nested_bazel_memory_tag(heap_mb = NESTED_BAZEL_HEAP_MB):
    """Returns the memory resource tag of a nested Bazel test whose inner server has a `heap_mb` heap."""
    return "resources:memory:%d" % (heap_mb + _NESTED_BAZEL_OVERHEAD_MB)

NESTED_BAZEL_TAGS = [
    "no-coverage",
    "resources:cpu:2",
    nested_bazel_memory_tag(),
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

def nested_bazel_timeout(size, timeout = None):
    """Returns the timeout of a nested Bazel test of `size`: moderate for large, the default of the size for enormous, unless `timeout` is given (docs/design/nested-tests.md)."""
    return timeout or ("moderate" if size == "large" else None)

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
