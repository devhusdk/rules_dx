"""The module extension that accepts licenses for restricted downloads."""

load("//core:license.bzl", "LICENSE_IDS", "TERMS_LABEL", "accepted_terms", "terms_errors", "unknown_ids")
load("//core:module_tags.bzl", "root_tags")
load("//core:repo.bzl", "hub_repo")

visibility(["//core"])

def _dx_licenses_impl(mctx):
    ids = []
    tags = []
    for tag in root_tags(mctx.modules, "accept"):
        unknown = unknown_ids(tag.ids)
        if unknown:
            fail("dx_licenses: unknown license id " + ", ".join(unknown) + "; the ids are " + ", ".join(LICENSE_IDS))
        ids.extend([name for name in tag.ids if name not in ids])
        tags.append(tag)
    terms = json.decode(mctx.read(Label(TERMS_LABEL)))
    errors = terms_errors(terms, tags)
    if errors:
        fail("\n".join(errors))
    hub_repo(name = "dx_licenses", files = {"BUILD.bazel": "", "accepted.json": json.encode(accepted_terms(terms, ids))})
    return mctx.extension_metadata(reproducible = True)

dx_licenses = module_extension(
    implementation = _dx_licenses_impl,
    doc = "Accepts licenses for restricted downloads. Only root-module tags count.",
    tag_classes = {
        "accept": tag_class(
            doc = "Accepts the listed license ids.",
            attrs = {
                "ids": attr.string_list(mandatory = True, doc = "License ids: " + ", ".join(LICENSE_IDS) + "."),
                "terms_sha256": attr.string_dict(doc = "The terms hash each id was accepted at, as `dx init --accept-license` writes it. A hash that no longer matches the license's current terms fails with the tag to re-accept."),
            },
        ),
    },
)
