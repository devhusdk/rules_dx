"""Files of PyPI packages in the dep_group that a python_test names."""

load("@rules_py//py/private:transitions.bzl", "python_transition")

visibility(["//python/tests/conformance"])

def _dep_group_files_impl(ctx):
    infos = [dep[DefaultInfo] for dep in ctx.attr.deps]
    return [DefaultInfo(
        files = depset(transitive = [info.files for info in infos]),
        runfiles = ctx.runfiles().merge_all([info.default_runfiles for info in infos]),
    )]

dep_group_files = rule(
    implementation = _dep_group_files_impl,
    cfg = python_transition,
    doc = "Builds deps in the configuration of a python_test with dep_group, for a test that needs the packages without a venv and a launcher around them.",
    attrs = {
        "dep_group": attr.string(mandatory = True, doc = "The dep_group of the hub that provides deps."),
        "deps": attr.label_list(mandatory = True, doc = "Packages of the hub."),
        "python_version": attr.string(doc = "The Python version, or empty for the configured one."),
    },
)
