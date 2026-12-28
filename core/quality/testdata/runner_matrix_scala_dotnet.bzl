"""Scala plus .NET cohort matrix cells."""

visibility("private")

SCALA_DOTNET_CASES = [
    {
        "name": "matrix_scala_scalafix_profile",
        "srcs": ["//core/quality/testdata/profiles/scala:Strict.scala"],
        "capability": "lint",
        "stages": ["scalafix;scala;core/quality/testdata/profiles/scala/Strict.scala"],
        "tool_names": ["scalafix"],
        "args_tool": "scalafix",
        "args_values": ["--scalac-options", "-Wunused"],
        "tool_binaries": ["@dx_scala_toolchains//:scalafix_impl"],
        "toolfile_tools": ["scalafix", "scalafix", "scalafix"],
        "toolfile_srcs": ["//core/quality/testdata/profiles/scala:strict", "@maven//:org_scala_lang_scala_library", "//core/quality/configs/scalafix:config.conf"],
        "toolfile_rels": ["dx-scalafix/owned/core/quality/testdata/profiles/scala/libstrict.jar", "dx-scalafix/aux/0-scala-library.jar", ""],
        "config_tools": ["scalafix"],
        "config_files": ["//core/quality/configs/scalafix:config.conf"],
    },
    {
        "name": "matrix_scala_root_one_rule",
        "srcs": ["//core/quality/testdata/profiles/scala:Strict.scala"],
        "capability": "lint",
        "stages": ["scalafix;scala;core/quality/testdata/profiles/scala/Strict.scala"],
        "tool_names": ["scalafix"],
        "tool_binaries": ["@dx_scala_toolchains//:scalafix_impl"],
        "toolfile_tools": ["scalafix"],
        "toolfile_srcs": [":scalafix_cfg/.scalafix.conf"],
        "toolfile_rels": [".scalafix.conf"],
        "config_tools": ["scalafix"],
        "config_files": [":scalafix_cfg/.scalafix.conf"],
        "config_rels": [".scalafix.conf"],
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
        "linux_arm64": True,
        "macos_arm64": True,
        "windows_x86_64": True,
        "windows_arm64": True,
    },
]
