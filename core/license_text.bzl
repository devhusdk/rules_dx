"""Which files of a package are license texts, apart from //core:package_metadata.bzl so the key of a cached repository rule does not list the consumers of this file."""

load(":package_metadata.bzl", "license_text_name")

visibility(["//...", "@rules_rs//..."])

def license_text_path(path):
    """Returns whether a file is a license or notice text, or lies in a directory named like one, such as LICENSES/."""
    return any([license_text_name(part) for part in path.split("/")])
