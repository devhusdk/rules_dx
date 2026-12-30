"""The Linux and Windows `swift` commands: native launchers that run the managed toolchain's `swift`."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:rlocation.bzl", "rlocation_path")

visibility("private")

def _swift_host_launcher_impl(ctx):
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "\n".join([
        "program=" + rlocation_path(ctx, ctx.file.swift),
        "env_dir=COMPILER_PATH\t" + rlocation_path(ctx, ctx.file.linker),
    ]) + "\n")
    runfiles = ctx.runfiles(files = [ctx.file.swift, ctx.file.linker] + ctx.files.data)
    return DefaultInfo(
        executable = launcher,
        runfiles = launcher_runfiles.merge(runfiles),
    )

swift_host_launcher = rule(
    implementation = _swift_host_launcher_impl,
    doc = "A launcher that runs the managed Linux `swift` with its linker.",
    attrs = {
        "data": attr.label_list(allow_files = True, doc = "The toolchain files `swift` reads at run time."),
        "linker": attr.label(allow_single_file = True, mandatory = True, doc = "The `ld` whose directory `COMPILER_PATH` names."),
        "swift": attr.label(allow_single_file = True, mandatory = True, doc = "The `swift` driver."),
    } | NATIVE_LAUNCHER_ATTRS,
    executable = True,
)

_SDK_SETTINGS = "/Windows.sdk/SDKSettings.json"

_RUNTIME_DLL = "/Runtimes/usr/bin/swiftCore.dll"

def _only(files, suffix):
    found = [f for f in files if f.path.endswith(suffix)]
    if len(found) != 1:
        fail("the Swift Windows toolchain has %d files ending in %s, want 1" % (len(found), suffix))
    return found[0]

def _swift_windows_launcher_impl(ctx):
    sdk = _only(ctx.files.data, _SDK_SETTINGS)
    runtime = _only(ctx.files.data, _RUNTIME_DLL)
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "\n".join([
        "real_program=" + rlocation_path(ctx, ctx.file.swift),
        "path_dir=" + rlocation_path(ctx, runtime),
        "env_dir=SDKROOT\t" + rlocation_path(ctx, sdk),
    ]) + "\n")
    runfiles = ctx.runfiles(files = [ctx.file.swift] + ctx.files.data)
    return DefaultInfo(
        executable = launcher,
        files = depset([launcher]),
        runfiles = launcher_runfiles.merge(runfiles),
    )

swift_windows_launcher = rule(
    implementation = _swift_windows_launcher_impl,
    doc = "A launcher that runs the managed Windows `swift` with its runtime DLLs and SDK.",
    attrs = {
        "data": attr.label_list(allow_files = True, doc = "The toolchain files `swift` reads at run time."),
        "swift": attr.label(allow_single_file = True, mandatory = True, doc = "The `swift` driver."),
    } | NATIVE_LAUNCHER_ATTRS,
    executable = True,
)
