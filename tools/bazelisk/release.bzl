"""Reads the Bazelisk `fork/version` pin in .bazelversion."""

visibility(["//cli/bep/proto", "//tools/bazelrc", "//tools/testing"])

def bazel_release(pin):
    """Returns the fork, version, official base version and asset URL prefix of a .bazelversion pin."""
    fork, _, version = pin.strip().rpartition("/")
    fork = fork or "bazelbuild"
    return struct(
        fork = fork,
        version = version,
        base = version.partition("-")[0],
        url = "https://github.com/{f}/bazel/releases/download/{v}/bazel-{v}".format(f = fork, v = version),
    )
