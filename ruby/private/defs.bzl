"""Minimal Ruby wrappers."""

load("@rules_ruby//ruby:defs.bzl", _rb_binary = "rb_binary", _rb_library = "rb_library", _rb_test = "rb_test")
load("@rules_ruby//ruby/private:providers.bzl", "RubyFilesInfo")
load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates", "dx_srcs_with")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:platform_key.bzl", "only_on", "path_list_separator", "target_is_windows", "windows_os_attr")
load("//core:wrapper.bzl", "dx_dict", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_list", "dx_run_environment", "dx_upstream_tags", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//ruby/private:load_path.bzl", "ruby_load_path_toolchain", "ruby_program_srcs")
load("//ruby/private/coverage:pins.bzl", "RUBY_BENCH_GEMS", "RUBY_BENCH_REPOSITORY", "RUBY_COVERAGE_GEMS", "RUBY_FUZZ_REPOSITORY", "gem_dir")
load("//ruby/private/fuzz:entry.bzl", "ruby_fuzz_entry")
load("//ruby/private/quality:checks.bzl", "RUBY_CHECKS", "RUBY_PROGRAM_SPECS", "RUBY_SOURCE_SPECS")
load("//tools/docs/ruby:aspect.bzl", "RUBY_DOCS_ATTRS", "ruby_library_docs")

visibility(["//ruby", "//ruby/tests"])

_DX_RUBY_LIBRARY_PROVIDES = [
    RubyFilesInfo,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_DX_RUBY_SOURCE_EXTS = [".rb"]

_DX_RUBY_FILE_EXTS = [".gemspec", ".rake", ".rb", ".ru"]

_RUBY = dx_language_spec(what = "ruby_*", quality_specs = RUBY_SOURCE_SPECS, allow_files = _DX_RUBY_SOURCE_EXTS)

def _validate_program(ctx):
    for src in ctx.attr.srcs:
        files = src[DefaultInfo].files.to_list()
        if not [f for f in files if not f.extension or "." + f.extension in _DX_RUBY_FILE_EXTS]:
            fail("{}: {} is not a Ruby file; list files that end in {} or have no extension.".format(ctx.label, src.label, ", ".join(_DX_RUBY_FILE_EXTS)))

_RUBY_PROGRAM = dx_language_spec(what = "ruby_*", quality_specs = RUBY_PROGRAM_SPECS, allow_files = True, validate = _validate_program)

_ruby_library_forward = dx_library_forward_rule(
    _RUBY_PROGRAM,
    dx_forward_spec(
        provides = _DX_RUBY_LIBRARY_PROVIDES,
        required_providers = [(RubyFilesInfo, "RubyFilesInfo")],
        upstream_providers = [[RubyFilesInfo]],
        extra_attrs = RUBY_DOCS_ATTRS,
        runtime = "besteffort",
        instrument_srcs = True,
    ),
)

def _ruby_run_environment(upstream, environment = {}):
    """Returns the environment of upstream without RUBYLIB, whose value only the launcher script can read, plus environment."""
    info = upstream[RunEnvironmentInfo]
    kept = {key: value for key, value in info.environment.items() if key != "RUBYLIB"}
    return RunEnvironmentInfo(environment = kept | environment, inherited_environment = info.inherited_environment)

def _ruby_binary_environment(_ctx, upstream):
    return [_ruby_run_environment(upstream)]

_ruby_forward_binary = dx_executable_forward_rule(
    _RUBY_PROGRAM,
    "executable",
    dx_forward_spec(
        upstream_providers = [[RubyFilesInfo]],
        required_providers = [(RubyFilesInfo, "RubyFilesInfo")],
        extra_providers = _ruby_binary_environment,
    ),
)

def ruby_coverage_lib_dirs(short_paths):
    """Returns the runfiles-relative lib dir of each pinned SimpleCov gem, in pin order."""
    dirs = []
    for gem in RUBY_COVERAGE_GEMS:
        suffix = "/" + gem_dir(gem) + "/lib/" + gem.entry
        found = [p for p in short_paths if p.endswith(suffix)]
        if not found:
            fail("ruby coverage: no " + gem_dir(gem) + "/lib/" + gem.entry + " in the pinned gems")
        dirs.append(found[0][:-len("/" + gem.entry)])
    return dirs

def _ruby_test_rubyopt(ctx, upstream, preload = []):
    """Returns RUBYOPT with the test preloads required by path, so that a test with its own RUBYLIB finds them, then preload, then the options of the target."""
    environment = dx_run_environment(ctx, upstream[RunEnvironmentInfo]).environment
    paths = [file.short_path for file in ctx.files._ruby_test_preloads]
    options = ["-r" + (path if path.startswith("../") else "./" + path) for path in paths] + preload
    if environment.get("RUBYOPT"):
        options.append(environment["RUBYOPT"])
    return " ".join(options)

def _ruby_test_preload_runfiles(ctx):
    return ctx.runfiles(files = ctx.files._ruby_test_preloads)

def _ruby_test_preload_environment(ctx, upstream):
    """Preloads the test files outside coverage; _ruby_test_coverage sets the environment under coverage."""
    if ctx.configuration.coverage_enabled:
        return []
    rubyopt = _ruby_test_rubyopt(ctx, upstream)
    return [_ruby_run_environment(upstream, {"RUBYOPT": rubyopt})]

def _ruby_test_coverage(ctx, upstream):
    """Puts the pinned SimpleCov gems and the coverage path mapper on the load path of the test and its child Rubies."""
    gems = ctx.files._ruby_coverage_gems
    mapper = ctx.file._ruby_coverage_paths
    sep = path_list_separator(target_is_windows(ctx))
    dirs = ruby_coverage_lib_dirs([f.short_path for f in gems]) + [mapper.short_path.rpartition("/")[0]]
    rubyopt = _ruby_test_rubyopt(ctx, upstream, ["-r" + mapper.basename.removesuffix(".rb")])
    own_lib = dx_run_environment(ctx, None).environment.get("RUBYLIB")
    if own_lib:
        dirs.append(own_lib)
    return struct(
        instrumented = coverage_common.instrumented_files_info(
            ctx,
            source_attributes = ["srcs"],
            dependency_attributes = ["upstream"],
        ),
        env = _ruby_run_environment(upstream, {"RUBYLIB": sep.join(dirs), "RUBYOPT": rubyopt}),
        runfiles = ctx.runfiles(files = gems + [mapper]),
    )

def _ruby_test_validate(ctx):
    """Rejects an RSpec file as inferred main: Ruby alone loads it, runs no example and exits 0."""
    specs = [f.basename for f in ctx.files.inferred_main if f.basename.endswith("_spec.rb")]
    if specs:
        source = ctx.attr.inferred_main.label.name
        fail("{}: runs {} without RSpec; set srcs = [\"{}\"], main = \"@gems//bin:rspec\" and args = [\"$(rootpath {})\"], or set main to the file that runs the tests.".format(ctx.label, specs[0], source, source))

_ruby_forward_test = dx_executable_forward_rule(
    _RUBY,
    "test",
    dx_forward_spec(
        upstream_providers = [[RubyFilesInfo]],
        extra_attrs = dx_lcov_merger_attr() | {
            "inferred_main": attr.label(allow_files = True, doc = "The file run when main is unset; a *_spec.rb is refused."),
            "_ruby_coverage_gems": attr.label(default = Label("//ruby/private/coverage:gems")),
            "_ruby_coverage_paths": attr.label(default = Label("//ruby/private:rules_dx_coverage_paths.rb"), allow_single_file = True),
            "_ruby_test_preloads": attr.label_list(
                default = [
                    Label("//ruby/private:rules_dx_runfiles_paths.rb"),
                    Label("//ruby/private:rules_dx_empty_suite.rb"),
                    Label("//ruby/private:rules_dx_strict_warnings.rb"),
                ],
                allow_files = True,
            ),
            "_windows_os": windows_os_attr(),
        },
        required_providers = [(RubyFilesInfo, "RubyFilesInfo")],
        coverage_providers = _ruby_test_coverage,
        coverage_runfiles = _ruby_test_preload_runfiles,
        extra_providers = _ruby_test_preload_environment,
        composed_env = ["RUBYLIB", "RUBYOPT"],
        validate = _ruby_test_validate,
    ),
)

def ruby_library(name, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over rb_library; takes .rb, .gemspec, .rake and .ru srcs, Gemfile and Rakefile."""
    upstream = kwargs
    loaded = srcs
    if type(srcs) == type([]):
        loaded = [src for src in srcs if not _is_ruby_task_file(src)]
        tasks = [src for src in srcs if _is_ruby_task_file(src)]
        if tasks:
            upstream = dict(kwargs, data = dx_list(kwargs.get("data")) + tasks)
    dx_wrap(name, _rb_library, _ruby_library_forward, loaded, checks = RUBY_CHECKS, outputs = {"docs": ruby_library_docs}, visibility = visibility, upstream_kwargs = upstream, quality_srcs = srcs, **kwargs)

def _is_ruby_task_file(src):
    name = str(src).split(":")[-1].split("/")[-1]
    return name == "Rakefile" or name.endswith((".rake", ".ru"))

def _with_load_path(name, srcs, kwargs):
    """Declares the toolchain that puts the lib folders on the load path, and returns kwargs with it."""
    ruby_load_path_toolchain(
        name = name + "_upstream_ruby",
        srcs = srcs,
        tags = dx_upstream_tags(kwargs.get("tags")),
        visibility = ["//visibility:private"],
        **dx_pick_kwargs(kwargs, ("deps", "exec_compatible_with", "ruby", "target_compatible_with", "testonly")),
    )
    return dict(kwargs, ruby = name + "_upstream_ruby")

def _ruby_files(srcs):
    """Returns srcs without the scripts that have no extension, which rb_binary only takes as data."""
    if type(srcs) != "list":
        return srcs
    return [src for src in srcs if "." in str(src).rsplit("/", 1)[-1].rsplit(":", 1)[-1]]

def ruby_binary(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Minimal wrapper over rb_binary. main is name.rb, else the single src; it is linted unless it is an external label."""
    main = dx_infer_main("ruby_binary", name, main, srcs, dx_main_candidates(name, ".rb"))
    ruby = _ruby_files(srcs)
    upstream = dict(_with_load_path(name, srcs, kwargs), main = main)
    if ruby != srcs:
        other = [src for src in srcs if src not in ruby]
        upstream["data"] = dx_list(upstream.get("data")) + other
        ruby_program_srcs(name = name + "_upstream_srcs", srcs = other, tags = dx_upstream_tags(kwargs.get("tags")), visibility = ["//visibility:private"], **dx_pick_kwargs(kwargs, ("target_compatible_with", "testonly")))
        upstream["deps"] = dx_list(upstream.get("deps")) + [name + "_upstream_srcs"]
    dx_wrap_binary(name, _rb_binary, _ruby_forward_binary, ruby, checks = RUBY_CHECKS, visibility = visibility, upstream_kwargs = upstream, quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

def ruby_test(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Minimal wrapper over rb_test. main is name.rb, else the single src; set it to the RSpec bin for a *_spec.rb. It is linted unless it is an external label."""
    inferred = dx_infer_main("ruby_test", name, main, srcs, dx_main_candidates(name, ".rb"))
    forward = {"inferred_main": inferred} if main == None else None
    dx_wrap_test(name, _rb_test, _ruby_forward_test, srcs, checks = RUBY_CHECKS, visibility = visibility, upstream_kwargs = dict(_with_load_path(name, srcs, dict(kwargs, testonly = True)), main = inferred), extra_forward_kwargs = forward, quality_srcs = dx_entry_quality_srcs(inferred, srcs), **kwargs)

_RUBY_BENCH_IPS = Label("@%s//:%s/lib/%s" % (RUBY_BENCH_REPOSITORY, gem_dir(RUBY_BENCH_GEMS[0]), RUBY_BENCH_GEMS[0].entry))

def ruby_bench(name, *, srcs = None, main = None, data = None, env = None, tags = None, **kwargs):
    """A ruby_test run by dx bench: `main` calls DxBench.run with a benchmark-ips block, which writes dx-bench.json. main is name.rb, else the single src."""
    main = dx_infer_main("ruby_bench", name, main, srcs, dx_main_candidates(name, ".rb"))
    ips = _RUBY_BENCH_IPS
    ruby_test(
        name = name,
        srcs = dx_srcs_with(srcs, main) + [Label("//ruby/private:bench_main.rb")],
        main = Label("//ruby/private:bench_main.rb"),
        data = dx_list(data) + [ips, Label("@%s//:lib" % RUBY_BENCH_REPOSITORY)],
        env = dx_dict(env) | {
            "DX_BENCH_IPS": "$(rlocationpath %s)" % ips,
            "DX_BENCH_SCRIPT": "$(rlocationpath %s)" % main,
        },
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs),
    )

_CRUZZY = Label("//ruby/private/fuzz:cruzzy")

def _ruby_fuzz_program(name, *, harness_file, deps, visibility = None, **kwargs):
    entry = name + "_entry"
    ruby_fuzz_entry(
        name = entry,
        harness = harness_file,
        out = entry + ".rb",
        tags = dx_upstream_tags(kwargs.get("tags")),
        testonly = True,
        visibility = ["//visibility:private"],
    )
    upstream = dict(
        kwargs,
        deps = deps,
        data = [harness_file, ":" + entry + ".rb", Label("//ruby/private/fuzz:driver.rb"), _CRUZZY, Label("@%s//:lib" % RUBY_FUZZ_REPOSITORY)],
    )
    dx_wrap_binary(name, _rb_binary, _ruby_forward_binary, None, checks = RUBY_CHECKS, visibility = visibility, upstream_kwargs = dict(_with_load_path(name, None, upstream), main = ":" + entry + ".rb"), quality_srcs = [], **kwargs)

def ruby_fuzz_test(name, *, srcs = None, main = None, tags = None, visibility = None, **kwargs):
    """Fuzzes the Ruby harness in main with Ruzzy under dx fuzz. main is name.rb, else the single src, and calls Ruzzy.fuzz."""
    main = dx_infer_main("ruby_fuzz_test", name, main, srcs, dx_main_candidates(name, ".rb"))
    sources = dx_srcs_with(srcs, main)
    library = {"srcs": sources, "deps": (kwargs.get("deps") or []) + [Label("//ruby/private/fuzz")]}
    dx_fuzz_test(
        name,
        ruby_library,
        library,
        tags = tags,
        visibility = visibility,
        fuzz_rule = _ruby_fuzz_program,
        fuzz_kwargs = {"deps": [":" + name + "_bin"], "harness_file": main},
        compatible_with = only_on([Label("@platforms//os:linux")]),
        **kwargs,
    )
