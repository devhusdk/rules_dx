"""Deno rules: deno_library type-checks sources with deno check, deno_test runs deno test."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_lcov_merger_attr", "dx_quality_sources", "dx_test_resource_kwargs", "dx_test_resources_attr", "dx_test_resources_execution_info")
load("//javascript/private:source_specs.bzl", "JS_SOURCE_SPECS", "TS_SOURCE_SPECS")
load("//javascript/private/quality:checks.bzl", "javascript_checks")

visibility("public")

_TOOLCHAIN = Label("//javascript:deno_toolchain_type")

_RUNNER = Label("//javascript/private/deno:runner.mjs")

_RUN = ["run", "-A", "--no-config", "--no-lock"]

_EXTENSIONS = [".js", ".json", ".jsx", ".mjs", ".mts", ".ts", ".tsx", ".cjs", ".cts", ".wasm"]

DenoInfo = provider(
    doc = "What a deno target needs to check or run.",
    fields = {
        "config": "the deno.json File, or None",
        "indexes": "depset of struct(index, files) of the fetched remote modules",
        "lock": "the deno.lock File, or None",
        "sources": "depset of the source files, config and lock",
    },
)

def _deno_dependencies_impl(ctx):
    index = struct(files = depset(ctx.files.files), index = ctx.file.index)
    return [
        DenoInfo(config = None, indexes = depset([index]), lock = None, sources = depset()),
        DefaultInfo(files = depset([ctx.file.index] + ctx.files.files)),
    ]

deno_dependencies = rule(
    implementation = _deno_dependencies_impl,
    doc = "The fetched modules of one deno.lock; the deno extension declares it.",
    attrs = {
        "files": attr.label_list(allow_files = True, doc = "The downloaded files."),
        "index": attr.label(allow_single_file = True, mandatory = True, doc = "JSON of the URL, headers and file of each."),
    },
)

def _inherited(ctx, field):
    own = getattr(ctx.file, field)
    if own:
        return own
    found = {getattr(dep[DenoInfo], field): None for dep in ctx.attr.deps if getattr(dep[DenoInfo], field)}
    if len(found) > 1:
        fail("{}: deps disagree on {}: {}".format(ctx.label, field, ", ".join(sorted([f.short_path for f in found]))))
    return found.keys()[0] if found else None

def _collect(ctx):
    config = _inherited(ctx, "config")
    lock = _inherited(ctx, "lock")
    return DenoInfo(
        config = config,
        indexes = depset(transitive = [dep[DenoInfo].indexes for dep in ctx.attr.deps]),
        lock = lock,
        sources = depset(
            ctx.files.srcs + ctx.files.data + [f for f in [config, lock] if f],
            transitive = [dep[DenoInfo].sources for dep in ctx.attr.deps],
        ),
    )

def _checked_sources(ctx):
    return [f.short_path for f in ctx.files.srcs if not f.basename.endswith(".json")]

def _manifest(ctx, info, mode, path):
    sources = info.sources.to_list()
    external = [f.short_path for f in sources if f.short_path.startswith("../")]
    if external:
        fail("{}: deno sources must be in the main repository, not {}".format(ctx.label, ", ".join(external)))
    out = ctx.actions.declare_file(ctx.label.name + ".deno.json")
    ctx.actions.write(out, json.encode({
        "check": _checked_sources(ctx),
        "config": info.config.short_path if info.config else None,
        "files": [{"from": path(f), "to": f.short_path} for f in sources],
        "indexes": [
            {"files": {f.short_path.split("/", 2)[2]: path(f) for f in entry.files.to_list()}, "index": path(entry.index)}
            for entry in info.indexes.to_list()
        ],
        "lock": info.lock.short_path if info.lock else None,
        "mode": mode,
    }))
    inputs = depset(
        sources,
        transitive = [depset([entry.index], transitive = [entry.files]) for entry in info.indexes.to_list()],
    )
    return out, inputs

def _quality(ctx):
    return dx_quality_sources(ctx.files.srcs, JS_SOURCE_SPECS + TS_SOURCE_SPECS, str(ctx.label))

def _check(ctx, info):
    manifest, inputs = _manifest(ctx, info, "check", lambda f: f.path)
    checked = ctx.actions.declare_file(ctx.label.name + ".checked")
    ctx.actions.run(
        outputs = [checked],
        inputs = depset([manifest, ctx.file._runner], transitive = [inputs]),
        executable = ctx.toolchains[_TOOLCHAIN].deno,
        arguments = _RUN + [ctx.file._runner.path, manifest.path, checked.path],
        mnemonic = "DenoCheck",
        progress_message = "Type-checking %{label} with deno check",
    )
    return [checked]

def _deno_library_impl(ctx):
    info = _collect(ctx)
    checked = _check(ctx, info) if _checked_sources(ctx) else []
    return [
        info,
        DefaultInfo(files = depset(ctx.files.srcs)),
        OutputGroupInfo(_validation = depset(checked)),
        _quality(ctx),
        coverage_common.instrumented_files_info(ctx, source_attributes = ["srcs"], dependency_attributes = ["deps"]),
    ]

_ATTRS = {
    "config": attr.label(allow_single_file = [".json", ".jsonc"], doc = "The deno.json with the import map and compiler options; inherited from deps."),
    "data": attr.label_list(allow_files = True, doc = "Files the sources read or import."),
    "deps": attr.label_list(providers = [DenoInfo], doc = "deno_library targets and the @<name>//:deps of a deno.lock."),
    "lock": attr.label(allow_single_file = True, doc = "The deno.lock the fetched modules come from, checked with --frozen; inherited from deps."),
    "srcs": attr.label_list(allow_files = _EXTENSIONS, doc = "Source files."),
    "_runner": attr.label(default = _RUNNER, allow_single_file = True),
}

_deno_library = rule(
    implementation = _deno_library_impl,
    attrs = _ATTRS,
    toolchains = [_TOOLCHAIN],
)

def _declare(owner_rule, name, srcs, **kwargs):
    dx_declare_checked(owner_rule, name, checks = javascript_checks(srcs) if srcs else None, srcs = srcs, **kwargs)

def deno_library(name, srcs = [], **kwargs):
    """Sources that Deno runs, type-checked with deno check as a validation of the build."""
    _declare(_deno_library, name, srcs, **kwargs)

def _deno_test_impl(ctx):
    deno = ctx.toolchains[_TOOLCHAIN].deno
    info = _collect(ctx)
    manifest, inputs = _manifest(ctx, info, "test", lambda f: rlocation_path(ctx, f))
    launcher, _, runfiles = write_native_launcher(ctx, "\n".join(
        ["program=" + rlocation_path(ctx, deno)] +
        ["arg=" + arg for arg in _RUN] +
        ["path=" + rlocation_path(ctx, f) for f in [ctx.file._runner, manifest]],
    ) + "\n")
    return [
        info,
        DefaultInfo(
            executable = launcher,
            runfiles = runfiles.merge(ctx.runfiles(files = [deno, manifest, ctx.file._runner], transitive_files = inputs)),
        ),
        RunEnvironmentInfo(environment = ctx.attr.env),
        _quality(ctx),
        coverage_common.instrumented_files_info(ctx, dependency_attributes = ["deps"]),
    ] + dx_test_resources_execution_info(ctx)

_deno_test = rule(
    implementation = _deno_test_impl,
    attrs = _ATTRS | dx_lcov_merger_attr() | dx_test_resources_attr() | NATIVE_LAUNCHER_ATTRS | {
        "env": attr.string_dict(doc = "Environment of the test."),
    },
    test = True,
    toolchains = [_TOOLCHAIN],
)

def deno_test(name, srcs, **kwargs):
    """Runs the tests of srcs with deno test; args adds flags such as --allow-read."""
    kwargs.setdefault("size", "small")
    _declare(_deno_test, name, srcs, testonly = True, **dx_test_resource_kwargs(kwargs))
