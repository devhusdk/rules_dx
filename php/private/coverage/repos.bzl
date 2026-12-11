"""The Windows coverage PHP: a dynamic PHP with PCOV."""

load("//core:fetch.bzl", "fetch_pin")

COVERAGE_PREFIX = "dx_php_coverage_"

COVERAGE_RUNTIME_FILES = ["php.exe", "php8.dll", "ext/php_mbstring.dll", "php_pcov.dll"]

COVERAGE_BUILD = """package(default_visibility = ["//visibility:public"])

exports_files({files})

filegroup(
    name = "files",
    srcs = {files},
)
""".format(files = repr(COVERAGE_RUNTIME_FILES))

def _coverage_runtime_impl(rctx):
    for pin in [rctx.attr.php, rctx.attr.pcov]:
        fetch_pin(rctx, json.decode(pin), type = "zip")
    for path in COVERAGE_RUNTIME_FILES:
        if not rctx.path(path).exists:
            fail(rctx.name + ": the coverage runtime has no " + path)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", COVERAGE_BUILD)
    return rctx.repo_metadata(reproducible = True)

php_coverage_runtime = repository_rule(
    implementation = _coverage_runtime_impl,
    doc = "Fetches a dynamic PHP with PCOV.",
    attrs = {
        "pcov": attr.string(mandatory = True, doc = "The PCOV zip pin as JSON with urls and sha256."),
        "php": attr.string(mandatory = True, doc = "The PHP zip pin as JSON with urls and sha256."),
    },
)

HEADERS_BUILD = """load("@rules_cc//cc:defs.bzl", "cc_library")

package(default_visibility = ["//visibility:public"])

cc_library(
    name = "headers",
    hdrs = glob(["include/**/*.h"]),
    includes = {includes},
)
"""
