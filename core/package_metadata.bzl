"""The file names of licence texts and the package metadata a fetched archive's targets carry, apart from //core:license.bzl so cached repository rules load nothing else."""

visibility(["//core/...", "//deploy/...", "//php/...", "//tools/prebuilt/..."])

_TEXT_PREFIXES = ["LICENSE", "LICENCE", "COPYING", "NOTICE"]

def license_text_name(basename):
    """Returns whether a file name is a license or notice text."""
    upper = basename.upper()
    for prefix in _TEXT_PREFIXES:
        if upper.startswith(prefix):
            return True
    return False

_METADATA_PACKAGE = "_dx_package_metadata"

_METADATA = """load("@package_metadata//licenses/rules:license.bzl", "license")
load("@package_metadata//rules:package_metadata.bzl", "package_metadata")

package_metadata(
    name = "package_metadata",
    attributes = {attributes},
    purl = {purl},
    visibility = ["//visibility:public"],
)
"""

_LICENSE = """
license(
    name = {name},
    kind = {kind},
    text = {text},
)
"""

def write_package_metadata(rctx, license, texts, purl):
    """Points every target of a fetched repository at package metadata whose license targets hold its licence texts.

    The targets live in their own package, as gazelle's _gazelle_generated does, so they cannot clash with the
    archive's own; the texts are linked into it because their package need not export them. One license target
    per text keeps a NOTICE beside the licence it goes with.

    Args:
      rctx: repository context of the fetched archive.
      license: SPDX id of the archive's licence.
      texts: repository paths of the licence texts; empty means the licence-named files at the root.
      purl: package URL of the archive.
    """
    texts = texts or sorted([entry.basename for entry in rctx.path(".").readdir() if not entry.is_dir and license_text_name(entry.basename)])
    if not texts:
        fail("{} sets license but ships no licence text at its root".format(rctx.name))
    missing = [text for text in texts if not rctx.path(text).exists]
    if missing:
        fail("{} does not ship the licence texts {}".format(rctx.name, ", ".join(missing)))
    kind = "@package_metadata//licenses/spdx:" + license
    names = ["license_" + text.replace("/", "_") for text in texts]
    rctx.file("REPO.bazel", "repo(default_package_metadata = [{}])\n".format(repr("//{}:package_metadata".format(_METADATA_PACKAGE))))
    for text in texts:
        rctx.symlink(text, _METADATA_PACKAGE + "/" + text)
    rctx.file(_METADATA_PACKAGE + "/BUILD.bazel", _METADATA.format(attributes = repr([":" + name for name in names]), purl = repr(purl)) + "".join([
        _LICENSE.format(name = repr(name), kind = repr(kind), text = repr(text))
        for name, text in zip(names, texts)
    ]))
