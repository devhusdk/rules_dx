"""Portable Ruby download selection tests."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//ruby/private:portable.bzl", "LINUX_ARCHIVES", "PORTABLE_RUBY_CHECKSUMS", "STRIPPED_KEY", "portable_ruby_downloads")

visibility("private")

_ARCHIVE = LINUX_ARCHIVES["linux_x86_64"]

_STRIPPED_SHA256 = "a" * 64

def _download(inputs_sha256):
    entry = {
        "inputs_sha256": inputs_sha256,
        "release": "r1",
        "sha256": {"linux_x86_64": _STRIPPED_SHA256},
    }
    downloads = portable_ruby_downloads({
        "tools": {"portable_ruby": entry},
        "urls": ["https://example.com/{release}/{asset}"],
    })
    return [downloads.sha256[_ARCHIVE], downloads.urls[_ARCHIVE][0].rsplit("/", 2)[1:]]

def portable_ruby_tests(name, size):
    """Asserts a pinned stripped Ruby replaces the upstream download only while it matches the pinned upstream archives.

    Args:
      name: the test target.
      size: the test size.
    """
    starlark_test(
        name = name,
        size = size,
        checks = [
            expect_equal(
                "a pin built from the pinned archives replaces the upstream download",
                _download(STRIPPED_KEY),
                [_STRIPPED_SHA256, ["r1", "dx-portable-ruby-linux_x86_64.tar.gz"]],
            ),
            expect_equal(
                "a pin built from other archives leaves the upstream download",
                _download("stale")[0],
                PORTABLE_RUBY_CHECKSUMS[_ARCHIVE],
            ),
        ],
        mode = "unit",
    )
