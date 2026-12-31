"""Shared wrapper-forwarder plumbing for language rules."""

load("//cli/launcher:defs.bzl", "native_launch_descriptor_path")
load("//core:coverage_tools.bzl", "coverage_tool_attrs", "coverage_tools_initializer")
load("//core:outputs.bzl", "DX_CHECK_OWN_TAGS", "DX_UPSTREAM_TAG", "dx_output_tags", "dx_pick_kwargs")
load("//core:platform.bzl", "LIBRARY_MIN_OS_SUFFIX", "LIBRARY_PLATFORMS_ATTRS", "PLATFORMS_ATTRS", "check_library_min_os", "moved_platform_transition")
load("//core:resources.bzl", "dx_test_execution_info", "dx_test_resources", "dx_without_cpu_tags", "dx_without_resource_tags")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:test_runner.bzl", "TEST_RUNNER_COMPATIBLE_WITH", "dx_test_runner", "dx_test_runner_error")
load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "coreutils_copy")
load("//core/exec:binary_check.bzl", "binary_check")
load("//core/quality:adapters.bzl", "REAL_ADAPTERS")
load("//core/quality:pipeline.bzl", "HAS_CHECKS_TAG", "UPSTREAM_SKIP_PREFIX", "skipped_linters", "upstream_tags")
load("//core/quality:sources.bzl", "CAPABILITIES", "LINKS_ATTRS", "QualitySourcesInfo", "SCHEMAS_ATTRS", "links_error", "public_dir_error", "quality_sources_info", "single_target", "site_root_error", "spec_source_files")
load("//deploy/private:sbom.bzl", "dx_sbom")
load("//platforms/private:min_os.bzl", "min_os_kwargs")
load("//platforms/private:target.bzl", "platforms_kwargs")

visibility("public")

DX_EXEC_PROVIDES = [DefaultInfo, QualitySourcesInfo]

def dx_forwarded_runtime_providers(upstream, what):
    """Forwards the upstream runtime providers every wrapper preserves."""
    out = []
    if InstrumentedFilesInfo not in upstream:
        fail(what + ": upstream target has no InstrumentedFilesInfo: " + str(upstream.label))
    out.append(upstream[InstrumentedFilesInfo])
    if OutputGroupInfo in upstream:
        out.append(upstream[OutputGroupInfo])
    if RunEnvironmentInfo in upstream:
        out.append(upstream[RunEnvironmentInfo])
    return out

def dx_forwarded_quiet(upstream, providers):
    """Forwards the upstream providers that are present."""
    return [upstream[p] for p in providers if p in upstream]

def dx_private_dep_rule(dep, providers, doc):
    """Creates a rule whose targets forward the providers of dep, reached through a private attribute."""

    def _impl(ctx):
        upstream = ctx.attr._dep

        return [
            DefaultInfo(files = upstream[DefaultInfo].files, runfiles = upstream[DefaultInfo].default_runfiles) if p == DefaultInfo else upstream[p]
            for p in providers
            if p in upstream
        ]

    return rule(
        implementation = _impl,
        doc = doc,
        attrs = {"_dep": attr.label(default = dep)},
    )

def dx_preserved_providers(upstream, required, what):
    """Returns the required upstream provider instances, failing when absent."""
    out = []
    for item in required:
        provider = item[0]
        name = item[1]
        if provider not in upstream:
            fail(what + ": upstream target has no " + name + ": " + str(upstream.label))
        out.append(upstream[provider])
    return out

_DX_TEST_FORWARDER_EXEC_GROUPS = ("test",)

def _dx_test_exec_group_keys(groups):
    """Keeps only the exec group keys a test forwarder declares."""
    kept = {key: groups[key] for key in _DX_TEST_FORWARDER_EXEC_GROUPS if key in groups}
    return kept if kept else None

def _dx_test_exec_properties(props):
    """Keeps unprefixed and forwarder exec group prefixed exec_properties."""
    kept = {
        key: value
        for key, value in props.items()
        if "." not in key or key.split(".", 1)[0] in _DX_TEST_FORWARDER_EXEC_GROUPS
    }
    return kept if kept else None

_RUN_ENV_KEYS = ("env", "env_inherit")

def _drop_run_env(out):
    for key in _RUN_ENV_KEYS:
        out.pop(key, None)

def _run_kwargs(kwargs):
    """Returns args, env and env_inherit, plus data and toolchains only when args or env is set."""
    out = dx_pick_kwargs(kwargs, ("args",) + _RUN_ENV_KEYS)
    if "args" in out or "env" in out:
        out.update(dx_pick_kwargs(kwargs, ("data", "toolchains")))
    return out

def dx_testonly_rejection(kwargs):
    """Returns the rejection for testonly = False on a target that is always testonly, or None."""
    if kwargs.get("testonly") == False:
        return "testonly = False has no effect: a test, fuzz or bench target is always testonly. Remove it."
    return None

def dx_forwarded_test_kwargs(kwargs):
    """Extracts the standard test attributes a test forwarder preserves."""
    rejection = dx_testonly_rejection(kwargs)
    if rejection != None:
        fail(rejection)
    out = dx_pick_kwargs(kwargs, ("deprecation", "tags", "timeout", "shard_count", "size", "local", "exec_compatible_with", "flaky")) | _run_kwargs(kwargs)
    if kwargs.get("exec_properties", None) != None:
        props = _dx_test_exec_properties(kwargs["exec_properties"])
        if props != None:
            out["exec_properties"] = props
    if kwargs.get("exec_group_compatible_with", None) != None:
        groups = _dx_test_exec_group_keys(kwargs["exec_group_compatible_with"])
        if groups != None:
            out["exec_group_compatible_with"] = groups
    return out

def dx_quality_sources(files, specs, label):
    """Builds QualitySourcesInfo for direct wrapper sources, skipping generated files."""
    buckets = {}
    order = []
    for spec in specs:
        key = spec[0]
        matched = spec_source_files(spec[3] if len(spec) > 3 else files, spec)
        if key not in buckets:
            buckets[key] = []
            order.append(key)
        buckets[key].extend(matched)
    return quality_sources_info({key: buckets[key] for key in order}, label)

def dx_symlink_executable_name(name, upstream_executable):
    """Maps one forwarder output name to the upstream's own filename suffix, or keeps the upstream's filename when it was built in <name>_upstream/."""
    basename = upstream_executable.basename
    if upstream_executable.dirname.endswith("/" + name + "_upstream"):
        directory, separator, _ = name.rpartition("/")
        return directory + separator + basename
    prefix = name + "_upstream"
    if basename.startswith(prefix):
        rest = basename[len(prefix):]
        if rest == "" or rest.startswith("."):
            return name + rest
    dot = basename.rfind(".")
    if dot > 0:
        return name + basename[dot:]
    return name

def dx_symlink_executable(ctx, target_file, directory = ""):
    """Symlinks one upstream executable under the forwarder's own name, or copies it into directory when set."""
    link = ctx.actions.declare_file(
        directory + dx_symlink_executable_name(ctx.label.name, target_file),
    )
    if not directory:
        ctx.actions.symlink(output = link, target_file = target_file, is_executable = True)
        return link
    coreutils_copy(ctx, target_file, link, "DxCopyExecutable")
    return link

def dx_upstream(ctx):
    """Returns the upstream target, unwrapping a transitioned attribute."""
    return single_target(ctx.attr.upstream)

def dx_upstream_executable(upstream, what, allow_file = False):
    """Returns the executable of upstream, or with allow_file its only file when it has no executable."""
    info = upstream[DefaultInfo]
    if info.files_to_run.executable != None:
        return info.files_to_run.executable
    if not allow_file:
        fail(what + ": upstream target has no executable: " + str(upstream.label))
    files = info.files.to_list()
    if len(files) != 1:
        fail("%s: upstream %s has no executable and %d files; want an executable target or a single executable file" % (what, upstream.label, len(files)))
    return files[0]

def dx_runtime_dlls_attr():
    """Returns the attribute dx_runtime_dlls() reads."""
    return {
        "runtime_dlls": attr.label_list(
            doc = "Shared libraries symlinked next to the executable, such as the Swift runtime DLLs of a linked swift_library.",
            allow_files = [".dll"],
        ),
    }

def dx_runtime_dlls(ctx):
    """Returns the runtime_dlls files, failing when two would land on the same name next to the executable."""
    seen = {}
    for dll in ctx.files.runtime_dlls:
        if dll.basename in seen:
            fail("runtime_dlls: {} and {} share the basename {}".format(seen[dll.basename].path, dll.path, dll.basename))
        seen[dll.basename] = dll
    return seen.values()

def dx_upstream_dlls(ctx):
    """Returns the DLLs rules_cc put next to an upstream executable built in another configuration, for the forwarder to link next to its copy."""
    upstream = dx_upstream(ctx)
    executable = upstream[DefaultInfo].files_to_run.executable
    directory = "/".join([part for part in [ctx.bin_dir.path, ctx.label.workspace_root, ctx.label.package] if part])
    if executable.dirname == directory:
        return []
    return [
        file
        for file in upstream[DefaultInfo].default_runfiles.files.to_list()
        if file.extension == "dll" and file.dirname == executable.dirname
    ]

def dx_symlink_with_siblings(ctx, executable, sibling_files):
    """Links executable under the forwarder's own name, or copies it with sibling_files, each a File or a (path, File), symlinked next to the copy, and returns it and the siblings."""
    directory = ctx.label.name + ".siblings/" if sibling_files else ""
    link = dx_symlink_executable(ctx, executable, directory)
    siblings = []
    for sibling in sibling_files:
        path, file = sibling if type(sibling) == "tuple" else (sibling.basename, sibling)
        copy = ctx.actions.declare_file(directory + path)
        ctx.actions.symlink(output = copy, target_file = file)
        siblings.append(copy)
    return link, siblings

def dx_symlink_default_info(ctx, what, extra_runfiles = None, executable = None, sibling_files = [], allow_file = False, keep_upstream_files = False):
    """Builds the executable DefaultInfo symlinking the upstream binary, or with allow_file its only file, or a replacement executable, with sibling_files symlinked next to it, and with keep_upstream_files the other upstream files."""
    upstream = dx_upstream(ctx)
    exe = dx_upstream_executable(upstream, what, allow_file)
    link, siblings = dx_symlink_with_siblings(ctx, executable if executable != None else exe, sibling_files)
    merged = [upstream[DefaultInfo].default_runfiles] + [dep[DefaultInfo].default_runfiles for dep in getattr(ctx.attr, "data", [])]
    if extra_runfiles != None:
        merged.append(extra_runfiles)
    runfiles = ctx.runfiles(files = [link] + siblings + getattr(ctx.files, "data", [])).merge_all(merged)
    kept = [f for f in upstream[DefaultInfo].files.to_list() if f != exe] if keep_upstream_files else []
    return DefaultInfo(
        executable = link,
        files = depset([link] + kept),
        runfiles = runfiles,
    )

def _dx_launched_default_info(ctx, binary_info, launcher):
    """Returns DefaultInfo running launcher's executable, with the binary of binary_info in its files and runfiles."""
    launcher_exe = launcher.files_to_run.executable
    launcher_link = ctx.actions.declare_file(ctx.label.name + ".launcher/" + dx_symlink_executable_name(ctx.label.name, launcher_exe))
    ctx.actions.symlink(output = launcher_link, target_file = launcher_exe, is_executable = True)
    launcher_files = [launcher_link]
    descriptor = getattr(launcher, "descriptor", None)
    if descriptor != None:
        descriptor_link = ctx.actions.declare_file(native_launch_descriptor_path(launcher_link.basename), sibling = launcher_link)
        ctx.actions.symlink(output = descriptor_link, target_file = descriptor)
        launcher_files.append(descriptor_link)
    return DefaultInfo(
        executable = launcher_link,
        files = depset([launcher_link], transitive = [binary_info.files]),
        runfiles = binary_info.default_runfiles.merge(ctx.runfiles(files = launcher_files).merge(launcher.default_runfiles)),
    )

def dx_lcov_merger_attr():
    """Returns the coverage _lcov_merger attribute for test forwarders."""
    return {
        "_lcov_merger": attr.label(
            default = configuration_field(fragment = "coverage", name = "output_generator"),
            executable = True,
            cfg = "exec",
        ),
    }

DxProfileToolsInfo = provider(
    doc = "The LLVM tools that read the coverage profiles one executable writes, when it carries another LLVM's profile runtime than the cc toolchain's.",
    fields = {
        "executable": "The executable File that writes the profiles.",
        "llvm_cov": "The llvm-cov executable File.",
        "llvm_profdata": "The llvm-profdata executable File.",
        "runfiles": "The runfiles both tools need.",
    },
)

DxDataCoverageInfo = provider(
    doc = "Coverage files of the data deps of one test.",
    fields = {
        "instrumented_files": "Depset of instrumented source files.",
        "metadata_files": "Depset of coverage metadata files.",
        "profiled": "List of the DxProfileToolsInfo of each data dep that has one.",
    },
)

def dx_data_coverage_info(data):
    """Returns the DxDataCoverageInfo of the data targets."""
    infos = [dep[InstrumentedFilesInfo] for dep in data if InstrumentedFilesInfo in dep]
    return DxDataCoverageInfo(
        instrumented_files = depset(transitive = [info.instrumented_files for info in infos]),
        metadata_files = depset(transitive = [info.metadata_files for info in infos]),
        profiled = [dep[DxProfileToolsInfo] for dep in data if DxProfileToolsInfo in dep],
    )

def _dx_data_coverage_aspect_impl(_target, ctx):
    return [dx_data_coverage_info(getattr(ctx.rule.attr, "data", []))]

dx_data_coverage_aspect = aspect(
    implementation = _dx_data_coverage_aspect_impl,
    doc = "Collects coverage files of a test's data deps.",
)

def dx_forward_data_attr(cfg = None):
    """Returns the data attribute forwarders use to expand args, built in cfg so it matches the upstream data."""
    kwargs = {"cfg": cfg} if cfg != None else {}
    return {"data": attr.label_list(
        doc = "Runtime data files made available to the wrapped target.",
        allow_files = True,
        **kwargs,
    )}

def dx_forward_attrs(allow_files, upstream_providers, extra_attrs = None, upstream_cfg = None, upstream_aspects = None, upstream_allow_files = False):
    """Builds the common srcs/upstream attribute dict for forwarders."""
    upstream_attr_kwargs = {
        "mandatory": True,
    }
    if upstream_allow_files:
        upstream_attr_kwargs["allow_files"] = True
    if upstream_aspects != None:
        upstream_attr_kwargs["aspects"] = upstream_aspects
    if upstream_cfg != None:
        upstream_attr_kwargs["cfg"] = upstream_cfg
    if upstream_providers != None:
        upstream_attr_kwargs["providers"] = upstream_providers
    attrs = {
        "srcs": attr.label_list(
            doc = "Source files the wrapper reports to quality checks.",
            allow_files = allow_files,
        ),
        "upstream": attr.label(
            doc = "Wrapped upstream target whose providers are forwarded.",
            **upstream_attr_kwargs,
        ),
    }
    if extra_attrs:
        attrs.update(extra_attrs)
    return attrs

def _dx_quality_files(ctx, extra_quality_attrs):
    files = list(ctx.files.srcs)
    for name in extra_quality_attrs or []:
        files.extend(getattr(ctx.files, name, []))
    return files

def _dx_runtime_providers(ctx, upstream, what, runtime, extra_quality_attrs = None, instrument_srcs = False):
    if runtime == "mandatory":
        return dx_forwarded_runtime_providers(upstream, what)
    elif runtime == "besteffort":
        out = []
        if InstrumentedFilesInfo in upstream and not instrument_srcs:
            out.append(upstream[InstrumentedFilesInfo])
        else:
            src_attrs = ["srcs"] + ([] if instrument_srcs else list(extra_quality_attrs or []))
            out.append(coverage_common.instrumented_files_info(
                ctx,
                source_attributes = src_attrs if getattr(ctx.attr, "instrument_coverage", True) else [],
                dependency_attributes = [name for name in ["upstream", "deps"] if hasattr(ctx.attr, name)],
            ))
        if OutputGroupInfo in upstream:
            out.append(upstream[OutputGroupInfo])
        if RunEnvironmentInfo in upstream:
            out.append(upstream[RunEnvironmentInfo])
        return out
    else:
        fail("dx wrapper: unknown runtime '" + runtime + "': want \"mandatory\" or \"besteffort\"")

def dx_language_spec(what, quality_specs, allow_files, toolchains = [], validate = None, wasm = False):
    """Returns the struct of facts shared by every forward rule of one language. wasm says that the language builds for the WebAssembly platforms."""
    return struct(what = what, quality_specs = quality_specs, allow_files = allow_files, toolchains = toolchains, validate = validate, wasm = wasm)

def dx_forward_spec(
        *,
        provides = DX_EXEC_PROVIDES,
        required_providers = [],
        upstream_providers = None,
        quiet_providers = [],
        extra_providers = None,
        extra_attrs = None,
        extra_quality_attrs = None,
        runtime = None,
        instrument_srcs = False,
        upstream_cfg = None,
        upstream_aspects = None,
        upstream_allow_files = False,
        toolchains = [],
        validate = None,
        coverage_runfiles = None,
        coverage_providers = None,
        coverage_tools = None,
        cfg = None,
        sibling_files = None,
        launcher = None,
        composed_env = [],
        keep_upstream_files = False):
    """Returns the per-rule facts of one forward rule, shared by dx_library_forward_rule and dx_executable_forward_rule."""
    return struct(
        provides = provides,
        required_providers = required_providers,
        upstream_providers = upstream_providers,
        quiet_providers = quiet_providers,
        extra_providers = extra_providers,
        extra_attrs = extra_attrs,
        extra_quality_attrs = extra_quality_attrs,
        runtime = runtime,
        instrument_srcs = instrument_srcs,
        upstream_cfg = upstream_cfg,
        upstream_aspects = upstream_aspects,
        upstream_allow_files = upstream_allow_files,
        toolchains = toolchains,
        validate = validate,
        coverage_runfiles = coverage_runfiles,
        coverage_providers = coverage_providers,
        coverage_tools = coverage_tools or {},
        cfg = cfg,
        sibling_files = sibling_files,
        launcher = launcher,
        composed_env = composed_env,
        keep_upstream_files = keep_upstream_files,
    )

_DX_LIBRARY_ONLY_FIELDS = ["instrument_srcs"]
_DX_EXECUTABLE_ONLY_FIELDS = ["upstream_allow_files", "coverage_runfiles", "coverage_providers", "coverage_tools", "sibling_files", "launcher", "composed_env"]

def dx_forward_spec_error(spec, kind):
    """Returns why spec cannot build a forward rule of kind ("library", "executable" or "test"), or "" when it can."""
    if spec.runtime not in [None, "mandatory", "besteffort"]:
        return "dx wrapper: unknown runtime '" + spec.runtime + "': want \"mandatory\" or \"besteffort\""
    rejected = _DX_EXECUTABLE_ONLY_FIELDS if kind == "library" else _DX_LIBRARY_ONLY_FIELDS
    for field in rejected:
        if getattr(spec, field) not in [None, [], {}, False]:
            return "dx_forward_spec: " + field + " does not apply to " + kind + " rules"
    return ""

def _dx_validate(language, validate, ctx):
    if language.validate:
        language.validate(ctx)
    if validate:
        validate(ctx)

def _dx_forward_rule_attrs(language, spec, platforms_attrs):
    attrs = dx_forward_attrs(
        allow_files = language.allow_files,
        upstream_providers = spec.upstream_providers,
        extra_attrs = spec.extra_attrs,
        upstream_cfg = spec.upstream_cfg,
        upstream_aspects = spec.upstream_aspects,
        upstream_allow_files = spec.upstream_allow_files,
    )
    attrs.update(platforms_attrs)
    attrs["_wasm"] = attr.bool(default = language.wasm)
    return attrs

def dx_library_forward_rule(language, spec):
    """Creates the public forwarding rule for one library wrapper from a dx_forward_spec."""
    error = dx_forward_spec_error(spec, "library")
    if error:
        fail(error)
    what = language.what
    quality_specs = language.quality_specs
    runtime = spec.runtime or "mandatory"
    validate = spec.validate
    required_providers = spec.required_providers
    quiet_providers = spec.quiet_providers
    extra_quality_attrs = spec.extra_quality_attrs
    instrument_srcs = spec.instrument_srcs
    extra_providers = spec.extra_providers

    def _impl(ctx):
        check_library_min_os(ctx)
        _dx_validate(language, validate, ctx)
        upstream = dx_upstream(ctx)
        return (
            dx_preserved_providers(upstream, required_providers, what) +
            dx_forwarded_quiet(upstream, quiet_providers) +
            [upstream[DefaultInfo]] +
            _dx_runtime_providers(ctx, upstream, what, runtime, extra_quality_attrs, instrument_srcs) +
            [dx_quality_sources(_dx_quality_files(ctx, extra_quality_attrs), quality_specs, str(ctx.label))] +
            (extra_providers(ctx, upstream) if extra_providers else [])
        )

    return rule(
        implementation = _impl,
        doc = "Forwards one " + what + " target with dx quality sources.",
        cfg = spec.cfg or moved_platform_transition(library = True),
        provides = spec.provides,
        attrs = _dx_forward_rule_attrs(language, spec, LIBRARY_PLATFORMS_ATTRS),
        toolchains = language.toolchains + spec.toolchains,
    )

def _dx_coverage_runtime_providers(ctx, upstream, what, runtime, extra_quality_attrs, coverage):
    if coverage == None:
        return _dx_runtime_providers(ctx, upstream, what, runtime, extra_quality_attrs)
    out = [coverage.instrumented, coverage.env]
    if OutputGroupInfo in upstream:
        out.append(upstream[OutputGroupInfo])
    return out

def dx_run_env_attrs():
    """Returns the env and env_inherit attributes of a test or executable forwarder."""
    return {
        "env": attr.string_dict(doc = "Environment variables set when the target runs. Values expand $(execpath) and the other location variables over data, and make variables over toolchains."),
        "env_inherit": attr.string_list(doc = "Environment variable names passed through from the caller."),
    }

def dx_test_resources_attr():
    """Returns the test_resources attribute: what the test action alone reserves."""
    return {"test_resources": attr.string_list(doc = "The resources:<name>:<amount> reservations of the test action. Build and quality actions of the target get none of them.")}

def dx_test_resources_execution_info(ctx):
    """Returns the testing.ExecutionInfo for ctx.attr.test_resources, or no provider."""
    return dx_test_execution_info(ctx.attr.test_resources)

def dx_test_resource_kwargs(kwargs):
    """Returns the kwargs of a test rule with its resource tags moved to the test_resources attribute."""
    resources = dx_test_resources(kwargs.get("size"), kwargs.get("tags"))
    out = dict(kwargs)
    if "tags" in out:
        out["tags"] = dx_without_resource_tags(out["tags"])
    if resources:
        out["test_resources"] = resources
    return out

def dx_merge_run_environment(upstream_env, upstream_inherited, env, inherited):
    """Returns the run environment: upstream values, then the wrapper's own env and env_inherit."""
    merged = dict(upstream_env)
    merged.update(env)
    names = list(upstream_inherited)
    names += [key for key in inherited if key not in names]
    return struct(environment = merged, inherited_environment = names)

def dx_run_environment(ctx, base_info):
    """Returns RunEnvironmentInfo with base_info (or None) plus the forwarder's env and env_inherit; fails when a test env sets LCOV_MERGER."""
    data = getattr(ctx.attr, "data", [])
    env = {
        key: ctx.expand_make_variables("env", ctx.expand_location(value, data), {})
        for key, value in getattr(ctx.attr, "env", {}).items()
    }
    out = dx_merge_run_environment(
        base_info.environment if base_info != None else {},
        base_info.inherited_environment if base_info != None else [],
        env,
        getattr(ctx.attr, "env_inherit", []),
    )
    if hasattr(ctx.attr, "_lcov_merger") and "LCOV_MERGER" in out.environment:
        fail("%s: env sets LCOV_MERGER, which replaces the LCOV merger path the coverage runner reads from the execroot; rename the variable" % ctx.label)
    return RunEnvironmentInfo(environment = out.environment, inherited_environment = out.inherited_environment)

def dx_with_validations(base, files):
    """Returns the OutputGroupInfo base (or None) with files added to its validation outputs."""
    groups = {name: getattr(base, name) for name in dir(base)} if base != None else {}
    groups["_validation"] = depset(files, transitive = [groups["_validation"]] if "_validation" in groups else [])
    return OutputGroupInfo(**groups)

def _dx_with_binary_check(ctx, providers, program):
    reports = binary_check(ctx, program)
    if not reports:
        return providers
    out = []
    base = None
    for provider in providers:
        if type(provider) == "OutputGroupInfo":
            base = provider
        else:
            out.append(provider)
    return out + [dx_with_validations(base, reports)]

def _dx_with_run_environment(ctx, providers, composed_env):
    out = []
    base = None
    for provider in providers:
        if type(provider) == "RunEnvironmentInfo":
            base = provider
        else:
            out.append(provider)
    run = dx_run_environment(ctx, base)
    composed = {key: base.environment[key] for key in composed_env if base != None and key in base.environment}
    return out + [RunEnvironmentInfo(environment = run.environment | composed, inherited_environment = run.inherited_environment)]

def _dx_launcher_environment(ctx, providers, binary):
    out = []
    env = {}
    inherited = []
    for provider in providers:
        if type(provider) == "RunEnvironmentInfo":
            env = dict(provider.environment)
            inherited = provider.inherited_environment
        else:
            out.append(provider)
    env["DX_TEST_BINARY"] = rlocation_path(ctx, binary)
    env["DX_COVERAGE_TEST_BINARY"] = binary.short_path
    return out + [RunEnvironmentInfo(environment = env, inherited_environment = inherited)]

def _dx_upstream_requirements(upstream):
    """Returns the execution requirements the upstream test asks for."""
    return upstream[testing.ExecutionInfo].requirements if testing.ExecutionInfo in upstream else {}

def dx_executable_forward_rule(language, kind, spec):
    """Creates the executable or test forwarding rule for one wrapper from a dx_forward_spec."""
    if kind != "executable" and kind != "test":
        fail("dx_executable_forward_rule: unknown kind '" + kind + "': want \"executable\" or \"test\"")
    error = dx_forward_spec_error(spec, kind)
    if error:
        fail(error)
    what = language.what
    quality_specs = language.quality_specs
    runtime = spec.runtime or "besteffort"
    validate = spec.validate
    required_providers = spec.required_providers
    quiet_providers = spec.quiet_providers
    extra_quality_attrs = spec.extra_quality_attrs
    coverage_runfiles = spec.coverage_runfiles
    coverage_providers = spec.coverage_providers
    extra_providers = spec.extra_providers
    sibling_files = spec.sibling_files
    cfg = spec.cfg or moved_platform_transition()
    launcher = spec.launcher
    composed_env = spec.composed_env

    def _impl(ctx):
        _dx_validate(language, validate, ctx)
        test_runner = dx_test_runner(ctx) if kind == "test" else None
        if test_runner != None:
            runner_error = dx_test_runner_error(ctx.attr.shard_count, ctx.configuration.coverage_enabled)
            if runner_error:
                fail("%s: %s" % (ctx.label, runner_error))
        upstream = dx_upstream(ctx)
        extra_runfiles = coverage_runfiles(ctx) if coverage_runfiles != None else None
        coverage = None
        if coverage_providers != None and ctx.configuration.coverage_enabled:
            coverage = coverage_providers(ctx, upstream)
        if coverage != None and coverage.runfiles != None:
            extra_runfiles = coverage.runfiles if extra_runfiles == None else extra_runfiles.merge(coverage.runfiles)
        coverage_executable = getattr(coverage, "executable", None) if coverage != None else None
        launcher_info = test_runner
        if launcher_info == None and launcher != None:
            launcher_info = launcher(ctx)
        if launcher_info != None and coverage_executable != None:
            fail(what + ": a launcher cannot replace a coverage executable: " + str(ctx.label))
        default_info = dx_symlink_default_info(ctx, what, extra_runfiles, coverage_executable, sibling_files(ctx) if sibling_files != None else [], spec.upstream_allow_files, spec.keep_upstream_files)
        binary = None
        if launcher_info != None:
            binary = default_info.files.to_list()[0]
            default_info = _dx_launched_default_info(ctx, default_info, launcher_info)
        providers = (
            [default_info] +
            dx_preserved_providers(upstream, required_providers, what) +
            dx_forwarded_quiet(upstream, quiet_providers) +
            _dx_coverage_runtime_providers(ctx, upstream, what, runtime, extra_quality_attrs, coverage) +
            [dx_quality_sources(_dx_quality_files(ctx, extra_quality_attrs), quality_specs, str(ctx.label))] +
            (extra_providers(ctx, upstream) if extra_providers else [])
        )
        if launcher_info != None:
            providers = _dx_launcher_environment(ctx, providers, binary)
        providers = _dx_with_run_environment(ctx, providers, composed_env)
        providers = _dx_with_binary_check(ctx, providers, dx_upstream_executable(upstream, what, spec.upstream_allow_files))
        if kind == "test":
            providers += dx_test_execution_info(ctx.attr.test_resources, _dx_upstream_requirements(upstream) | (test_runner.requirements if test_runner != None else {}))
        return providers

    attrs = _dx_forward_rule_attrs(language, spec, PLATFORMS_ATTRS)
    attrs.update(dx_forward_data_attr(spec.upstream_cfg))
    attrs.update(dx_run_env_attrs())
    if kind == "test":
        attrs.update(dx_test_resources_attr())
    attrs.update(coverage_tool_attrs(spec.coverage_tools))
    initializer = coverage_tools_initializer(spec.coverage_tools)
    toolchains = language.toolchains + spec.toolchains
    if sibling_files != None:
        toolchains = toolchains + [COREUTILS_TOOLCHAIN_TYPE]
    if kind == "executable":
        return rule(
            implementation = _impl,
            doc = "Forwards one " + what + " executable with dx quality sources.",
            executable = True,
            initializer = initializer,
            cfg = cfg,
            provides = spec.provides,
            attrs = attrs,
            toolchains = toolchains,
        )
    return rule(
        implementation = _impl,
        test = True,
        initializer = initializer,
        cfg = cfg,
        provides = spec.provides,
        attrs = attrs,
        toolchains = toolchains,
    )

def dx_append_flags(kwargs, key, flags):
    """Returns a copy of kwargs with flags appended to the list or select() at key."""
    out = dict(kwargs)
    value = out.get(key, None)
    if type(flags) == "select":
        out[key] = flags if value == None else value + flags
    elif value == None:
        out[key] = list(flags)
    elif type(value) == "select":
        out[key] = value + flags
    else:
        merged = list(value)
        for flag in flags:
            if flag not in merged:
                merged.append(flag)
        out[key] = merged
    return out

def dx_prepend_flags(kwargs, key, flags):
    """Returns a copy of kwargs with flags before the list or select() at key, so the flags already there win. Repeated flags stay."""
    return dict(kwargs, **{key: flags + dx_list(kwargs.get(key))})

def dx_list(value):
    """Returns a list attribute that may be None or a select() as one that takes + with a list."""
    return value if type(value) == "select" else list(value or [])

def dx_dict(value):
    """Returns a dict attribute that may be None or a select() as one that takes | with a dict."""
    return value if type(value) == "select" else dict(value or {})

def dx_warnings_as_errors(kwargs, on, off = []):
    """Returns kwargs without warnings_as_errors and on, or off when it is False."""
    out = dict(kwargs)
    setting = out.pop("warnings_as_errors", None)
    return out, (off if setting == False else on)

def dx_warnings_flags(kwargs, attr, on, off = []):
    """Returns kwargs without warnings_as_errors and with the on or off flags before the user's at attr."""
    rest, flag = dx_warnings_as_errors(kwargs, on, off)
    return dx_prepend_flags(rest, attr, flag)

def dx_without_warnings_attr(kwargs):
    """Returns kwargs without warnings_as_errors."""
    return {key: value for key, value in kwargs.items() if key != "warnings_as_errors"}

def dx_setdefaults(kwargs, defaults):
    """Returns a copy of kwargs with each absent default key set."""
    out = dict(kwargs)
    for key, value in defaults.items():
        out.setdefault(key, value)
    return out

def dx_language_kwargs(kwargs, compatible_with):
    """Returns kwargs with the platform guard appended."""
    return dict(kwargs, target_compatible_with = (kwargs.get("target_compatible_with") or []) + compatible_with)

def dx_platform_kwargs(kwargs):
    """Returns the kwargs that say what a macro builds for. They go to the public target only: its rule holds PLATFORMS_ATTRS, or Bazel rejects platforms and min_os at the name the user wrote."""
    return dx_pick_kwargs(kwargs, ("target_compatible_with",)) | platforms_kwargs(kwargs.get("platforms")) | min_os_kwargs(kwargs.get("min_os"))

def dx_without_platform_kwargs(kwargs):
    """Returns the kwargs of the private targets of a macro, which build for the platform of its public target."""
    return {key: value for key, value in kwargs.items() if key not in ("min_os", "platforms")}

def dx_wrap_forward_kwargs(kwargs):
    """Returns the forwarder kwargs for one library shape."""
    return dx_pick_kwargs(kwargs, ("aspect_hints", "deprecation", "tags", "testonly")) | dx_platform_kwargs(kwargs)

def dx_binary_forward_kwargs(kwargs):
    """Returns the forwarder kwargs for one binary shape: the library keys plus run kwargs."""
    return dx_wrap_forward_kwargs(kwargs) | dx_pick_kwargs(kwargs, ("exec_compatible_with",)) | _run_kwargs(kwargs)

_RUN_ONLY_TAGS = ["no-sandbox"]

_PUBLIC_TAG_PREFIX = "dx-public-"

def dx_upstream_tags(tags):
    """Returns private upstream tags: user tags minus run-only and cpu ones, with skip markers, plus DX_UPSTREAM_TAG."""
    out = [tag for tag in dx_without_cpu_tags(upstream_tags(tags)) if tag not in _RUN_ONLY_TAGS]
    if DX_UPSTREAM_TAG not in out:
        out = out + [DX_UPSTREAM_TAG]
    return out

def dx_src_path(package, src):
    """Returns the repo-relative path of a string or same-repo Label src, or None."""
    if type(src) == "Label":
        if src.repo_name:
            return None
        return src.package + "/" + src.name if src.package else src.name
    if type(src) != "string" or src.startswith("@"):
        return None
    if src.startswith("//"):
        pkg, sep, target = src[2:].partition(":")
        if not sep:
            target = pkg.split("/")[-1]
        return pkg + "/" + target if pkg else target
    if src.startswith(":"):
        src = src[1:]
    return package + "/" + src if package else src

def dx_test_upstream_kwargs(kwargs, srcs = None, upstream_env = False):
    """Returns the private upstream kwargs for one test shape, without its resource tags, which Bazel would copy onto every build action."""
    out = dx_without_platform_kwargs(kwargs)
    out["tags"] = dx_upstream_tags(dx_without_resource_tags(out.get("tags", None)))
    out["visibility"] = ["//visibility:private"]
    out.setdefault("size", "small")
    out.pop("shard_count", None)
    if not upstream_env:
        _drop_run_env(out)
    if srcs != None:
        out["srcs"] = srcs
    return out

def dx_binary_upstream_kwargs(kwargs, srcs):
    """Returns the private upstream kwargs for one binary shape."""
    out = dx_without_platform_kwargs(kwargs)
    if srcs:
        out["srcs"] = srcs
    elif "srcs" in out:
        out.pop("srcs")
    out["tags"] = dx_upstream_tags(kwargs.get("tags", None))
    out["visibility"] = ["//visibility:private"]
    _drop_run_env(out)
    return out

def dx_wrap_upstream_kwargs(kwargs, srcs = None):
    """Returns the private upstream kwargs for one library shape."""
    out = {key: value for key, value in dx_without_platform_kwargs(kwargs).items() if key not in ("tags", "srcs")}
    if srcs != None:
        out["srcs"] = srcs
    out["tags"] = dx_upstream_tags(kwargs.get("tags", None))
    out["visibility"] = ["//visibility:private"]
    return out

def dx_test_forward_kwargs(kwargs, run_env = True):
    """Returns the forwarder kwargs for one test shape, with resource tags moved to test_resources, incompatible when its platforms move it to one no test runner is declared for, without env and env_inherit when run_env is False."""
    out = dx_forwarded_test_kwargs(kwargs)
    if not run_env:
        _drop_run_env(out)
    out.setdefault("size", "small")
    out = dx_test_resource_kwargs(out) | dx_pick_kwargs(kwargs, ("aspect_hints",)) | dx_platform_kwargs(kwargs)
    if kwargs.get("platforms"):
        out = dx_append_flags(out, "target_compatible_with", TEST_RUNNER_COMPATIBLE_WITH)
    return out

def dx_with_tag(tags, tag):
    """Returns a new tag list with tag appended once; never mutates tags."""
    out = list(tags or [])
    if tag not in out:
        out.append(tag)
    return out

def _check_tags(kind, owner_tags):
    """Returns the tags of a check target: those of its owner, so that tag filters treat both alike, and those that dx finds checks by."""
    copied = [tag for tag in owner_tags or [] if tag not in DX_CHECK_OWN_TAGS]
    manual_owner = ["dx-manual-owner"] if DX_UPSTREAM_TAG in (owner_tags or []) else []
    return copied + [DX_UPSTREAM_TAG, "dx-check", "dx-" + kind] + manual_owner

def dx_public_tag(name):
    """Returns the tag that a private target has when the user declared it as name."""
    return _PUBLIC_TAG_PREFIX + name

def dx_owner_tags_error(name, tags):
    """Returns the error for a hand-written dx-has-checks tag, which turns off the checks of a target that has no check targets, or for a no-lint-<tool> tag that names no tool, or None. It names the target the user wrote, and leaves the markers of a private target to the target that has the tags as written."""
    tags = tags or []
    owner = ([tag.removeprefix(_PUBLIC_TAG_PREFIX) for tag in tags if tag.startswith(_PUBLIC_TAG_PREFIX)] + [name])[0]
    if HAS_CHECKS_TAG in tags:
        return owner + ": remove the tag " + HAS_CHECKS_TAG + "; only a macro that declares check targets sets it"
    written = [tag for tag in tags if not tag.startswith(UPSTREAM_SKIP_PREFIX)]
    unknown = [tool for tool in skipped_linters(written) if tool not in REAL_ADAPTERS]
    if unknown:
        return owner + ": the tag no-lint-" + unknown[0] + " names no tool that dx knows; write the tool as dx lint prints it in [tool/rule], or use no-lint to skip every linter"
    return None

def _declare_outputs(owner, target, outputs, kwargs):
    """Declares the <name>.<kind> target of each output rule. Each is manual, so only a build that names it makes the output, and a no-<kind> tag turns it off."""
    for kind, output_rule in (outputs or {}).items():
        tags = dx_output_tags(kind, kwargs.get("tags"))
        if tags != None:
            output_rule(
                name = owner + "." + kind,
                target = ":" + target,
                tags = tags,
                **dx_pick_kwargs(kwargs, ("testonly", "visibility")),
            )

def _checked_owner_kwargs(name, checks, kwargs):
    """Returns the kwargs of an owner, tagged when it has checks."""
    error = dx_owner_tags_error(name, kwargs.get("tags"))
    if error != None:
        fail(error)
    if checks == None:
        return kwargs
    return kwargs | {"tags": dx_with_tag(kwargs.get("tags"), HAS_CHECKS_TAG)}

def _declare_checks(owner, target, checks, kwargs, compatible_with = None):
    """Declares the check targets of an owner from the kwargs its user gave, without the kinds that a no-<kind> tag turns off. They are testonly, because a test rule is testonly without saying so and nothing depends on them."""
    if checks == None:
        return
    tags = kwargs.get("tags") or []
    for kind in CAPABILITIES:
        if "no-" + kind not in tags:
            checks[kind](
                name = owner + "." + kind,
                owner = owner,
                owner_compatible_with = kwargs.get("target_compatible_with"),
                target = ":" + target,
                tags = _check_tags(kind, tags),
                target_compatible_with = compatible_with,
                testonly = True,
                visibility = ["//visibility:private"],
            )

def dx_declare_checked(owner_rule, name, checks = None, checked_target = None, checks_compatible_with = None, **kwargs):
    """Declares a target and, when checks maps each kind to its check rule, the <name>.<kind> check targets of its sources. checked_target names the private target that holds the sources when that is not the target itself, and checks_compatible_with limits the check targets when it does not pass on the limits of its owner."""
    owner_rule(name = name, **_checked_owner_kwargs(name, checks, kwargs))
    _declare_checks(name, checked_target or name, checks, kwargs, checks_compatible_with)

def dx_wrap_binary(name, upstream_rule, forward_rule, srcs, visibility = None, upstream_kwargs = None, extra_forward_kwargs = None, quality_srcs = None, checks = None, checked_target = None, declare_sbom = dx_sbom, keep_filename = False, **kwargs):
    """Instantiates one private upstream binary plus its public forwarder and <name>.sbom. keep_filename gives the public file the name the upstream rule would give it under <name>. checked_target is that of dx_declare_checked."""
    upstream = name + "_upstream"
    if keep_filename:
        upstream += "/" + name.rpartition("/")[2]
    effective = dx_binary_upstream_kwargs(upstream_kwargs if upstream_kwargs != None else kwargs, srcs)
    upstream_rule(
        name = upstream,
        **effective,
    )
    forward_kwargs = dx_binary_forward_kwargs(kwargs)
    if extra_forward_kwargs:
        forward_kwargs.update(extra_forward_kwargs)
    dx_declare_checked(
        forward_rule,
        name = name,
        checks = checks,
        checked_target = checked_target,
        upstream = upstream,
        srcs = quality_srcs if quality_srcs != None else (srcs or []),
        visibility = visibility,
        **forward_kwargs,
    )
    declare_sbom(name, [":" + name], kwargs, visibility = visibility)

DX_NO_COVERAGE_COLLECTOR_TAG = "dx-no-coverage-collector"

def dx_wrap_test(name, upstream_rule, forward_rule, srcs, visibility = None, upstream_kwargs = None, extra_forward_kwargs = None, quality_srcs = None, coverage_collector = True, upstream_env = False, checks = None, checked_target = None, **kwargs):
    """Instantiates one private upstream test plus its public forwarder. checked_target is that of dx_declare_checked."""
    base = dict(upstream_kwargs) if upstream_kwargs != None else dict(kwargs)
    effective = dx_test_upstream_kwargs(base, srcs = srcs, upstream_env = upstream_env)
    forward_srcs = quality_srcs if quality_srcs != None else (srcs if srcs != None else [])
    forward_kwargs = dx_test_forward_kwargs(kwargs, run_env = not upstream_env)
    if extra_forward_kwargs:
        forward_kwargs.update(extra_forward_kwargs)
    if not coverage_collector:
        forward_kwargs["tags"] = dx_with_tag(forward_kwargs.get("tags", None), DX_NO_COVERAGE_COLLECTOR_TAG)
    upstream_rule(
        name = name + "_upstream",
        **effective,
    )
    dx_declare_checked(
        forward_rule,
        name = name,
        checks = checks,
        checked_target = checked_target,
        testonly = True,
        upstream = name + "_upstream",
        srcs = forward_srcs,
        visibility = visibility,
        **forward_kwargs,
    )

def dx_declare_library(forward_rule, name, checks = None, outputs = None, checked_target = None, **kwargs):
    """Declares the public target of a wrapped library, its check targets and, when outputs maps kinds such as docs to a rule, the <name>.<kind> targets that build more from it. One with min_os is manual, and <name>_min_os, the same library built for its min_os, stands in for it in //... and in the targets next to it. checked_target is that of dx_declare_checked."""
    if "min_os" not in kwargs:
        dx_declare_checked(forward_rule, name = name, checks = checks, checked_target = checked_target, **kwargs)
        _declare_outputs(name, name, outputs, kwargs)
        return
    built = name + LIBRARY_MIN_OS_SUFFIX
    owner_kwargs = _checked_owner_kwargs(name, checks, kwargs)
    forward_rule(name = built, sets_min_os = True, **((kwargs if checked_target else owner_kwargs) | {"visibility": ["//visibility:private"]}))
    forward_rule(name = name, **(owner_kwargs | {"tags": dx_with_tag(owner_kwargs.get("tags"), "manual")}))
    _declare_checks(name, checked_target or built, checks, kwargs)
    _declare_outputs(name, built, outputs, kwargs)

def dx_split_output_kwargs(outputs, kwargs):
    """Returns the kwargs that set an option of an output, such as docs_package, and the other ones."""
    prefixes = tuple([kind + "_" for kind in outputs or {}])
    options = {key: value for key, value in kwargs.items() if key.startswith(prefixes)}
    return options, {key: value for key, value in kwargs.items() if key not in options}

def dx_wrap(name, upstream_rule, forward_rule, srcs = None, visibility = None, upstream_kwargs = None, extra_forward_kwargs = None, quality_srcs = None, checks = None, outputs = None, **kwargs):
    """Instantiates one private upstream library target plus its public forwarder, which holds the options of the outputs."""
    options, kwargs = dx_split_output_kwargs(outputs, kwargs)
    _, effective = dx_split_output_kwargs(outputs, upstream_kwargs if upstream_kwargs != None else kwargs)
    upstream_rule(
        name = name + "_upstream",
        **dx_wrap_upstream_kwargs(effective, srcs),
    )
    forward_kwargs = dx_wrap_forward_kwargs(kwargs) | options
    if extra_forward_kwargs:
        forward_kwargs.update(extra_forward_kwargs)
    dx_declare_library(
        forward_rule,
        name = name,
        checks = checks,
        outputs = outputs,
        upstream = name + "_upstream",
        srcs = quality_srcs if quality_srcs != None else (srcs if srcs != None else []),
        visibility = visibility,
        **forward_kwargs,
    )

def dx_forwarded_run_environment(upstream, environment = {}, inherited = []):
    """Returns RunEnvironmentInfo merging the upstream's environment with extras."""
    env = {}
    names = []
    if RunEnvironmentInfo in upstream:
        env.update(upstream[RunEnvironmentInfo].environment)
        names.extend(upstream[RunEnvironmentInfo].inherited_environment)
    env.update(environment)
    for item in inherited:
        if item not in names:
            names.append(item)
    return RunEnvironmentInfo(environment = env, inherited_environment = names)

_ARGS_LOCATION_FUNCTIONS = [
    "location",
    "locations",
    "rootpath",
    "rootpaths",
    "execpath",
    "execpaths",
    "rlocationpath",
    "rlocationpaths",
]

def dx_args_label_references(args):
    """Returns the labels that $(rootpath)-style expansions in args name."""
    labels = []
    for arg in [] if type(args) == "select" else args or []:
        for part in arg.split("$(")[1:]:
            if ")" not in part:
                continue
            tokens = part.split(")")[0].split(" ")
            tokens = [t for t in tokens if t]
            if len(tokens) < 2 or tokens[0] not in _ARGS_LOCATION_FUNCTIONS:
                continue
            for label in tokens[1:]:
                if label.startswith(":") or label.startswith("//") or label.startswith("@"):
                    labels.append(label)
    return labels

def dx_args_label_error(name, args, visible_labels, upstream_only):
    """Returns an error when args expand a label the forwarder cannot see. A select() in the labels it sees or misses leaves that unknown, so it returns None."""
    if type(visible_labels) == "select" or "select" in [type(labels) for labels in upstream_only.values()]:
        return None
    visible = [str(native.package_relative_label(item)) for item in visible_labels]
    for label in dx_args_label_references(args):
        key = str(native.package_relative_label(label))
        if key in visible:
            continue
        for attr_name, labels in upstream_only.items():
            if key in [str(native.package_relative_label(item)) for item in labels or []]:
                return "%s: args names %s, which is only in %s; add it to data" % (name, label, attr_name)
    return None

def dx_source_library(language, extensions, noun, schemas = False, variants = {}, links = False, generated_links = False, folders = {}):
    """Defines a rule that owns the source files of one language for dx quality; schemas adds the attribute that lists their JSON Schemas, variants maps further file classes to their extensions, links adds the attributes for the files the sources link to, which generated_links lets a build make, and folders maps a file class to a folder, at any depth, whose files have that class instead."""
    specs = [(language, extensions)] + variants.items()
    allowed = ["." + ext for _, exts in specs for ext in exts]

    def _impl(ctx):
        if links:
            what = language + "_library " + str(ctx.label)
            error = links_error(what, ctx.files.links, ctx.files.srcs, "srcs", generated_links) or site_root_error(what, ctx.attr.site_root) or public_dir_error(what, ctx.attr.public_dir, ctx.attr.site_root)
            if error != "":
                fail(error)
        by_folder = {folder: [] for folder in folders.values()}
        others = []
        for f in ctx.files.srcs:
            path = "/" + f.dirname
            matches = [folder for folder in by_folder if path.endswith("/" + folder)]
            by_folder.get(matches[0] if matches else None, others).append(f)
        return [
            DefaultInfo(files = depset(
                ctx.files.srcs,
                transitive = [dep[DefaultInfo].files for dep in ctx.attr.deps],
            )),
            dx_quality_sources(
                others,
                specs + [(class_id, extensions, [], by_folder[folder]) for class_id, folder in folders.items()],
                str(ctx.label),
            ),
        ]

    attrs = {
        "srcs": attr.label_list(allow_files = allowed, doc = noun + " files of this package."),
        "deps": attr.label_list(providers = [DefaultInfo], doc = noun + " libraries this package depends on."),
    }
    if schemas:
        attrs.update(SCHEMAS_ATTRS)
    if links:
        attrs.update(LINKS_ATTRS)
    return rule(
        implementation = _impl,
        doc = "Owns the " + noun + " files of one package for dx quality.",
        attrs = attrs,
        provides = [DefaultInfo],
    )
