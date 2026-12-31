"""oci_image with its check targets."""

load("@rules_oci//oci:defs.bzl", _rules_oci_oci_image = "oci_image")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_public_tag", "dx_upstream_tags")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/oci_image.bzl", _OCI_IMAGE_MEMBER = "MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:pipeline.bzl", "HAS_CHECKS_TAG")
load(":image_quality.bzl", "OCI_IMAGE", _oci_image_quality = "oci_image_quality")

visibility(["//core/quality/testdata/oci_image"])

IMAGE_OWNER_SUFFIX = "_quality"

_OCI_IMAGE_SPECS = [(OCI_IMAGE,)]

_OCI_IMAGE_MEMBERS = [_OCI_IMAGE_MEMBER, _TEXT_MEMBER]

_oci_image_format_aspect = dx_check_aspect("format", _OCI_IMAGE_MEMBERS, _OCI_IMAGE_SPECS)
_oci_image_lint_aspect = dx_check_aspect("lint", _OCI_IMAGE_MEMBERS, _OCI_IMAGE_SPECS)
_oci_image_typecheck_aspect = dx_check_aspect("typecheck", _OCI_IMAGE_MEMBERS, _OCI_IMAGE_SPECS)

_oci_image_format_check = dx_check_rule("format", _oci_image_format_aspect)
_oci_image_lint_check = dx_check_rule("lint", _oci_image_lint_aspect)
_oci_image_typecheck_check = dx_check_rule("typecheck", _oci_image_typecheck_aspect)

_OCI_IMAGE_CHECKS = {
    "format": _oci_image_format_check,
    "lint": _oci_image_lint_check,
    "typecheck": _oci_image_typecheck_check,
}

def image_owner_tags(name, tags):
    """Returns the tags of the target that owns the config of an image. It keeps the no-<kind> tags as written, because dx reads them to know which checks its owner leaves out."""
    opt_outs = ["no-" + kind for kind in _OCI_IMAGE_CHECKS if "no-" + kind in tags]
    return dx_upstream_tags([tag for tag in tags if tag not in opt_outs]) + opt_outs + [dx_public_tag(name)]

def _declare_image(name, image_rule, structure_tests, tags, target_compatible_with = None, testonly = None, **kwargs):
    """Declares an image and the target that owns its config. The owner alone gets the tag of a checked target, because the image rule passes its tags on to targets that have no checks."""
    image_rule(
        name = name,
        tags = [tag for tag in tags if tag != HAS_CHECKS_TAG],
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        **kwargs,
    )
    _oci_image_quality(
        name = name + IMAGE_OWNER_SUFFIX,
        build_files = native.glob(["BUILD", "BUILD.bazel"], allow_empty = True),
        image = name,
        structure_tests = structure_tests,
        tags = image_owner_tags(name, tags),
        target_compatible_with = target_compatible_with,
        testonly = testonly,
        visibility = kwargs.get("visibility"),
    )

def checked_image(name, image_rule, structure_tests = [], **kwargs):
    """Declares an image with image_rule, and the checks of its config."""
    dx_declare_checked(
        _declare_image,
        name = name,
        checks = _OCI_IMAGE_CHECKS,
        checked_target = name + IMAGE_OWNER_SUFFIX,
        image_rule = image_rule,
        structure_tests = structure_tests,
        **kwargs,
    )

def oci_image(name, structure_tests = [], **kwargs):
    """Declares the oci_image of rules_oci with checks of its config. structure_tests lists container-structure-test configs that <name>.typecheck runs."""
    checked_image(name, _rules_oci_oci_image, structure_tests = structure_tests, **kwargs)
