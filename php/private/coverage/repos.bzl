"""The Windows coverage PHP: a dynamic PHP with PCOV and the extensions the toolchain's PHP has built in."""

load("//core:fetch.bzl", "fetch_pin")

visibility("private")

COVERAGE_PREFIX = "dx_php_coverage_"

COVERAGE_EXTENSIONS = [
    "ext/php_mbstring.dll",
    "ext/php_bz2.dll",
    "ext/php_curl.dll",
    "ext/php_dba.dll",
    "ext/php_exif.dll",
    "ext/php_ffi.dll",
    "ext/php_fileinfo.dll",
    "ext/php_ftp.dll",
    "ext/php_gd.dll",
    "ext/php_mysqli.dll",
    "ext/php_openssl.dll",
    "ext/php_pdo_mysql.dll",
    "ext/php_pdo_sqlite.dll",
    "ext/php_shmop.dll",
    "ext/php_soap.dll",
    "ext/php_sockets.dll",
    "ext/php_sqlite3.dll",
    "ext/php_sysvshm.dll",
    "ext/php_zip.dll",
]

COVERAGE_LIBRARIES = [
    "php8.dll",
    "brotlicommon.dll",
    "brotlidec.dll",
    "libcrypto-3-x64.dll",
    "libsqlite3.dll",
    "libssh2.dll",
    "libssl-3-x64.dll",
    "nghttp2.dll",
]

_RUNTIME_FILES = ["php.exe", "php_pcov.dll"] + COVERAGE_LIBRARIES + COVERAGE_EXTENSIONS

COVERAGE_BUILD = """package(default_visibility = ["//visibility:public"])

exports_files({files})

filegroup(
    name = "files",
    srcs = {files},
)
""".format(files = repr(_RUNTIME_FILES))

def _coverage_runtime_impl(rctx):
    for pin in [rctx.attr.php, rctx.attr.pcov]:
        fetch_pin(rctx, json.decode(pin), type = "zip")
    for path in _RUNTIME_FILES:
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
