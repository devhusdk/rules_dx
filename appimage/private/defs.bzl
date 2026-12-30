"""Linux AppImage packaging for target binaries."""

load("//appimage/private:pins.bzl", "RUNTIME_VERSION")
load("//core:cells.bzl", "compat_cases")
load("//core:packaging.bzl", "claim_dest", "data_path")
load("//core:platform.bzl", "platform_identity", "platform_labels", "platforms_transition", "single_platform_attrs")
load("//deploy/private:program_imports.bzl", "IMPORTS_ATTRS", "check_program_imports", "provided_libraries", "shipped_runtimes")
load("//deploy/private:program_runfiles.bzl", "check_program_runfiles", "program_aspect")
load(":validate.bzl", "appimage_name_errors")

visibility(["//appimage"])

# Why: AppImage is a Linux format.
_LINUX_ONLY = select(compat_cases([Label("@platforms//os:linux")], "appimage"))

AppImageInfo = provider(
    doc = "Identity of one packaged AppImage.",
    fields = {
        "identity": "File: JSON with the packaged byte identities.",
        "image": "File: the AppImage.",
        "name": "String: application name.",
        "version": "String: application version.",
    },
)

def _add(ctx, args, inputs, seen, kind, dest, arg, file):
    """Adds one packaged file once, failing when a different file maps to its destination."""
    prior = claim_dest(seen, dest, file)
    if prior != None and prior.path == file.path:
        return
    if prior != None:
        fail("appimage_package " + str(ctx.label) + ": " + kind + " files " + prior.short_path + " and " + file.short_path + " both map to " + dest)
    args.add(arg)
    inputs.append(file)

def _appimage_impl(ctx):
    what = "appimage_package " + str(ctx.label)
    identity = platform_identity(ctx)
    arch = identity.cpu if identity.os == "linux" else ""
    if not arch:
        fail("appimage_package " + str(ctx.label) + ": target platform is unsupported: only linux_x86_64 and linux_arm64 are pinned")
    name = ctx.attr.app_name or ctx.label.name
    errors = appimage_name_errors(name, ctx.file.desktop.basename, ctx.file.icon.basename)
    if errors:
        fail("appimage_package " + str(ctx.label) + ": " + "; ".join(errors))
    exe = ctx.attr.binary[DefaultInfo].files_to_run.executable
    if exe == None:
        fail("appimage_package " + str(ctx.label) + ": binary " + str(ctx.attr.binary.label) + " has no executable")
    runtime = ctx.file._runtime_aarch64 if arch == "aarch64" else ctx.file._runtime_x86_64

    image = ctx.actions.declare_file(ctx.label.name + ".AppImage")
    identity = ctx.actions.declare_file(ctx.label.name + ".AppImage.identity.json")

    args = ctx.actions.args()
    args.add("appimage_packer")
    args.add(runtime)
    args.add(name)
    args.add(ctx.attr.version)
    args.add(image)
    args.add(identity)
    args.add(exe)
    args.add(ctx.file.desktop)
    args.add(ctx.file.icon)
    args.add(arch)
    args.add(RUNTIME_VERSION)
    inputs = [exe, ctx.file.desktop, ctx.file.icon, runtime]
    seen = {}
    libs = [file for target in ctx.attr.libs for file in target[DefaultInfo].files.to_list()]
    notices = [file for target in ctx.attr.notice for file in target[DefaultInfo].files.to_list()]
    for info in shipped_runtimes(what, ctx.attr.runtime):
        libs.extend(info.files)
        notice = ctx.actions.declare_file(ctx.label.name + ".notices/" + info.name)
        ctx.actions.symlink(output = notice, target_file = info.notice)
        notices.append(notice)
    for file in libs:
        _add(ctx, args, inputs, seen, "lib", "usr/lib/" + file.basename, "lib:" + file.path, file)
    for file in notices:
        _add(ctx, args, inputs, seen, "notice", "usr/share/licenses/" + name + "/" + file.basename, "notice:" + file.path, file)
    for target in ctx.attr.data:
        for file in target[DefaultInfo].files.to_list():
            rel = data_path(file, target.label)
            if ":" in rel:
                fail("appimage_package " + str(ctx.label) + ": data destination must not contain ':': " + rel)
            _add(ctx, args, inputs, seen, "data", "usr/share/" + name + "/" + rel, "data:" + rel + ":" + file.path, file)

    check_program_runfiles(what, ctx.attr.binary, inputs, "data")
    ctx.actions.run(
        executable = ctx.executable._build,
        arguments = [args],
        inputs = inputs,
        outputs = [image, identity],
        mnemonic = "DxAppImage",
        progress_message = "Packaging AppImage " + str(ctx.label),
        use_default_shell_env = False,
    )
    return [
        DefaultInfo(files = depset([image, identity])),
        OutputGroupInfo(**check_program_imports(
            ctx,
            {"usr/bin/" + name: exe} | {"usr/lib/" + file.basename: file for file in libs},
            provided_libraries(ctx.attr.runtime),
        )),
        AppImageInfo(identity = identity, image = image, name = name, version = ctx.attr.version),
    ]

_appimage_package = rule(
    implementation = _appimage_impl,
    doc = "Packages one target binary and its files as a Linux AppImage.",
    attrs = {
        "app_name": attr.string(doc = "Application name. Defaults to the target name."),
        "binary": attr.label(aspects = [program_aspect], doc = "The executable to package.", mandatory = True, executable = True, cfg = "target"),
        "data": attr.label_list(doc = "Resources placed under usr/share/<name>.", allow_files = True),
        "desktop": attr.label(doc = "The <name>.desktop file.", mandatory = True, allow_single_file = [".desktop"]),
        "icon": attr.label(doc = "The <name>.png or <name>.svg icon.", mandatory = True, allow_single_file = [".png", ".svg"]),
        "libs": attr.label_list(doc = "Shared libraries placed under usr/lib.", allow_files = True),
        "notice": attr.label_list(doc = "License and NOTICE files placed under usr/share/licenses/<name>.", allow_files = True, mandatory = True, allow_empty = False),
        "version": attr.string(doc = "Application version.", mandatory = True),
        "_build": attr.label(default = "@dx_prebuilt//dx:appimage_packer", executable = True, cfg = "exec"),
        "_runtime_aarch64": attr.label(default = "@dx_appimage_tools//:runtime_aarch64", allow_single_file = True),
        "_runtime_x86_64": attr.label(default = "@dx_appimage_tools//:runtime_x86_64", allow_single_file = True),
    } | IMPORTS_ATTRS | single_platform_attrs("appimage_package"),
    cfg = platforms_transition(single = "appimage_package"),
)

def appimage_package(name, platforms = [], target_compatible_with = None, **kwargs):
    """Packages one Linux target binary and its files as an AppImage."""
    _appimage_package(
        name = name,
        platforms = [str(label) for label in platform_labels(platforms)],
        target_compatible_with = _LINUX_ONLY + (target_compatible_with or []),
        **kwargs,
    )
