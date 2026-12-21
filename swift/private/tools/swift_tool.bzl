"""Exposes swift-format from the pinned Swift toolchain archive."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:rlocation.bzl", "rlocation_path")

visibility("private")

def _swift_format_impl(ctx):
    exe = None
    libs = []
    for f in ctx.files.srcs:
        if f.path.endswith("/usr/bin/swift-format"):
            exe = f
        elif "/usr/lib/swift/linux/" in f.path and f.path.endswith(".so"):
            libs.append(f)
    if exe == None:
        fail("the Swift toolchain archive has no usr/bin/swift-format")
    program = ctx.actions.declare_file(ctx.label.name + "/usr/bin/swift-format")
    ctx.actions.symlink(output = program, target_file = exe, is_executable = True)
    mirrored = [program]
    for lib in libs:
        link = ctx.actions.declare_file(ctx.label.name + "/usr/lib/swift/linux/" + lib.basename)
        ctx.actions.symlink(output = link, target_file = lib)
        mirrored.append(link)
    return [DefaultInfo(
        executable = program,
        files = depset([program]),
        runfiles = ctx.runfiles(files = mirrored),
    )]

swift_format_tool = rule(
    implementation = _swift_format_impl,
    attrs = {"srcs": attr.label_list(doc = "Swift sources to check.", allow_files = True, mandatory = True)},
    executable = True,
    doc = "A link to swift-format beside links to the libraries it loads.",
)

def _swift_format_windows_impl(ctx):
    program = ctx.file.program
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "real_program=" + rlocation_path(ctx, program) + "\n")
    runfiles = launcher_runfiles.merge(ctx.runfiles(files = [program], transitive_files = depset(ctx.files.data)))
    return [DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles)]

swift_format_windows = rule(
    implementation = _swift_format_windows_impl,
    attrs = NATIVE_LAUNCHER_ATTRS | {
        "data": attr.label_list(allow_files = True, doc = "The toolchain bin directory swift-format loads its DLLs from."),
        "program": attr.label(allow_single_file = True, mandatory = True, doc = "swift-format.exe inside the Swift Windows toolchain."),
    },
    executable = True,
    doc = "Runs swift-format.exe of the pinned Swift Windows toolchain.",
)
