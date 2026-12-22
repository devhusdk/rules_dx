"""Module extensions for tools/testing."""

load("@bazel_tools//tools/build_defs/repo:http.bzl", "http_file")
load("//core:platform_key.bzl", "exe_suffix")
load("//python/tests:sdist_cargo_vendor_extension.bzl", _sdist_cargo_vendor = "sdist_cargo_vendor")
load("//tools/bazelisk:release.bzl", "bazel_release")

visibility("private")

_PLATFORMS = ["darwin-arm64", "darwin-x86_64", "linux-arm64", "linux-x86_64", "windows-arm64", "windows-x86_64"]

def _suffix(platform):
    return exe_suffix(platform.startswith("windows-"))

def _fetch_shas(mctx, release):
    shas = {}
    for platform in _PLATFORMS:
        path = "sha256_" + platform
        mctx.download(
            url = "{}-{}{}.sha256".format(release.url, platform, _suffix(platform)),
            output = path,
        )
        sha256 = mctx.read(path).strip().split(" ")[0]
        valid = len(sha256) == 64 and all([c in "0123456789abcdef" for c in sha256.elems()])
        if not valid:
            fail("bad sha256 for bazel {} {}: {}".format(release.version, platform, sha256))
        shas[platform] = sha256
    return shas

def _nested_bazel_impl(mctx):
    """Declares one pinned Bazel binary per platform."""
    pin = mctx.read(Label("//:.bazelversion")).strip()
    release = bazel_release(pin)
    shas = mctx.facts.get(pin)
    if not shas or not all([p in shas for p in _PLATFORMS]):
        shas = _fetch_shas(mctx, release)
    for platform in _PLATFORMS:
        http_file(
            name = "nested_bazel_" + platform.replace("-", "_"),
            downloaded_file_path = "bazel" + _suffix(platform),
            executable = True,
            sha256 = shas[platform],
            urls = ["{}-{}{}".format(release.url, platform, _suffix(platform))],
        )
    return mctx.extension_metadata(reproducible = True, facts = {pin: shas})

nested_bazel = module_extension(
    implementation = _nested_bazel_impl,
    doc = "Creates the pinned Bazel binaries for nested Bazel tests.",
)

sdist_cargo_vendor = _sdist_cargo_vendor
