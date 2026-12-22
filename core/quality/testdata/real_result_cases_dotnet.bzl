"""Real-result cases for C# and F# tools."""

load(":real_result_case_kinds.bzl", "split_case", "typecheck_case")

visibility("private")

DOTNET_CASES = [
    {
        "name": "real_result_roslyn_unused_dep",
        "target": "//core/quality/testdata/dotnet_owned:unused_dep",
        "config": "shared",
        "tool": "roslyn",
        "capability": "lint",
        "class": "csharp",
        "contains": ["RT0001", "dotnet_owned:dep"],
        "absent": ["Fatal error"],
    },
    {
        "name": "real_result_roslyn_clean",
        "target": "//core/quality/testdata/dotnet_owned:clean",
        "config": "shared",
        "tool": "roslyn",
        "capability": "lint",
        "class": "csharp",
        "contains": [],
        "absent": ["CA1", "CA2", "IDE0", "Fatal error"],
    },
    typecheck_case("csc", "csharp", "clean", "//core/quality/testdata/dotnet_owned:nullable_clean", ["NullableClean.cs"], ["CS8632", "Fatal error"]),
    typecheck_case("csc", "csharp", "dirty", "//core/quality/testdata/dotnet_owned:nullable_dirty", ["NullableDirty.cs", "CS8603"], ["Fatal error"]),
    {
        "name": "real_result_fsc_clean",
        "target": "//core/quality/testdata/fsharp_owned:clean",
        "config": "shared",
        "tool": "fsc",
        "capability": "typecheck",
        "class": "fsharp",
        "contains": [],
        "absent": ["FS0001", "Fatal error"],
    },
    {
        "name": "real_result_fsc_dirty",
        "target": "//core/quality/testdata/fsharp_owned:dirty",
        "config": "shared",
        "tool": "fsc",
        "capability": "typecheck",
        "class": "fsharp",
        "contains": ["FS0001"],
        "absent": [],
    },
    {
        "name": "real_result_csharpier_unformatted",
        "target": "//core/quality/testdata/dotnet_owned:unformatted",
        "config": "shared",
        "tool": "csharpier",
        "capability": "format",
        "class": "csharp",
        "contains": ["Unformatted.cs"],
        "absent": ["Fatal error"],
    },
    split_case("fsharplint", "lint", "fsharp", "clean", "//core/quality/testdata/fsharp_owned:clean", "core/quality/testdata/fsharp_owned/Clean.fs", "FSharpLint"),
    split_case("fsharplint", "lint", "fsharp", "dirty", "//core/quality/testdata/fsharp_owned:lint_dirty", "core/quality/testdata/fsharp_owned/LintDirty.fs", "redundant"),
    split_case("fsharplint", "lint", "fsharp", "blocking", "//core/quality/testdata/fsharp_owned:lint_dirty", "core/quality/testdata/fsharp_owned/Blocking.fs", "Async.RunSynchronously should not be used in libraries"),
    split_case("fantomas", "format", "fsharp", "clean", "//core/quality/testdata/fsharp_owned:clean", "core/quality/testdata/fsharp_owned/Clean.fs", "file is not formatted"),
    split_case("fantomas", "format", "fsharp", "unformatted", "//core/quality/testdata/fsharp_owned:unformatted", "core/quality/testdata/fsharp_owned/Unformatted.fs", "file is not formatted"),
    split_case("csharpier", "format", "csharp", "clean", "//core/quality/testdata/dotnet_owned:clean", "core/quality/testdata/dotnet_owned/Clean.cs", "file is not formatted"),
]
