"""The checks on the Perl toolchain hub BUILD file."""

load("@rules_perl//perl:platforms.bzl", "PLATFORMS")
load("//core/private/testing:defs.bzl", "expect_contains", "starlark_test")
load("//perl/private:hub.bzl", "hub_build")

def perl_hub_tests(name, size):
    """Declares the test that checks the hub reaches every distribution.

    Args:
      name: Name of the test.
      size: Size of the test.
    """
    build = hub_build([platform.name for platform in PLATFORMS])
    starlark_test(
        name = name,
        mode = "load",
        checks = [
            expect_contains("%s reaches its distribution" % platform.name, build, 'name = "%s",\n    actual = select({\n        "@rules_dx//perl/private:probe": ":probe_%s",\n        "//conditions:default": "@perl_%s//:toolchain_impl",' % (platform.name, platform.name, platform.name))
            for platform in PLATFORMS
        ],
        size = size,
    )
