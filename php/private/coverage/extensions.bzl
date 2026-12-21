"""Module extension for the PHP coverage runtimes: the Windows coverage PHP and the PCOV source build."""

load("//php/private/toolchain:archives.bzl", "php_archive")
load(":repos.bzl", "COVERAGE_PREFIX", "php_coverage_runtime")

visibility(["//php"])

HEADERS_BUILD = """load("@rules_cc//cc:defs.bzl", "cc_library")

package(default_visibility = ["//visibility:public"])

cc_library(
    name = "headers",
    hdrs = glob(["include/**/*.h"]),
    includes = {includes},
)
"""

_PHP_INCLUDES = ["include/php", "include/php/main", "include/php/Zend", "include/php/TSRM", "include/php/ext"]

def _conda_info(inner):
    """Returns the conda package's metadata archive beside its pkg- one, the only part that holds PHP's licence."""
    return "info-" + inner.removeprefix("pkg-")

def _php_coverage_impl(mctx):
    pins = json.decode(mctx.read(Label("//php:pins.json")))
    pcov = pins["pcov"]
    pcre2 = pins["pcre2"]
    for cell, coverage in sorted(pins["coverage"].items()):
        php_coverage_runtime(
            name = COVERAGE_PREFIX + cell,
            pcov = json.encode(coverage["pcov"]),
            php = json.encode(coverage["php"]),
        )
    for cell, headers in sorted(pins["headers"].items()):
        php_archive(
            name = "dx_php_headers_" + cell,
            files = {"BUILD.bazel": HEADERS_BUILD.format(includes = repr(_PHP_INCLUDES))},
            inner = [headers["inner"], _conda_info(headers["inner"])],
            license = "PHP-3.01",
            license_texts = ["info/licenses/LICENSE"],
            required = ["include/php/main/php_config.h"],
            sha256 = headers["sha256"],
            type = "zip",
            urls = headers["urls"],
        )
    php_archive(
        name = "dx_php_pcre2",
        files = {"BUILD.bazel": HEADERS_BUILD.format(includes = repr(["include"]))},
        inner = [pcre2["inner"]],
        license = "BSD-3-Clause",
        license_texts = ["share/doc/pcre2/LICENCE.md"],
        required = ["include/pcre2.h"],
        sha256 = pcre2["sha256"],
        type = "zip",
        urls = pcre2["urls"],
    )
    php_archive(
        name = "dx_php_pcov",
        files = {"BUILD.bazel": mctx.read(Label("//php/private:pcov.BUILD.bazel"))},
        license = "PHP-3.01",
        license_texts = ["pcov-" + pcov["version"] + "/LICENSE"],
        patches = [Label(":patches/pcov_user_opcode_handlers.patch")],
        required = ["pcov-" + pcov["version"] + "/pcov.c"],
        sha256 = pcov["sha256"],
        urls = pcov["urls"],
    )
    return mctx.extension_metadata(reproducible = True)

php_coverage = module_extension(
    implementation = _php_coverage_impl,
    doc = "Creates the Windows coverage PHP and the PCOV source build with its PHP and PCRE2 headers.",
)
