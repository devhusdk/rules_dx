"""Owns one OCI image for dx lint."""

load("//core/quality:sources.bzl", "QualitySourcesInfo", "check_direct_sources")
load(":image_providers.bzl", "OciImageQualityInfo")

visibility("private")

OCI_IMAGE = "oci_image"

def _oci_image_quality_impl(ctx):
    who = "oci_image " + str(ctx.attr.image.label) + ": "
    layouts = ctx.attr.image[DefaultInfo].files.to_list()
    if len(layouts) != 1 or not layouts[0].is_directory:
        fail(who + "image must be an OCI layout directory")
    if len(ctx.files.build_files) == 0:
        fail(who + "the package must have a BUILD file named BUILD or BUILD.bazel")
    direct_sources = {OCI_IMAGE: depset(ctx.files.build_files)}
    check_direct_sources(direct_sources, str(ctx.attr.image.label))
    return [
        DefaultInfo(),
        QualitySourcesInfo(direct_sources = direct_sources),
        OciImageQualityInfo(layout = layouts[0], name = ctx.attr.image.label.name, structure_tests = ctx.files.structure_tests),
    ]

oci_image_quality = rule(
    implementation = _oci_image_quality_impl,
    doc = "Owns the image config of one OCI image for dx lint; findings land on the BUILD file.",
    attrs = {
        "build_files": attr.label_list(allow_files = True, mandatory = True, doc = "The BUILD file of the package."),
        "image": attr.label(mandatory = True, doc = "An OCI image layout directory."),
        "structure_tests": attr.label_list(allow_files = [".yaml", ".yml", ".json"], doc = "container-structure-test configs that dx typecheck runs against the image."),
    },
)
