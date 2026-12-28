"""Test access to the C# and F# docs rule."""

load("//tools/docs/dotnet:aspect.bzl", _dotnet_library_docs = "dotnet_library_docs")

visibility(["//csharp/tests/fixtures/hello", "//fsharp/tests/fixtures/hello"])

dotnet_library_docs = _dotnet_library_docs
