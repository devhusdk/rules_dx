"""PHP toolchain pin and acquisition tests."""

load("//core:cells.bzl", "cell_cases", "cell_setting")
load("//core:rlocation.bzl", "runfiles_path")
load("//core/private:pins_data.bzl", "PINS")
load("//core/private/testing:defs.bzl", "expect_contains", "expect_equal", "expect_true", "starlark_test")
load("//php/private:defs.bzl", "PHP_COMPATIBLE_WITH")
load("//php/private:php.bzl", "NATIVE_LAUNCHER_ATTRS", "lit", "rf", "write_launcher")
load("//php/private/coverage:repos.bzl", "COVERAGE_BUILD")
load("//php/private/toolchain:cells.bzl", "PHP_CELLS")
load("//php/private/toolchain:php.bzl", "TOOLCHAIN_TYPE")
load("//php/private/toolchain:repos.bzl", "runtime_build")

_PHP = PINS["dx_php"]

PHP_VERSION = _PHP["version"]

def _checks():
    pins = [_PHP["pcov"]] + _PHP["tools"].values()
    cells = _PHP["cells"]
    cases = cell_cases("//php/private/toolchain", PHP_CELLS.keys(), "php")
    default = cases.pop("//conditions:default")
    return [
        expect_true("php binaries come straight from the static-php download host", all([all([url.startswith("https://dl.static-php.dev/v3/php-bin/") for url in cells[c]["urls"]]) for c in cells])),
        expect_true("pinned tools name their version", all([all([pin["version"] in url for url in pin["urls"]]) for pin in pins])),
        expect_equal("one case per pinned cell", sorted([str(key) for key in cases]), sorted([str(cell_setting("//php/private/toolchain", cell)) for cell in PHP_CELLS])),
        expect_equal("pinned cells allow the target", cases.values(), [[] for _ in PHP_CELLS]),
        expect_equal("other platforms are incompatible and unsupported", [str(label) for label in default], [str(Label("@platforms//:incompatible")), str(Label("//core/platforms:php_unsupported"))]),
        expect_equal("pinned cells are the language cells", sorted(cells.keys()), sorted(PHP_CELLS.keys())),
        expect_equal("cell binaries are the interpreters", {c: cells[c]["binary"] for c in cells}, {c: PHP_CELLS[c].interpreter for c in PHP_CELLS}),
        expect_true("runtime BUILD names no pcov", "pcov" not in runtime_build(PHP_VERSION) and "pcov" not in runtime_build(PHP_VERSION, "php.exe")),
        expect_true("coverage runtimes are windows.php.net builds", all([all([url.startswith("https://downloads.php.net/~windows/") for url in pin["urls"]]) for c in _PHP["coverage"].values() for pin in [c["php"], c["pcov"]]])),
        expect_true("the coverage php matches the version", all([PHP_VERSION + "-" in url and "-nts-" in url for c in _PHP["coverage"].values() for url in c["php"]["urls"]])),
        expect_true("the coverage pcov matches the pcov version", all([c["pcov"]["version"] == _PHP["pcov"]["version"] and all([c["pcov"]["version"] in url and "-" + PHP_VERSION.rsplit(".", 1)[0] + "-nts-" in url for url in c["pcov"]["urls"]]) for c in _PHP["coverage"].values()])),
        expect_contains("the coverage runtime ships php, its extensions and pcov", COVERAGE_BUILD, '"php.exe", "php8.dll", "ext/php_mbstring.dll", "php_pcov.dll"'),
        expect_contains("the windows runtime exports its interpreter", runtime_build(PHP_VERSION, "php.exe"), 'interpreter = "php.exe",'),
        expect_contains("the windows runtime exports the exe", runtime_build(PHP_VERSION, "php.exe"), 'exports_files(["php.exe", "DX_PHP_VERSION"])'),
        expect_contains("the runtime repo pins the version", runtime_build(PHP_VERSION), 'version = "' + PHP_VERSION + '",'),
    ]

def php_metadata_tests(name, size):
    """Declares the PHP toolchain metadata test."""
    starlark_test(
        name = name,
        mode = "load",
        checks = _checks(),
        size = size,
    )

REQUIRED_MODULES = ["Phar", "ctype", "dom", "hash", "iconv", "json", "libxml", "mbstring", "simplexml", "tokenizer", "xml", "xmlwriter"]

def _php_version_test_impl(ctx):
    php = ctx.toolchains[TOOLCHAIN_TYPE].php
    script = ctx.file._script
    tokens = [rf(runfiles_path(ctx.workspace_name, script.short_path)), lit(PHP_VERSION)] + [lit(module) for module in REQUIRED_MODULES]
    launcher, runfiles = write_launcher(ctx, php, {}, tokens)
    return [DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles.merge(ctx.runfiles(files = [script], transitive_files = php.files)))]

_php_version_test = rule(
    implementation = _php_version_test_impl,
    doc = "Checks that the resolved PHP reports the pinned version and has the extensions Composer and PHPUnit need.",
    test = True,
    attrs = NATIVE_LAUNCHER_ATTRS | {
        "_script": attr.label(default = Label("//php/private/toolchain:version_check.php"), allow_single_file = True),
    },
    toolchains = [TOOLCHAIN_TYPE],
)

def php_version_test(name, **kwargs):
    """Declares the resolved-PHP version test on the qualified cell."""
    kwargs.setdefault("size", "small")
    _php_version_test(name = name, target_compatible_with = PHP_COMPATIBLE_WITH, **kwargs)
