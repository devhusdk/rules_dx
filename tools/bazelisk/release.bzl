"""Reads the Bazelisk `fork/version` pin in .bazelversion."""

visibility(["//cli/bep/proto", "//cli/prebuilt", "//tools/bazelrc", "//tools/prebuilt", "//tools/testing"])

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

def bazel_source_pins(pin, files):
    """Returns files, dicts with a sha256 by path in the Bazel repository, with the urls of the release a .bazelversion pin names."""
    release = bazel_release(pin)
    return {
        path: {"sha256": file["sha256"], "urls": ["https://raw.githubusercontent.com/{}/bazel/{}/{}".format(release.fork, release.version, path)]}
        for path, file in files.items()
    }
