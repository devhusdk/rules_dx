"""PHP toolchain pin and acquisition tests."""

load("@dx_pins_data//:pins_data.bzl", "PINS")
load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS")
load("//core:rlocation.bzl", "runfiles_path")
load("//core/testing:build_text.bzl", "build_targets", "parse_build")
load("//core/testing:defs.bzl", "expect_equal", "expect_true", "load_tests")
load("//php/private:defs.bzl", "PHP_COMPATIBLE_WITH")
load("//php/private:php.bzl", "lit", "rf", "write_launcher")
load("//php/private/toolchain:cells.bzl", "PHP_CELLS")
load("//php/private/toolchain:php.bzl", "TOOLCHAIN_TYPE")
load("//php/private/toolchain:repos.bzl", "runtime_build")

visibility("private")

_PHP = PINS["dx_php"]

PHP_VERSION = _PHP["version"]

def _checks():
    pins = [_PHP["pcov"]] + _PHP["tools"].values()
    cells = _PHP["cells"]
    return [
        expect_true("pinned tools name their version", all([all([pin["version"] in url for url in pin["urls"]]) for pin in pins])),
        expect_equal("pinned cells are the ones the language cells run", sorted(cells.keys()), sorted({cell.pin: True for cell in PHP_CELLS.values()}.keys())),
        expect_equal("cell binaries are the interpreters", {c: cells[PHP_CELLS[c].pin]["binary"] for c in PHP_CELLS}, {c: PHP_CELLS[c].interpreter for c in PHP_CELLS}),
        expect_true("the coverage php matches the version", all([PHP_VERSION + "-" in url and "-nts-" in url for c in _PHP["coverage"].values() for url in c["php"]["urls"]])),
        expect_true("the coverage pcov matches the pcov version", all([c["pcov"]["version"] == _PHP["pcov"]["version"] and all([c["pcov"]["version"] in url and "-" + PHP_VERSION.rsplit(".", 1)[0] + "-nts-" in url for url in c["pcov"]["urls"]]) for c in _PHP["coverage"].values()])),
        expect_equal("the windows runtime exports its interpreter", build_targets(runtime_build(PHP_VERSION, "php.exe"))["toolchain"].kwargs["interpreter"], "php.exe"),
        expect_equal("the windows runtime exports the exe", [call.args for call in parse_build(runtime_build(PHP_VERSION, "php.exe")).calls if call.kind == "exports_files"], [[["php.exe", "DX_PHP_VERSION"]]]),
    ]

php_metadata_tests = load_tests(_checks)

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
