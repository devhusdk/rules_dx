"""Stand-in for an MSVC runtime or Windows SDK directory whose license is not accepted."""

load("@bazel_skylib//rules/directory:providers.bzl", "create_directory_info")
load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "applet_file_name", "coreutils")

def _msvc_unaccepted_directory_impl(ctx):
    # Analysis succeeds so that rules taking the cc toolchain as optional resolve clang-cl
    # without fetching the payload; only an action that reads the directory fails.
    text = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(text, ctx.attr.error + "\n")
    out = ctx.actions.declare_file(ctx.label.name + "/unaccepted")
    tools = coreutils(ctx)

    # cat prints the error, then exits non-zero on the output it was never asked to create.
    ctx.actions.run(
        mnemonic = "DxLicenseUnaccepted",
        executable = tools.path + "/" + applet_file_name("cat", tools.binary.basename),
        arguments = [text.path, out.path],
        inputs = [text],
        tools = tools.files,
        outputs = [out],
        env = {"PATH": tools.path},
        progress_message = ctx.attr.error,
    )
    return [
        DefaultInfo(files = depset([out])),
        create_directory_info(
            entries = {out.basename: out},
            transitive_files = depset([out]),
            path = out.dirname,
            human_readable = str(ctx.label),
        ),
    ]

msvc_unaccepted_directory = rule(
    implementation = _msvc_unaccepted_directory_impl,
    doc = "A directory whose files fail to build with the unaccepted-license error.",
    attrs = {
        "error": attr.string(mandatory = True, doc = "The unaccepted-license error."),
    },
    toolchains = [COREUTILS_TOOLCHAIN_TYPE],
)
