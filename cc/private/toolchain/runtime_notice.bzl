"""Repository rule that fetches the GCC runtime license texts and joins them into one notice."""

HEADER = """libstdc++ and libgcc_s are part of the GNU Compiler Collection and are
licensed under the GNU General Public License version 3 with the GCC Runtime
Library Exception version 3.1. The exception text comes first, then the
GPLv3 text.

"""

SEPARATOR = "-" * 76

def runtime_notice(exception, license):
    """Returns the notice text: the header, the exception text, then the license text."""
    return HEADER + exception + "\n" + SEPARATOR + "\n\n" + license

def _gcc_runtime_notice_impl(rctx):
    exception = rctx.download(url = rctx.attr.exception_urls, sha256 = rctx.attr.exception_sha256, output = "COPYING.RUNTIME")
    license = rctx.download(url = rctx.attr.license_urls, sha256 = rctx.attr.license_sha256, output = "COPYING3")
    if not exception.success or not license.success:
        fail("could not download the GCC runtime license texts")
    rctx.file("NOTICE.txt", runtime_notice(rctx.read("COPYING.RUNTIME"), rctx.read("COPYING3")))
    rctx.file("BUILD.bazel", 'exports_files(["COPYING.RUNTIME", "COPYING3", "NOTICE.txt"], visibility = ["//visibility:public"])\n')
    return rctx.repo_metadata(reproducible = True)

gcc_runtime_notice = repository_rule(
    implementation = _gcc_runtime_notice_impl,
    doc = "Downloads COPYING.RUNTIME and COPYING3 of the pinned GCC release and writes NOTICE.txt from them.",
    attrs = {
        "exception_sha256": attr.string(mandatory = True, doc = "SHA-256 of COPYING.RUNTIME."),
        "exception_urls": attr.string_list(mandatory = True, doc = "URLs of COPYING.RUNTIME."),
        "license_sha256": attr.string(mandatory = True, doc = "SHA-256 of COPYING3."),
        "license_urls": attr.string_list(mandatory = True, doc = "URLs of COPYING3."),
    },
)
