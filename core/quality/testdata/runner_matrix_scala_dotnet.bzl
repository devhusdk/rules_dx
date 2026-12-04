"""Scala plus .NET cohort matrix cells."""

SCALA_DOTNET_CASES = [
    {
        "name": "matrix_scala_scalafix_profile_strict",
        "srcs": ["//core/quality/testdata/profiles/scala:Strict.scala"],
        "capability": "lint",
        "stages": ["scalafix;scala;core/quality/testdata/profiles/scala/Strict.scala"],
        "tool_names": ["scalafix"],
        "tool_binaries": ["//java/private/quality/tools:scalafix"],
        "toolfile_tools": ["scalafix", "scalafix", "scalafix"],
        "toolfile_srcs": ["//core/quality/testdata/profiles/scala:strict", "@maven//:org_scala_lang_scala_library_2_13_10", "//core/quality/tiers/scalafix:strict.conf"],
        "toolfile_rels": ["dx-scalafix/owned/core/quality/testdata/profiles/scala/libstrict.jar", "dx-scalafix/aux/0-scala-library.jar", ""],
        "config_tools": ["scalafix"],
        "config_files": ["//core/quality/tiers/scalafix:strict.conf"],
        "expected_file": ":matrix/matrix_scala_scalafix_profile_strict.expected.txt",
    },
    {
        "name": "matrix_csharp_typecheck_pass",
        "generated": {
            "matrix/csc_clean.cs": "// Seed C# typecheck fixture.\nnamespace Fixtures.Csc;\n\npublic static class Greeter\n{\n}\n",
        },
        "capability": "typecheck",
        "stages": ["csc;csharp;matrix/csc_clean.cs"],
        "upstream_tools": ["csc"],
        "upstream_srcs": [":matrix/matrix_csharp_typecheck_pass.upstream.csc.txt"],
        "toolfile_tools": ["csc"],
        "toolfile_srcs": [":matrix/roslyn_exit_zero.txt"],
        "toolfile_rels": ["dx-roslyn/matrix_csharp_typecheck_pass.upstream.csc/exit"],
        "tool_names": ["csc"],
        "tool_binaries": ["//core/quality/testdata:fake_csharpier"],
        "expected_file": ":matrix/matrix_csharp_typecheck_pass.expected.txt",
        "linux_arm64": True,
        "macos_arm64": True,
        "windows_x86_64": True,
        "windows_arm64": True,
    },
]
