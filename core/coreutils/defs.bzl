"""The pinned coreutils toolchain: one multicall binary and a directory of applets for PATH."""

load("//core:platform_key.bzl", "exe_name", "strip_exe")

visibility("public")

COREUTILS_TOOLCHAIN_TYPE = Label("//core/coreutils:toolchain_type")

COREUTILS_APPLETS = [
    "basename",
    "cat",
    "chmod",
    "cp",
    "cut",
    "dirname",
    "env",
    "head",
    "ln",
    "ls",
    "mkdir",
    "mktemp",
    "mv",
    "readlink",
    "realpath",
    "rm",
    "rmdir",
    "sha256sum",
    "sleep",
    "sort",
    "tail",
    "touch",
    "tr",
    "uname",
    "wc",
]

def applet_file_name(applet, binary_name):
    """Returns the file name of one applet beside a multicall binary of the given name."""
    return exe_name(applet, binary_name.endswith(".exe"))

def _coreutils_toolchain_impl(ctx):
    binary = ctx.file.binary
    applets = []
    for applet in COREUTILS_APPLETS:
        link = ctx.actions.declare_file(ctx.label.name + "_bin/" + applet_file_name(applet, binary.basename))
        ctx.actions.symlink(output = link, target_file = binary, is_executable = True)
        applets.append(link)
    return [platform_common.ToolchainInfo(
        coreutils = struct(
            binary = binary,
            files = depset(applets + [binary]),
            path = applets[0].dirname,
        ),
    )]

coreutils_toolchain = rule(
    implementation = _coreutils_toolchain_impl,
    doc = "One pinned coreutils multicall binary and its applet directory.",
    attrs = {
        "binary": attr.label(mandatory = True, allow_single_file = True, doc = "The multicall binary."),
    },
)

def coreutils(ctx):
    """Returns the resolved coreutils binary, files and path."""
    return ctx.toolchains[COREUTILS_TOOLCHAIN_TYPE].coreutils

def coreutils_copy(ctx, src, out, mnemonic):
    """Copies src to out as a real file with the pinned cp."""
    tools = coreutils(ctx)
    ctx.actions.run(
        mnemonic = mnemonic,
        executable = tools.path + "/" + applet_file_name("cp", tools.binary.basename),
        arguments = [src.path, out.path],
        inputs = [src],
        tools = tools.files,
        outputs = [out],
        env = {"PATH": tools.path},
        progress_message = "Copying %{output}",
        toolchain = COREUTILS_TOOLCHAIN_TYPE,
    )

def coreutils_copy_tree(ctx, src, srcs, out, mnemonic):
    """Copies the directory src, whose files are srcs, into the tree artifact out with the pinned cp."""
    tools = coreutils(ctx)
    ctx.actions.run(
        mnemonic = mnemonic,
        executable = tools.path + "/" + applet_file_name("cp", tools.binary.basename),
        arguments = ["-R", "-L", "-T", src, out.path],
        inputs = srcs,
        tools = tools.files,
        outputs = [out],
        env = {"PATH": tools.path},
        progress_message = "Copying %{output}",
        toolchain = COREUTILS_TOOLCHAIN_TYPE,
    )

def _coreutils_applet_test_impl(ctx):
    tools = coreutils(ctx)
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.run(
        mnemonic = "DxCoreutilsApplet",
        executable = tools.path + "/" + applet_file_name("touch", tools.binary.basename),
        arguments = [out.path],
        inputs = tools.files,
        outputs = [out],
        env = {"PATH": tools.path},
        toolchain = COREUTILS_TOOLCHAIN_TYPE,
    )
    return [DefaultInfo(files = depset([out]))]

coreutils_applet_probe = rule(
    implementation = _coreutils_applet_test_impl,
    doc = "Runs the pinned `touch` applet by name with only the applet directory on PATH.",
    toolchains = [COREUTILS_TOOLCHAIN_TYPE],
)

def _coreutils_applets_impl(ctx):
    tools = coreutils(ctx)
    applets = [
        f
        for f in tools.files.to_list()
        if f != tools.binary and (not ctx.attr.applets or strip_exe(f.basename) in ctx.attr.applets)
    ]
    return [DefaultInfo(
        files = depset(applets),
        runfiles = ctx.runfiles(transitive_files = tools.files),
    )]

coreutils_applets = rule(
    implementation = _coreutils_applets_impl,
    doc = "The applet links of the resolved coreutils, with the multicall binary in runfiles.",
    attrs = {
        "applets": attr.string_list(doc = "The applets to return; empty returns every applet."),
    },
    toolchains = [COREUTILS_TOOLCHAIN_TYPE],
)
