"""Native launcher descriptors for OTP programs and the test runner behind ct and eunit."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:platform_key.bzl", "exe_name", "target_is_windows")
load("//core:rlocation.bzl", "rlocation_path", "runfiles_path")
load("//erlang/private/toolchain:pins.bzl", "ERTS_VERSION")
load(":erl_libs.bzl", "erl_libs_roots", "path_join")
load(":erl_runtime.bzl", "CLOSURE_DIR", "RESTORE_EVAL", "RESTORE_VARIABLE")
load(":providers.bzl", "ErlangAppInfo", "flat_deps")

visibility(["//elixir/private/tools", "//erlang/..."])

_RUNTIME_TOOLCHAIN_TYPE = Label("//erlang:toolchain_type")

def _emulator(root):
    return root + "/erts-" + ERTS_VERSION + "/bin/erlexec"

def _emulator_env_lines(root, version_key):
    return [
        "env=EMU\tbeam",
        "env=PROGNAME\terl",
        "env_dir=BINDIR\t" + _emulator(root),
        "env_dir=ROOTDIR\t" + version_key,
        "env_prepend=LD_LIBRARY_PATH\t" + CLOSURE_DIR + "/lib\t" + version_key,
    ]

def erl_program_lines(root, version_key):
    """Returns the descriptor lines that start the emulator of the OTP tree at `root` without a shell."""
    return [
        "program=" + _emulator(root),
        "arg=-eval",
        "arg=" + RESTORE_EVAL,
        "env_save=" + RESTORE_VARIABLE + "\tLD_LIBRARY_PATH",
    ] + _emulator_env_lines(root, version_key)

def escript_image_lines(root, version_key, archive_key):
    """Returns the descriptor lines that run an escript in an image, where bin/erl cannot run because there is no shell."""
    return [
        "program=" + root + "/bin/escript",
        "path=" + archive_key,
        "env_path=ESCRIPT_EMULATOR\t" + _emulator(root),
        "env_dir=ERL_ROOTDIR\t" + version_key,
        "env_default=HOME\t/tmp",
    ] + _emulator_env_lines(root, version_key)

def otp_launch_descriptor(root, tool, archive_key = None, windows = False, version_key = None, args = []):
    """Returns the native launcher descriptor that runs `bin/<tool>` of the OTP tree at `root`."""
    if tool == "erl" and version_key and not windows:
        lines = erl_program_lines(root, version_key)
    else:
        lines = ["program=" + exe_name(root + "/bin/" + tool, windows)]
    if archive_key:
        lines.append("path=" + archive_key)
    lines.extend(["arg=" + arg for arg in args])
    if windows:
        lines.append("env_default=PATH\t/dx_no_path")
    else:
        if version_key:
            lines.append("env_dir=ERL_ROOTDIR\t" + version_key)
        lines.append("env_default=HOME\t/tmp")
    return "\n".join(lines) + "\n"

def package_relative_dirnames(package, files):
    """Returns the directories of `files` relative to `package`, in first-seen order."""
    up = "/".join([".." for _ in package.split("/")]) if package else ""
    dirs = []
    for f in files:
        short = f.short_path if f.is_directory else f.short_path.rpartition("/")[0]
        rel = short.removeprefix(package + "/") if package and short.startswith(package + "/") else path_join(up, short)
        if rel not in dirs:
            dirs.append(rel)
    return dirs

def expand_test_env(ctx):
    """Returns `--env=NAME=VALUE` runner flags with locations expanded to runfiles paths."""
    flags = []
    for name, value in ctx.attr.test_env.items():
        expanded = ctx.expand_location(value, [])
        if expanded != value:
            expanded = expanded.replace(ctx.bin_dir.path, "${TEST_SRCDIR}/${TEST_WORKSPACE}")
        flags.append("--env={}={}".format(name, expanded))
    return flags

def _cover_dir_flags(ctx, apps):
    """Returns the runner flags that cover-compile the ebin directories of main repository `apps`."""
    if not ctx.configuration.coverage_enabled:
        return []
    flags = ["--coverage"]
    for app in apps:
        info = app[ErlangAppInfo]
        if app.label.repo_name == "" and info.beam:
            flags.append("--cover_dir=" + path_join(info.lib_runfiles_root, info.app_name, "ebin"))
    return flags

def erlang_test_launcher(ctx, mode, flags, files, runfiles = []):
    """Returns the DefaultInfo of a test that runs the test runner in `mode` with `flags` and the tested apps on ERL_LIBS."""
    apps = flat_deps([ctx.attr.app] + ctx.attr.deps)
    libs = erl_libs_roots(apps)
    flags = flags + ["--erl_lib=" + root for root in libs.runfiles_roots] + _cover_dir_flags(ctx, apps)
    for flag in flags:
        if "\n" in flag:
            fail("{}: test arguments cannot hold a newline: {}".format(ctx.label, repr(flag)))
    otp = ctx.toolchains[_RUNTIME_TOOLCHAIN_TYPE].otpinfo
    version_key = runfiles_path(ctx.workspace_name, otp.version_file.short_path)
    runner = ctx.executable._runner
    descriptor = otp_launch_descriptor(version_key.rpartition("/")[0], "escript", rlocation_path(ctx, runner), target_is_windows(ctx), version_key, [mode] + flags)
    launcher, _, launcher_runfiles = write_native_launcher(ctx, descriptor)
    merged = launcher_runfiles.merge(ctx.runfiles(
        files = [runner] + files,
        transitive_files = depset([otp.version_file], transitive = [otp.tree, libs.files]),
    )).merge_all([target[DefaultInfo].default_runfiles for target in [ctx.attr.app] + ctx.attr.data + ctx.attr.tools] + runfiles)
    return DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = merged)

ERLANG_TEST_ATTRS = dict(NATIVE_LAUNCHER_ATTRS, **{
    "app": attr.label(mandatory = True, providers = [ErlangAppInfo], doc = "The application under test, built with the test options."),
    "compiled_suites": attr.label_list(allow_files = [".beam"], doc = "Compiled test modules."),
    "data": attr.label_list(allow_files = True, doc = "Files the tests read at run time."),
    "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications the tests load from ERL_LIBS."),
    "tools": attr.label_list(cfg = "target", doc = "Programs the tests run, with their runfiles."),
    "test_env": attr.string_dict(doc = "Environment for the tests; $(execpath) expands to runfiles paths and $VAR to the test environment."),
    "_runner": attr.label(default = Label("//erlang/private/tools:test_runner"), executable = True, cfg = "target", doc = "The escript that runs ct_run or eunit."),
})
