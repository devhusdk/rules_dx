"""Thin dx wrappers over the owned PHP rules."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:coverage_tools.bzl", "coverage_tool")
load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates", "dx_require_plain_list", "dx_require_srcs", "dx_srcs_with")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:platform_support.bzl", "compatible_with", "lang_support")
load("//core:rlocation.bzl", "runfiles_path")
load("//core:wrapper.bzl", "dx_dict", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_kwargs", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_list", "dx_without_platform_kwargs", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//php/private/coverage:coverage.bzl", "PhpPcovInfo", "coverage_descriptor")
load("//php/private/quality:checks.bzl", "PHP_CHECKS", "PHP_PROGRAM_SPECS", "PHP_SOURCE_SPECS")
load("//php/private/toolchain:cells.bzl", "PHP_CELLS")
load("//tools/docs/php:aspect.bzl", "PHP_DOCS_ATTRS", "php_library_docs")
load(":php.bzl", "PHP_SOURCE_EXTS", _php_binary = "php_binary", _php_fuzz_binary = "php_fuzz_binary", _php_library = "php_library", _php_test = "php_test")
load(":providers.bzl", "PhpTestInfo", _PhpInfo = "PhpInfo")

visibility(["//php", "//php/private/coverage", "//php/private/tools", "//php/tests", "//php/tests/fixtures/composer", "//php/tests/fixtures/hello", "//tools/docs/php"])

PhpInfo = _PhpInfo

PLATFORM_SUPPORT = lang_support("php", PHP_CELLS)

PHP_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

_PHP = dx_language_spec(what = "php_*", quality_specs = PHP_SOURCE_SPECS, allow_files = PHP_SOURCE_EXTS)

def _validate_program(ctx):
    for src in ctx.attr.srcs:
        files = src[DefaultInfo].files.to_list()
        if not [f for f in files if not f.extension or "." + f.extension in PHP_SOURCE_EXTS]:
            fail("{}: {} is not a PHP program; list files that end in {} or have no extension.".format(ctx.label, src.label, ", ".join(PHP_SOURCE_EXTS)))

_PHP_PROGRAM = dx_language_spec(what = "php_*", quality_specs = PHP_PROGRAM_SPECS, allow_files = True, validate = _validate_program)

_php_library_forward = dx_library_forward_rule(
    _PHP,
    dx_forward_spec(
        provides = [_PhpInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(_PhpInfo, "PhpInfo")],
        upstream_providers = [[_PhpInfo]],
        extra_attrs = PHP_DOCS_ATTRS,
        runtime = "besteffort",
    ),
)

_php_forward_binary = dx_executable_forward_rule(
    _PHP_PROGRAM,
    "executable",
    dx_forward_spec(
        quiet_providers = [_PhpInfo],
    ),
)

def _php_test_coverage(ctx, upstream):
    """Runs the upstream PHPUnit tokens under dx-runtime's php_coverage helper with PCOV loaded."""
    if PhpPcovInfo not in ctx.attr._php_pcov:
        fail(str(ctx.label) + ": the target platform has no PHP that loads PCOV")
    pcov = ctx.attr._php_pcov[PhpPcovInfo]
    test = upstream[PhpTestInfo]
    runner = ctx.executable.coverage_run
    path = lambda f: runfiles_path(ctx.workspace_name, f.short_path)
    descriptor = coverage_descriptor(
        path(runner),
        test.autoload,
        path(pcov.pcov),
        path(pcov.interpreter),
        test.ini,
        test.tokens,
        [path(f) for f in pcov.extensions],
    )
    launcher, _, runfiles = write_native_launcher(ctx, descriptor, launcher_name = "_" + ctx.label.name + ".coverage/" + ctx.label.name + "_upstream")
    runfiles = runfiles.merge_all([
        ctx.runfiles(files = [pcov.pcov, runner] + pcov.extensions, transitive_files = pcov.files),
        ctx.attr.coverage_run[0][DefaultInfo].default_runfiles,
    ])
    return struct(
        instrumented = upstream[InstrumentedFilesInfo],
        env = upstream[RunEnvironmentInfo] if RunEnvironmentInfo in upstream else RunEnvironmentInfo(),
        runfiles = runfiles,
        executable = launcher,
    )

_php_forward_test = dx_executable_forward_rule(
    _PHP,
    "test",
    dx_forward_spec(
        quiet_providers = [_PhpInfo, PhpTestInfo],
        extra_attrs = dx_lcov_merger_attr() | NATIVE_LAUNCHER_ATTRS | {
            "_php_pcov": attr.label(
                default = Label("//php/private/coverage:runtime"),
                doc = "The PHP that loads PCOV, under coverage only.",
            ),
        },
        coverage_providers = _php_test_coverage,
        coverage_tools = {
            "coverage_run": coverage_tool(
                Label("@dx_prebuilt//:runtime"),
                cfg = no_coverage_transition,
                doc = "dx-runtime, whose php_coverage helper runs PHPUnit under PCOV and converts its Clover report to LCOV.",
            ),
        },
    ),
)

def php_library(name, srcs = None, visibility = None, **kwargs):
    """PHP sources other targets load through the Composer classmap; every source is linted with php -l."""
    kwargs = dx_language_kwargs(kwargs, compatible_with = PHP_COMPATIBLE_WITH)
    native.filegroup(
        name = name + ".srcs",
        srcs = (srcs or []) + (kwargs.get("autoload_files") or []),
        testonly = kwargs.get("testonly"),
        compatible_with = kwargs.get("compatible_with"),
        tags = ["manual"],
        visibility = visibility,
    )
    dx_wrap(name, _php_library, _php_library_forward, srcs, checks = PHP_CHECKS, outputs = {"docs": php_library_docs}, visibility = visibility, quality_srcs = dx_entry_quality_srcs(None, srcs, kwargs.get("autoload_files")), **kwargs)

def php_binary(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Runs main on the pinned PHP with the classes of deps autoloaded. main is name.php, else the single src."""
    main = dx_infer_main("php_binary", name, main, srcs, dx_main_candidates(name, ".php"))
    kwargs = dx_language_kwargs(kwargs, compatible_with = PHP_COMPATIBLE_WITH)
    upstream = dict(kwargs, main = main)
    dx_wrap_binary(name, _php_binary, _php_forward_binary, srcs, checks = PHP_CHECKS, visibility = visibility, upstream_kwargs = upstream, quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

def _php_fuzz_program(name, *, main, deps, visibility = None, **kwargs):
    dx_wrap_binary(name, _php_fuzz_binary, _php_forward_binary, None, visibility = visibility, upstream_kwargs = dict(kwargs, deps = deps, main = main), quality_srcs = [main], **kwargs)

def php_fuzz_test(name, *, srcs = None, main = None, tags = None, visibility = None, **kwargs):
    """Fuzzes the PHP harness in main with PHP-Fuzzer under dx fuzz. main is name.php, else the single src, and returns the closure to fuzz."""
    main = dx_infer_main("php_fuzz_test", name, main, srcs, dx_main_candidates(name, ".php"))
    sources = dx_srcs_with(srcs, main)
    platform = dx_pick_kwargs(kwargs, ("min_os", "platforms"))
    dx_fuzz_test(
        name,
        php_library,
        {"srcs": sources},
        tags = tags,
        visibility = visibility,
        fuzz_rule = _php_fuzz_program,
        fuzz_kwargs = {"deps": [":" + name + "_bin"], "main": main} | platform,
        compatible_with = PHP_COMPATIBLE_WITH,
        **dx_without_platform_kwargs(kwargs),
    )

def _php_checked_test(name, srcs, checked_srcs, visibility = None, **kwargs):
    """Runs srcs with PHPUnit and gives checked_srcs to the quality checks."""
    kwargs = dx_language_kwargs(kwargs, compatible_with = PHP_COMPATIBLE_WITH)
    dx_wrap_test(name, _php_test, _php_forward_test, srcs, checks = PHP_CHECKS, visibility = visibility, quality_srcs = dx_entry_quality_srcs(None, checked_srcs), **kwargs)

def php_test(name, *, srcs = None, visibility = None, **kwargs):
    """Runs PHPUnit test files on the pinned PHP, with the phpunit/phpunit of deps or else the pinned PHPUnit. srcs are the test files and are linted."""
    dx_require_srcs("php_test", name, srcs)
    _php_checked_test(name, srcs, checked_srcs = srcs, visibility = visibility, **kwargs)

def php_bench(name, *, srcs, data = None, env = None, tags = None, **kwargs):
    """A php_test run by dx bench: phpbench runs the `srcs` files, one class per file named like the file, and the result is written as dx-bench.json."""
    dx_require_plain_list("php_bench", name, "srcs", srcs)
    phar = Label("@dx_phpbench//:phpbench.phar")
    _php_checked_test(
        name = name,
        srcs = [Label("//php/private:BenchTest.php")],
        checked_srcs = srcs,
        data = dx_list(data) + srcs + [phar],
        framework_phars = [phar],
        env = dx_dict(env) | {
            "DX_BENCH_FILES": " ".join(["$(rlocationpath %s)" % bench for bench in srcs]),
            "DX_PHPBENCH": "$(rlocationpath %s)" % phar,
        },
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs),
    )
