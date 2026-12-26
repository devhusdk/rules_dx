"""oci_image_quality with its check targets."""

load("//core:wrapper.bzl", "dx_declare_checked")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/oci_image.bzl", _OCI_IMAGE_MEMBER = "MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":image_quality.bzl", "OCI_IMAGE", _oci_image_quality = "oci_image_quality")

visibility("private")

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

def oci_image_quality(name, **kwargs):
    """Owns the image config of one OCI image for dx lint; findings land on the BUILD file."""
    dx_declare_checked(_oci_image_quality, name = name, checks = _OCI_IMAGE_CHECKS, **kwargs)
