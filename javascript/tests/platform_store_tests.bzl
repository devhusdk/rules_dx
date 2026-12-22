"""Analysis tests for the store entry of an npm package that only some platforms install."""

load("@aspect_rules_js//npm:providers.bzl", "NpmPackageStoreInfo")
load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")

visibility("private")

_FSEVENTS = "//:.aspect_rules_js/node_modules/fsevents@2.3.3"

_MUSL_WATCHER = "//:.aspect_rules_js/node_modules/@parcel+watcher-linux-x64-musl@2.6.0"

def _platform(name):
    return {"//command_line_option:platforms": str(Label("//tools/platforms:" + name))}

def _installed(env, target):
    asserts.true(env, target[NpmPackageStoreInfo].package_store_directory != None, "the package has no package directory on its own platform")

def _absent(env, target):
    asserts.equals(env, None, target[NpmPackageStoreInfo].package_store_directory)

_on_macos_test = platform_target_test(_installed, config_settings = _platform("macos_arm64"))

_absent_on_linux_test = platform_target_test(_absent, config_settings = _platform("linux_x86_64"))

_absent_on_windows_test = platform_target_test(_absent, config_settings = _platform("windows_x86_64"))

_on_musl_test = platform_target_test(_installed, config_settings = _platform("linux_x86_64_musl"))

def platform_store_tests(name, size):
    """Declares store entry tests for a macOS-only package and a musl-only package."""
    tests = {
        "_macos": (_on_macos_test, _FSEVENTS),
        "_linux": (_absent_on_linux_test, _FSEVENTS),
        "_windows": (_absent_on_windows_test, _FSEVENTS),
        "_musl_on_musl": (_on_musl_test, _MUSL_WATCHER),
        "_musl_on_glibc": (_absent_on_linux_test, _MUSL_WATCHER),
    }
    for suffix, (rule, subject) in tests.items():
        rule(name = name + suffix, size = size, target_under_test = subject)
    native.test_suite(name = name, tests = [name + suffix for suffix in tests])
