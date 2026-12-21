"""The pinned Elixir tree and the Elixir toolchain on the resolved OTP."""

load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "applet_file_name", "coreutils")
load("//elixir/private:providers.bzl", "ElixirInfo")
load("//erlang/private:providers.bzl", "OtpInfo")

visibility("public")

_ERLANG_EXEC_TOOLCHAIN_TYPE = Label("//erlang:exec_toolchain_type")

def _launch_root(ctx):
    """Copies the bin and lib directories into one tree artifact, which a runfiles manifest names as a directory."""
    out = ctx.actions.declare_directory(ctx.label.name + "_root")
    dirs = (ctx.file.root.dirname + "/bin", ctx.file.root.dirname + "/lib")
    tools = coreutils(ctx)
    args = ctx.actions.args()
    args.add("-r")
    args.add("-t", out.path)
    args.add_all(dirs)
    ctx.actions.run(
        mnemonic = "DxElixirRoot",
        progress_message = "Copying the Elixir bin and lib directories for %{label}",
        executable = tools.path + "/" + applet_file_name("cp", tools.binary.basename),
        arguments = [args],
        inputs = [f for f in ctx.files.srcs if f.path.startswith((dirs[0] + "/", dirs[1] + "/"))],
        tools = tools.files,
        outputs = [out],
        env = {"PATH": tools.path},
        toolchain = COREUTILS_TOOLCHAIN_TYPE,
    )
    return out

def _dx_elixir_impl(ctx):
    tree = depset(ctx.files.srcs + [ctx.file.root])
    return [
        DefaultInfo(files = tree),
        ctx.toolchains[_ERLANG_EXEC_TOOLCHAIN_TYPE].otpinfo,
        ElixirInfo(
            release_dir = None,
            elixir_home = None,
            version_file = ctx.file.root,
            tree = tree,
            launch_root = _launch_root(ctx),
        ),
    ]

dx_elixir = rule(
    implementation = _dx_elixir_impl,
    doc = "Exposes one in-tree Elixir installation as ElixirInfo on the resolved OTP.",
    attrs = {
        "root": attr.label(allow_single_file = True, mandatory = True, doc = "Version file at the Elixir root."),
        "srcs": attr.label_list(allow_files = True, mandatory = True, doc = "Every file of the Elixir tree."),
    },
    toolchains = [_ERLANG_EXEC_TOOLCHAIN_TYPE, COREUTILS_TOOLCHAIN_TYPE],
)

def _elixir_toolchain_impl(ctx):
    return [platform_common.ToolchainInfo(
        otpinfo = ctx.attr.elixir[OtpInfo],
        elixirinfo = ctx.attr.elixir[ElixirInfo],
    )]

elixir_toolchain = rule(
    implementation = _elixir_toolchain_impl,
    doc = "Offers one Elixir installation and its OTP as the Elixir toolchain.",
    attrs = {
        "elixir": attr.label(mandatory = True, providers = [OtpInfo, ElixirInfo], doc = "The dx_elixir target."),
    },
    provides = [platform_common.ToolchainInfo],
)

def elixir_dirs(ctx):
    """Returns the Elixir home of the resolved Elixir toolchain and the runfiles of its tree."""
    info = ctx.toolchains[Label("//elixir:toolchain_type")].elixirinfo
    return info.version_file.dirname, ctx.runfiles(transitive_files = info.tree)
