"""Merges the per target framework results of the C# and F# compile aspects."""

load("@bazel_skylib//lib:structs.bzl", "structs")
load("//core/quality:sources.bzl", "forwarded_upstream")

visibility("private")

def _tfm_sort_key(tfm):
    """Orders target frameworks by version, so net8.0 sorts before net10.0."""
    digits = ""
    for char in tfm.elems():
        if char.isdigit():
            digits += char
        elif char == "." or digits:
            break
    head = tfm.partition(".")[0]
    major = int(digits) if digits else 0
    if tfm.startswith("netstandard"):
        return (0, major, tfm)
    if tfm.startswith("net") and "." in tfm and head[3:].isdigit():
        return (2, major, tfm)
    return (1, major, tfm)

def merged_tfm_info(attrs, tfm_provider):
    """Returns tfm_provider, whose fields are lists with one entry per tfms entry, merged over the upstream and dx_tfm_variants of a forwarder, else None. The first entry of a framework wins."""
    upstream = forwarded_upstream(attrs, tfm_provider)
    if upstream == None:
        return None
    variants = getattr(attrs, "dx_tfm_variants", None) or []
    if type(variants) != "list":
        variants = [variants]
    by_tfm = {}
    for info in [upstream[tfm_provider]] + [variant[tfm_provider] for variant in variants if tfm_provider in variant]:
        fields = structs.to_dict(info)
        for i, tfm in enumerate(info.tfms):
            if tfm not in by_tfm:
                by_tfm[tfm] = {field: values[i] for field, values in fields.items()}
    entries = [by_tfm[tfm] for tfm in sorted(by_tfm, key = _tfm_sort_key)]
    return tfm_provider(**{field: [entry[field] for entry in entries] for field in entries[0]})
