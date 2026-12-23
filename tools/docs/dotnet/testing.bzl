"""Doc shard rules that prove an API docs action reads only its declared inputs."""

load("//tools/docs/dotnet:defs.bzl", "dotnet_shard_rule")

visibility(["//tools/docs/dotnet/fixture/fsharp"])

fsharp_runfiles_only_doc_shard = dotnet_shard_rule("fsharp", "F#", "//tools/docs/dotnet/fsharp:fsharp_api_runfiles_only")
