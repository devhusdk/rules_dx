"""Validates DX_QUALITY_SET and renders the bundles.bzl of the dx_quality repository."""

visibility(["//core/..."])

CAPABILITIES = ["format", "lint", "typecheck"]

def quality_set(raw):
    """Splits a comma list of family ids, dropping blanks and repeats."""
    ids = []
    for part in (raw or "").split(","):
        name = part.strip()
        if name and name not in ids:
            ids.append(name)
    return ids

def quality_set_error(ids, members):
    """Returns why the family ids cannot select a bundle, or an empty string."""
    if not ids:
        return "dx_quality: pass --repo_env=DX_QUALITY_SET=<family>[,<family>...] to name the families of the bundles; ids are " + ", ".join(sorted(members))
    unknown = [name for name in ids if name not in members]
    if unknown:
        return "dx_quality: unknown family id " + ", ".join(unknown) + " in --repo_env=DX_QUALITY_SET; ids are " + ", ".join(sorted(members))
    return ""

def _member(entry):
    """Returns the (bzl, symbol) of the member a family id runs."""
    return (entry["bzl"], entry.get("member", "MEMBER"))

def bundle_members(ids, members):
    """Lists the distinct members of the ids that have a capability, in id order."""
    found = []
    for name in ids:
        entry = members[name]
        if entry["capabilities"] and _member(entry) not in found:
            found.append(_member(entry))
    return found

def bundles_bzl(ids, members):
    """Renders bundles.bzl: the selected members and one bundle aspect per capability over the members that have it."""
    loaded = bundle_members(ids, members)
    lines = [
        '"""Quality bundles of DX_QUALITY_SET=' + ",".join(ids) + '."""',
        "",
        'load("@rules_dx//core/quality:real_core.bzl", "real_make_bundle_aspect", "real_make_guard_aspect")',
    ]
    for index, (bzl, symbol) in enumerate(loaded):
        lines.append('load("{}", _member_{} = "{}")'.format(bzl, index, symbol))
    lines += ["", "members = [{}]".format(", ".join(["_member_" + str(index) for index in range(len(loaded))])), "", "guard = real_make_guard_aspect(members)"]
    for capability in CAPABILITIES:
        indexes = [index for index, member in enumerate(loaded) if capability in _capabilities(ids, members, member)]
        lines.append("")
        if indexes:
            lines.append('{} = real_make_bundle_aspect("{}", [{}], guard, skip_tagged = True)'.format(capability, capability, ", ".join(["_member_" + str(index) for index in indexes])))
        else:
            lines += [
                "def _no_{}_impl(target, ctx):".format(capability),
                '    fail("DX_QUALITY_SET={} has no {} member")'.format(",".join(ids), capability),
                "",
                '{} = aspect(implementation = _no_{}_impl, doc = "Fails: no selected family has a {} member.")'.format(capability, capability, capability),
            ]
    return "\n".join(lines) + "\n"

def _capabilities(ids, members, member):
    """Unions the capabilities of the selected ids that run the member."""
    found = []
    for name in ids:
        if _member(members[name]) == member:
            found += [cap for cap in members[name]["capabilities"] if cap not in found]
    return found

def _dx_quality_repo_impl(rctx):
    members = json.decode(rctx.attr.members)
    ids = quality_set(rctx.getenv("DX_QUALITY_SET"))
    error = quality_set_error(ids, members)
    if error:
        fail(error)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", "")
    rctx.file("bundles.bzl", bundles_bzl(ids, members))
    return rctx.repo_metadata(reproducible = False)

dx_quality_repo = repository_rule(
    implementation = _dx_quality_repo_impl,
    attrs = {"members": attr.string(mandatory = True, doc = "JSON of family id to its bzl label and capabilities.")},
    environ = ["DX_QUALITY_SET"],
    doc = "Generates bundles.bzl with the format, lint and typecheck bundle aspects of the families in --repo_env=DX_QUALITY_SET.",
)
