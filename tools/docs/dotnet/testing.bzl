"""An API JSON rule that proves the F# API docs action reads only its declared inputs."""

load("//dotnet/private/deps:framework.bzl", "dotnet_tool_pin")
load(":shard.bzl", "DotnetDocsInfo", "dotnet_docs_collect_aspect", "dotnet_shard_action")

visibility(["//tools/docs/dotnet/fixture/fsharp"])

def _fsharp_runfiles_only_api_impl(ctx):
    info = ctx.attr.library[DotnetDocsInfo]
    action = dotnet_shard_action(ctx, info, info.assembly, ctx.label.name, ctx.executable._driver, ctx.executable._extract)
    return [DefaultInfo(files = depset([action.api_json]))]

fsharp_runfiles_only_api = rule(
    doc = "Reads the API JSON of one F# library with a driver that sees only its runfiles.",
    implementation = _fsharp_runfiles_only_api_impl,
    attrs = {
        "library": attr.label(
            mandatory = True,
            aspects = [dotnet_docs_collect_aspect],
            doc = "The fsharp_library to read.",
        ),
        "_driver": attr.label(
            cfg = dotnet_tool_pin,
            default = Label("//tools/docs/dotnet/fsharp:fsharp_api_runfiles_only"),
            executable = True,
        ),
        "_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:dotnet_extract"),
            executable = True,
        ),
    },
)
