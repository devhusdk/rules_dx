"""Pinned Ubuntu 22.04 runtime .deb download URL tests."""

load("//core:jammy_runtime.bzl", "JAMMY_LAUNCHPAD", "JAMMY_POOL_MIRRORS", "JAMMY_RUNTIME", "JAMMY_SNAPSHOT_POOL", "jammy_deb_urls")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")

def _checks():
    checks = []
    for cell, arch in [("linux_x86_64", "amd64"), ("linux_arm64", "arm64")]:
        for package in JAMMY_RUNTIME[cell]:
            urls = jammy_deb_urls(package)
            checks.append(expect_equal(
                cell + " " + package.package + " mirrors",
                [
                    urls[0].startswith(JAMMY_POOL_MIRRORS[arch] + "/main/"),
                    urls[1].startswith(JAMMY_SNAPSHOT_POOL + "/main/"),
                    urls[2].startswith(JAMMY_LAUNCHPAD + "/"),
                ],
                [True, True, True],
            ))
            checks.append(expect_equal(
                cell + " " + package.package + " files",
                [url.rpartition("/")[2] for url in urls],
                [package.deb, package.deb, package.deb],
            ))
    return checks

def jammy_runtime_tests(name, size):
    """Declares the pinned runtime .deb URL test."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _checks(),
    )
