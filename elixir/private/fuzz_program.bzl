"""The executable that fuzzes one Elixir script or Erlang module with the ex_fuzz engine."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:platform.bzl", "PLATFORMS_ATTRS", "moved_platform_transition")
load("//core:platform_key.bzl", "target_is_windows")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_platform_kwargs", "dx_run_env_attrs", "dx_run_environment", "dx_without_platform_kwargs")
load("//elixir/private/tools:launcher.bzl", "elixir_root_key", "erl_descriptor_lines", "launcher_key")
load("//erlang/private:erl_libs.bzl", "erl_libs_roots")
load("//erlang/private:providers.bzl", "ErlangAppInfo", "flat_deps")

visibility(["//elixir/private", "//erlang/private"])

_ELIXIR_TOOLCHAIN_TYPE = Label("//elixir:toolchain_type")

def _workspace_apps(apps):
    """Returns the names of the apps built from sources of this workspace."""
    names = {}
    for app in apps:
        for f in app[ErlangAppInfo].srcs:
            if f.owner != None and f.owner.repo_name == "":
                names[app[ErlangAppInfo].app_name] = True
    return sorted(names.keys())

def split_platform_kwargs(kwargs):
    """Returns the kwargs that move a beam_fuzz_program to another platform, and the other ones."""
    platform = dx_platform_kwargs(kwargs)
    platform.pop("target_compatible_with", None)
    return platform, dx_without_platform_kwargs(kwargs)

def _beam_fuzz_program_impl(ctx):
    toolchain = ctx.toolchains[_ELIXIR_TOOLCHAIN_TYPE]
    otp = toolchain.otpinfo
    elixir = toolchain.elixirinfo
    apps = flat_deps(ctx.attr.deps)
    erl_libs = erl_libs_roots(apps + flat_deps([ctx.attr._ex_fuzz]))
    script_lines = []
    for root in erl_libs.runfiles_roots:
        script_lines += ["arg=--erl-lib", "path=" + root]
    for dep in ctx.attr.deps:
        script_lines += ["arg=--app", "arg=" + dep[ErlangAppInfo].app_name]
    for name in _workspace_apps(apps):
        script_lines += ["arg=--instrument", "arg=" + name]
    script_lines += ["arg=--nif", "path=" + rlocation_path(ctx, ctx.file._nif)]
    if ctx.file.script:
        script_lines += ["arg=--harness", "path=" + rlocation_path(ctx, ctx.file.script)]
    else:
        script_lines += ["arg=--module", "arg=" + ctx.attr.module]
    lines = erl_descriptor_lines(
        launcher_key(ctx, otp.version_file),
        elixir_root_key(ctx, elixir),
        [],
        rlocation_path(ctx, ctx.file._driver),
        target_is_windows(ctx),
        script_lines + ["arg=--"],
    )
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "\n".join(lines) + "\n")
    harness = [ctx.file.script] if ctx.file.script else []
    runfiles = launcher_runfiles.merge(ctx.runfiles(
        files = [ctx.file._driver, ctx.file._nif, elixir.launch_root] + harness + ctx.files.data,
        transitive_files = depset(transitive = [otp.tree, elixir.tree, erl_libs.files]),
    )).merge_all([target[DefaultInfo].default_runfiles for target in ctx.attr.deps + ctx.attr.data])
    return [
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles),
        dx_run_environment(ctx, None),
    ]

beam_fuzz_program = rule(
    implementation = _beam_fuzz_program_impl,
    doc = "Instruments the workspace apps in deps and fuzzes the script, or fuzz_one_input/1 of module, with libFuzzer's command line.",
    executable = True,
    cfg = moved_platform_transition(),
    attrs = NATIVE_LAUNCHER_ATTRS | PLATFORMS_ATTRS | dx_run_env_attrs() | {
        "data": attr.label_list(allow_files = True, doc = "Files the harness reads."),
        "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications under test, started before fuzzing."),
        "script": attr.label(allow_single_file = [".exs"], doc = "The Elixir script that calls DxFuzz.fuzz."),
        "module": attr.string(doc = "The Erlang module that exports fuzz_one_input/1, when script is unset."),
        "_driver": attr.label(default = Label("//elixir/private/fuzz:driver.exs"), allow_single_file = True),
        "_ex_fuzz": attr.label(default = Label("@dx_ex_fuzz//:ex_fuzz"), providers = [ErlangAppInfo]),
        "_nif": attr.label(default = Label("//elixir/private/fuzz:nif"), allow_single_file = True),
    },
    toolchains = [_ELIXIR_TOOLCHAIN_TYPE],
)
