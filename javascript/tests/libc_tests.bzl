"""Analysis tests that a Linux platform links only the npm native binding of its own libc."""

load("@aspect_rules_js//npm:providers.bzl", "NpmPackageStoreInfo")
load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")

visibility(["//..."])

_SUBJECT = "//:.aspect_rules_js/node_modules/@parcel+watcher@2.6.0"

_BINDINGS = {
    "glibc": "@parcel+watcher-linux-x64-glibc@2.6.0",
    "musl": "@parcel+watcher-linux-x64-musl@2.6.0",
}

def _linked_libcs(target):
    paths = [file.short_path for file in target[NpmPackageStoreInfo].transitive_files.to_list()]
    return sorted([libc for libc, store in _BINDINGS.items() if [path for path in paths if "/{}/".format(store) in path]])

def _expect(libc):
    def check(env, target):
        asserts.equals(env, [libc], _linked_libcs(target), "linked @parcel/watcher bindings")

    return check

def _on(platform):
    return {"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))}

_glibc_test = platform_target_test(_expect("glibc"), config_settings = _on("linux_x86_64"))
_musl_test = platform_target_test(_expect("musl"), config_settings = _on("linux_x86_64_musl"))

def libc_select_tests(name, size):
    """Declares one analysis test per libc, each checking which @parcel/watcher binding its Linux platform links."""
    _glibc_test(name = name + "_glibc", size = size, target_under_test = _SUBJECT)
    _musl_test(name = name + "_musl", size = size, target_under_test = _SUBJECT)
    native.test_suite(name = name, tests = [name + "_glibc", name + "_musl"])
