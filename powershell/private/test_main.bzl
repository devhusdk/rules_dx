"""The script that a powershell_test starts with."""

load("@rules_powershell//powershell:defs.bzl", "PwshInfo")
load("//core:rlocation.bzl", "rlocation_path")

visibility("private")

def _pwsh_test_main_impl(ctx):
    if len(ctx.files.srcs) != 1:
        fail("%s: srcs must hold exactly one file" % ctx.label)
    script = ctx.files.srcs[0]
    main = ctx.actions.declare_file(ctx.label.name + ".ps1")
    ctx.actions.expand_template(
        template = ctx.file._template,
        output = main,
        substitutions = {"{SCRIPT}": rlocation_path(ctx, script).replace("'", "''")},
    )
    libraries = ctx.attr._libraries
    return [
        DefaultInfo(
            files = depset([main]),
            runfiles = ctx.runfiles([main, script]).merge_all([library[DefaultInfo].default_runfiles for library in libraries]),
        ),
        PwshInfo(
            srcs = depset([main]),
            transitive_srcs = depset([main, script], transitive = [library[PwshInfo].transitive_srcs for library in libraries]),
            imports = depset(transitive = [library[PwshInfo].imports for library in libraries]),
        ),
        coverage_common.instrumented_files_info(ctx, extensions = ["ps1"], source_attributes = ["srcs"]),
    ]

pwsh_test_main = rule(
    implementation = _pwsh_test_main_impl,
    doc = "Writes the script that runs the one file in srcs, through Invoke-DxPester when it holds Pester blocks. It is both the source and a dependency of the pwsh_test.",
    attrs = {
        "srcs": attr.label_list(mandatory = True, allow_files = [".ps1"]),
        "_libraries": attr.label_list(
            default = [
                Label("//powershell/private/coverage:dx_coverage"),
                Label("//powershell/private/gallery:pester"),
            ],
            providers = [PwshInfo],
        ),
        "_template": attr.label(
            default = Label("//powershell/private/coverage:main.ps1"),
            allow_single_file = True,
        ),
    },
    provides = [PwshInfo],
)
