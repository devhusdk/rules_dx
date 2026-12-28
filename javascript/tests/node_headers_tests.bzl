"""Analysis tests on the C headers in the Node.js downloads."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

_ARCHS = "/include/node/openssl/archs/"

def _expect(arch):
    def check(env, target):
        found = {
            file.path.partition(_ARCHS)[2].partition("/")[0]: True
            for file in target[DefaultInfo].files.to_list()
            if _ARCHS in file.path
        }
        asserts.equals(env, [arch], sorted(found), "platforms whose OpenSSL headers the Node.js download keeps")

    return check

_darwin_amd64_test = target_test(_expect("darwin64-x86_64-cc"))
_darwin_arm64_test = target_test(_expect("darwin64-arm64-cc"))
_linux_amd64_test = target_test(_expect("linux-x86_64"))
_linux_arm64_test = target_test(_expect("linux-aarch64"))

def node_headers_tests(name, size):
    """Declares one test per platform, each checking that its Node.js download keeps only its own OpenSSL headers."""
    tests = {
        "darwin_amd64": _darwin_amd64_test,
        "darwin_arm64": _darwin_arm64_test,
        "linux_amd64": _linux_amd64_test,
        "linux_arm64": _linux_arm64_test,
    }
    for platform, test in tests.items():
        test(
            name = "{}_{}".format(name, platform),
            size = size,
            target_under_test = "@nodejs_{}//:npm_files".format(platform),
        )
    native.test_suite(name = name, tests = ["{}_{}".format(name, platform) for platform in tests])
