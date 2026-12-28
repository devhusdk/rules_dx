"""Fails a package whose programs load libraries that it does not ship and the system does not have."""

load("//core:resources.bzl", "dx_check_resources")
load("//core/testing:providers.bzl", "display_label")
load(":native_runtime.bzl", "NativeRuntimeInfo")

visibility(["//appimage/private"])

ARCHIVER_ATTR = {
    "_archiver": attr.label(
        cfg = "exec",
        default = Label("@dx_prebuilt//dx:archiver"),
        executable = True,
    ),
}

IMPORTS_ATTRS = ARCHIVER_ATTR | {
    "runtime": attr.label_list(
        doc = "native_runtime targets: app_local ones ship, os_supplied ones name the libraries the system has.",
        providers = [NativeRuntimeInfo],
    ),
}

def native_runtime_ships(what, target):
    """Returns whether a native_runtime target ships files, failing for a build_only one."""
    redistribution = target[NativeRuntimeInfo].redistribution
    if redistribution == "build_only":
        fail(what + ": " + display_label(target.label) + " is a compiler/SDK build-only input and cannot ship")
    return redistribution == "app_local"

def shipped_runtimes(what, runtime):
    """Returns the NativeRuntimeInfo of each native_runtime target that ships files."""
    return [target[NativeRuntimeInfo] for target in runtime if native_runtime_ships(what, target)]

def provided_libraries(runtime):
    """Returns the library names that the system supplies for the native_runtime targets."""
    return [name for target in runtime if NativeRuntimeInfo in target for name in target[NativeRuntimeInfo].provides]

def check_program_imports(ctx, members, provides, checked = []):
    """Returns the output groups that fail the build when a member needs a library outside members, provides and the system; checked limits the check to those members."""
    stamp = ctx.actions.declare_file(ctx.label.name + ".imports.ok")
    args = ctx.actions.args()
    args.use_param_file("@%s", use_always = True)
    args.set_param_file_format("multiline")
    args.add("--imports")
    args.add(stamp.path)
    for member in checked:
        args.add("--check", member)
    for name in provides:
        args.add("--provides", name)
    for member, file in members.items():
        args.add(member + "=" + file.path)
    ctx.actions.run(
        executable = ctx.executable._archiver,
        arguments = ["archiver", args],
        inputs = depset(members.values()),
        outputs = [stamp],
        mnemonic = "DxProgramImports",
        resource_set = dx_check_resources,
        progress_message = "Dx check imports %{label}",
    )
    return {"_validation": depset([stamp])}
