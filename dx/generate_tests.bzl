"""Tests for the runfiles of //dx:generate."""

load("//core/private/testing:defs.bzl", "starlark_test")
load("//core/private/testing:providers.bzl", "DxSubjectInfo")

visibility("private")

def _generate_runfiles_subject_impl(ctx):
    files = ctx.attr.run[DefaultInfo].default_runfiles.files.to_list()
    go_deps = [f for f in files if "+go_deps+" in f.owner.repo_name]
    go_sdk = [f for f in files if "go_sdk" in f.owner.repo_name]
    launcher = [f for f in files if f.owner.package == "cli/launcher" or f.extension == "launch"]
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {
            "go_deps_files": str(len(go_deps)),
            "go_sdk_files": str(len(go_sdk)),
            "launcher_files": str(len(launcher)),
        }),
    ]

_generate_runfiles_subject = rule(
    implementation = _generate_runfiles_subject_impl,
    doc = "Reports the go_deps, Go SDK and native launcher files in the runfiles of a generate target.",
    attrs = {
        "run": attr.label(mandatory = True, doc = "The generate target."),
    },
)

def dx_generate_tests(name, size = "small"):
    """Declares the //dx:generate runfiles test."""
    _generate_runfiles_subject(
        name = name + "_runfiles_subject",
        run = ":generate_check",
        testonly = True,
    )
    starlark_test(
        name = name + "_runfiles",
        size = size,
        mode = "analysis",
        subjects = [":" + name + "_runfiles_subject"],
        expected_observations = "\n".join([
            "subject //dx:" + name + "_runfiles_subject",
            "field go_deps_files=0",
            "field go_sdk_files=0",
            "field launcher_files=0",
            "aspect_field aspect_seen=True",
            "aspect_field field_count=3",
            "aspect_field has_subject=True",
            "aspect_field subject_label=//dx:" + name + "_runfiles_subject",
            "aspect_field transitive_count=0",
        ]),
    )
