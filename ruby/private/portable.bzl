"""The portable Ruby archives of pins.json, and the Linux ones rules_dx ships stripped."""

load("@dx_pins_data//:dx_ruby.bzl", "DATA")
load("//cli/prebuilt:hub.bzl", "archive_pin")

visibility(["//ruby", "//ruby/private", "//ruby/tests", "//tools/prebuilt"])

_PORTABLE_RUBY = DATA["portable_ruby"]

RUBY_VERSION = _PORTABLE_RUBY["version"]

PORTABLE_RUBY_CHECKSUMS = _PORTABLE_RUBY["sha256"]

PORTABLE_RUBY_SOURCES = _PORTABLE_RUBY["sources"]

PORTABLE_RUBY_URL = "https://github.com/bazel-contrib/portable-ruby/releases/download/{version}-1/{name}"

def _archive(platform):
    return "ruby-{}.{}.tar.gz".format(RUBY_VERSION, platform)

LINUX_ARCHIVES = {
    "linux_arm64": _archive("arm64_linux"),
    "linux_x86_64": _archive("x86_64_linux"),
}

STRIPPED_KEY = "-".join([PORTABLE_RUBY_CHECKSUMS[LINUX_ARCHIVES[platform]] for platform in sorted(LINUX_ARCHIVES)])

def portable_ruby_downloads(prebuilt):
    """Returns struct(sha256, urls) of each portable Ruby archive: the stripped Linux copy that decoded prebuilt.json pins for the upstream archive, and upstream otherwise."""
    checksums = dict(PORTABLE_RUBY_CHECKSUMS)
    urls = {name: [PORTABLE_RUBY_URL.format(version = RUBY_VERSION, name = name)] for name in checksums}
    built_from_pins = prebuilt["tools"].get("portable_ruby", {}).get("inputs_sha256") == STRIPPED_KEY
    for platform, name in LINUX_ARCHIVES.items():
        pin = archive_pin(prebuilt, "portable_ruby", platform) if built_from_pins else None
        if pin:
            checksums[name] = pin.sha256
            urls[name] = pin.urls
    return struct(sha256 = checksums, urls = urls)
