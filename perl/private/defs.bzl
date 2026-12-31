"""Thin Perl wrappers over rules_perl."""

load("@rules_perl//perl:defs.bzl", "PerlInfo", _perl_binary = "perl_binary", _perl_library = "perl_library", _perl_test = "perl_test")
load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates")
load("//core:fuzz_bench.bzl", "dx_lib_bench_test")
load("//core:platform_key.bzl", "path_list_separator", "target_is_windows", "windows_os_attr")
load("//core:platform_support.bzl", "compatible_with")
load("//core:resources.bzl", "dx_without_resource_tags")
load("//core:wrapper.bzl", "DX_EXEC_PROVIDES", "dx_executable_forward_rule", "dx_forward_spec", "dx_forwarded_run_environment", "dx_language_kwargs", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_run_environment", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//perl/private:platforms.bzl", PERL_SUPPORT = "PLATFORM_SUPPORT")
load("//perl/private:program_check.bzl", "PROGRAM_CHECK_ATTRS", "declare_program_check")
load("//perl/private:source_specs.bzl", "PERL_PROGRAM_SPECS", "PERL_SOURCE_EXTS", "PERL_SOURCE_SPECS")
load("//perl/private/quality:checks.bzl", "PERL_CHECKS")
load("//tools/docs/perl:aspect.bzl", "PERL_DOCS_ATTRS", "perl_library_docs")

visibility(["//core/quality/testdata", "//perl", "//perl/tests"])

PERL_COMPATIBLE_WITH = compatible_with(PERL_SUPPORT)

_PERL = dx_language_spec(what = "perl_*", quality_specs = PERL_SOURCE_SPECS, allow_files = PERL_SOURCE_EXTS)

def _validate_program(ctx):
    for src in ctx.attr.srcs:
        files = src[DefaultInfo].files.to_list()
        if not [f for f in files if not f.extension or "." + f.extension in PERL_SOURCE_EXTS]:
            fail("{}: {} is not a Perl program; list files that end in {} or have no extension.".format(ctx.label, src.label, ", ".join(PERL_SOURCE_EXTS)))

_PERL_PROGRAM = dx_language_spec(what = "perl_*", quality_specs = PERL_PROGRAM_SPECS, allow_files = True, validate = _validate_program)

_perl_library_forward = dx_library_forward_rule(
    _PERL,
    dx_forward_spec(
        provides = [PerlInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(PerlInfo, "PerlInfo")],
        upstream_providers = [[PerlInfo]],
        extra_attrs = PERL_DOCS_ATTRS,
        runtime = "besteffort",
        instrument_srcs = True,
    ),
)

_perl_binary_forward = dx_executable_forward_rule(
    _PERL_PROGRAM,
    "executable",
    dx_forward_spec(
        provides = DX_EXEC_PROVIDES,
        extra_attrs = PROGRAM_CHECK_ATTRS,
    ),
)

def _perl_target_environment(ctx, upstream):
    """Returns the environment of upstream with the target's own env expanded over it."""
    return dx_run_environment(ctx, upstream[RunEnvironmentInfo] if RunEnvironmentInfo in upstream else None).environment

def _perl_test_options(ctx, upstream, options = []):
    """Returns the environment whose PERL5OPT loads DxRunfiles in every perl the test starts, then options, then the options of the target."""
    module = ctx.file._perl_runfiles
    options = ["-I" + module.short_path.rpartition("/")[0], "-MDxRunfiles"] + options
    own = _perl_target_environment(ctx, upstream).get("PERL5OPT")
    options += [own] if own else []
    return {"PERL5OPT": " ".join(options)} if options else {}

def _perl_test_environment(ctx, upstream):
    """Loads DxRunfiles outside coverage; _perl_test_coverage sets the environment under coverage."""
    if ctx.configuration.coverage_enabled:
        return []
    return [dx_forwarded_run_environment(upstream, _perl_test_options(ctx, upstream))]

def _perl_test_runfiles(ctx):
    return ctx.runfiles(files = [ctx.file._perl_runfiles])

def _perl_test_coverage(ctx, upstream):
    """Loads the Devel::DxLcov collector in every perl the test starts."""
    instrumented = coverage_common.instrumented_files_info(
        ctx,
        source_attributes = ["srcs"],
        dependency_attributes = ["upstream", "deps"],
    )
    collector = ctx.files._perl_coverage
    target_env = _perl_target_environment(ctx, upstream)
    sep = path_list_separator(target_is_windows(ctx))
    dirs = [collector[0].short_path.removesuffix("/Devel/DxLcov.pm")]
    if target_env.get("PERL5LIB"):
        dirs.append(target_env["PERL5LIB"])
    env = {"PERL5LIB": sep.join(dirs)} | _perl_test_options(ctx, upstream, ["-d:DxLcov"])
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = ctx.runfiles(files = collector),
    )

_perl_forward_test = dx_executable_forward_rule(
    _PERL_PROGRAM,
    "test",
    dx_forward_spec(
        provides = DX_EXEC_PROVIDES,
        extra_attrs = dx_lcov_merger_attr() | PROGRAM_CHECK_ATTRS | {
            "deps": attr.label_list(doc = "Perl libraries the target depends on.", providers = [PerlInfo]),
            "_perl_coverage": attr.label(default = Label("//perl/private/coverage:collector")),
            "_perl_runfiles": attr.label(default = Label("//perl/private/runfiles:DxRunfiles.pm"), allow_single_file = True),
            "_windows_os": windows_os_attr(),
        },
        coverage_providers = _perl_test_coverage,
        coverage_runfiles = _perl_test_runfiles,
        extra_providers = _perl_test_environment,
        composed_env = ["PERL5LIB", "PERL5OPT"],
    ),
)

def perl_library(name, srcs = None, visibility = None, **kwargs):
    """Thin wrapper over perl_library."""
    kwargs = dx_language_kwargs(kwargs, PERL_COMPATIBLE_WITH)
    dx_wrap(name, _perl_library, _perl_library_forward, srcs or [], checks = PERL_CHECKS, outputs = {"docs": perl_library_docs}, visibility = visibility, **kwargs)

def perl_binary(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Thin wrapper over perl_binary. main is name.pl, else the single src."""
    main = dx_infer_main("perl_binary", name, main, srcs, dx_main_candidates(name, ".pl"))
    kwargs = dx_language_kwargs(kwargs, PERL_COMPATIBLE_WITH)
    upstream = dict(kwargs, main = main)
    dx_wrap_binary(name, _perl_binary, _perl_binary_forward, srcs, checks = PERL_CHECKS, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = declare_program_check(name, dict(upstream, srcs = srcs)), quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

def perl_test(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Thin wrapper over perl_test. main is name.pl, else the single src."""
    main = dx_infer_main("perl_test", name, main, srcs, dx_main_candidates(name, ".pl"))
    kwargs = dx_language_kwargs(kwargs, PERL_COMPATIBLE_WITH)
    upstream = dict(kwargs, main = main)
    dx_wrap_test(name, _perl_test, _perl_forward_test, srcs, checks = PERL_CHECKS, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = declare_program_check(name, dict(upstream, srcs = srcs, tags = dx_without_resource_tags(kwargs.get("tags")), testonly = True)) | {"deps": kwargs.get("deps", [])}, quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

_perl_benchmark_lib = dx_private_dep_rule(
    Label("//perl/private:bench"),
    [PerlInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
    "Provides the DxBench module perl_bench requires.",
)

def perl_bench(name, *, srcs = None, main = None, deps = None, tags = None, **kwargs):
    """A perl_test run by dx bench: scripts call DxBench::run_benchmarks, which times them with core Benchmark and writes dx-bench.json."""
    main = dx_infer_main("perl_bench", name, main, srcs, dx_main_candidates(name, ".pl"))
    dx_lib_bench_test(name, _perl_benchmark_lib, perl_test, dict(kwargs, srcs = srcs, main = main, deps = deps), tags = tags)
