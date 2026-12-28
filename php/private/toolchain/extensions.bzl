"""Module extension for php/private/toolchain."""

load("//core:pinned_archive.bzl", "pinned_archive")
load(":cells.bzl", "PHP_CELLS")
load(":repos.bzl", "SOURCES_BUILD", "VERSION_FILE", "fuzz_build", "phar_build", "runtime_build", "runtime_repository_name")

visibility("private")

def _php_impl(mctx):
    pins = json.decode(mctx.read(Label("//php:pins.json")))
    php_version = pins["version"]
    tools = pins["tools"]
    for cell in sorted(PHP_CELLS.keys()):
        pin = pins["cells"][PHP_CELLS[cell].pin]
        pinned_archive(
            name = runtime_repository_name(cell),
            files = {
                "BUILD.bazel": runtime_build(php_version, PHP_CELLS[cell].interpreter),
                VERSION_FILE: php_version + "\n",
            },
            required = [PHP_CELLS[cell].interpreter],
            sha256 = pin["sha256"],
            urls = pin["urls"],
        )
    for name, file, pin in [
        ("php_composer", "composer.phar", tools["composer"]),
        ("php_phpunit", "phpunit.phar", tools["phpunit"]),
        ("dx_phpbench", "phpbench.phar", tools["phpbench"]),
        ("dx_phpcs", "phpcs.phar", tools["phpcs"]),
        ("dx_phpdocumentor", "phpDocumentor.phar", tools["phpdocumentor"]),
        ("dx_phpstan", "phpstan.phar", tools["phpstan"]),
    ]:
        pinned_archive(name = name, download_as = file, files = {"BUILD.bazel": phar_build(file)}, sha256 = pin["sha256"], urls = pin["urls"])
    for name, pin in [
        ("dx_unused_public", tools["unused_public"]),
        ("dx_webmozart_assert", tools["webmozart_assert"]),
        ("dx_phpstan_deprecation_rules", tools["phpstan_deprecation_rules"]),
        ("dx_phpstan_strict_rules", tools["phpstan_strict_rules"]),
    ]:
        pinned_archive(
            name = name,
            files = {"BUILD.bazel": SOURCES_BUILD},
            required = ["src"],
            sha256 = pin["sha256"],
            strip_prefix = pin["strip_prefix"],
            urls = pin["urls"],
        )
    for name, pin, marker, patches in [
        ("dx_php_fuzzer", tools["php_fuzzer"], "src/Fuzzer.php", [Label("//patches:php_fuzzer/test_runner.patch")]),
        ("dx_php_fuzzer_getopt", tools["php_fuzzer_getopt"], "src/GetOpt.php", []),
        ("dx_php_fuzzer_interceptor", tools["php_fuzzer_interceptor"], "src/Interceptor.php", []),
        ("dx_php_fuzzer_parser", tools["php_fuzzer_parser"], "lib/PhpParser/Node.php", []),
    ]:
        pinned_archive(
            name = name,
            files = {"BUILD.bazel": fuzz_build(marker)},
            patches = patches,
            required = [marker],
            sha256 = pin["sha256"],
            strip_prefix = pin["strip_prefix"],
            urls = pin["urls"],
        )
    return mctx.extension_metadata(reproducible = True)

php = module_extension(
    implementation = _php_impl,
    doc = "Creates the pinned PHP runtimes, Composer and PHPUnit.",
)
