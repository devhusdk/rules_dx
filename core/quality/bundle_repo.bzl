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

def _member_bzls(ids, members):
    """Lists the distinct bzl labels of the ids that have a capability, in id order."""
    bzls = []
    for name in ids:
        entry = members[name]
        if entry["capabilities"] and entry["bzl"] not in bzls:
            bzls.append(entry["bzl"])
    return bzls

def bundles_bzl(ids, members):
    """Renders bundles.bzl: one bundle aspect per capability over the members that have it."""
    bzls = _member_bzls(ids, members)
    lines = [
        '"""Quality bundles of DX_QUALITY_SET=' + ",".join(ids) + '."""',
        "",
        'load("@rules_dx//core/quality:real_core.bzl", "real_make_bundle_aspect")',
    ]
    for index, bzl in enumerate(bzls):
        lines.append('load("{}", _member_{} = "MEMBER")'.format(bzl, index))
    for capability in CAPABILITIES:
        indexes = [index for index, bzl in enumerate(bzls) if capability in _capabilities(ids, members, bzl)]
        lines.append("")
        if indexes:
            lines.append('{} = real_make_bundle_aspect("{}", [{}])'.format(capability, capability, ", ".join(["_member_" + str(index) for index in indexes])))
        else:
            lines += [
                "def _no_{}_impl(target, ctx):".format(capability),
                '    fail("DX_QUALITY_SET={} has no {} member")'.format(",".join(ids), capability),
                "",
                '{} = aspect(implementation = _no_{}_impl, doc = "Fails: no selected family has a {} member.")'.format(capability, capability, capability),
            ]
    return "\n".join(lines) + "\n"

def _capabilities(ids, members, bzl):
    """Unions the capabilities of the selected ids that share the bzl."""
    found = []
    for name in ids:
        if members[name]["bzl"] == bzl:
            found += [cap for cap in members[name]["capabilities"] if cap not in found]
    return found
