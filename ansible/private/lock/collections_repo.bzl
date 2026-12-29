"""The cached repository rule that lays out the locked Galaxy collections."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:netrc.bzl", "netrc_auth")
load("//core:package_metadata.bzl", "with_package_metadata", "write_locked_metadata")

visibility(["//ansible/..."])

_NAME_CHARS = "abcdefghijklmnopqrstuvwxyz0123456789_"

_COLLECTION_BUILD = """\
package(default_visibility = ["//visibility:public"])

filegroup(
    name = "{name}",
    srcs = [{srcs}],
)

filegroup(
    name = "files",
    srcs = glob(
        ["{base}/**"],
        exclude = [
            "{base}/tests/**",
            "{base}/.github/**",
        ],
    ),
    visibility = ["//:__subpackages__"],
)
"""

_COLLECTIONS_BUILD = """\
package(default_visibility = ["//visibility:public"])

filegroup(
    name = "collections",
    srcs = [{srcs}],
)
"""

def _all_in(text, allowed):
    """Returns True when text is non-empty and only uses allowed characters."""
    if not text:
        return False
    for ch in text.elems():
        if ch not in allowed:
            return False
    return True

def ansible_split_name(name):
    """Splits 'ns.coll' into (ns, coll), or None when malformed."""
    if type(name) != "string":
        return None
    parts = name.split(".")
    if len(parts) != 2 or not _all_in(parts[0], _NAME_CHARS) or not _all_in(parts[1], _NAME_CHARS):
        return None
    return (parts[0], parts[1])

def ansible_manifest_error(package, manifest):
    """Returns why MANIFEST.json does not match the lock package, or None."""
    info = manifest.get("collection_info") if type(manifest) == "dict" else None
    if type(info) != "dict":
        return "%s: MANIFEST.json has no collection_info" % package["name"]
    actual = "%s.%s" % (info.get("namespace"), info.get("name"))
    if actual != package["name"]:
        return "%s: archive contains %s, not the locked collection" % (package["name"], actual)
    if info.get("version") != package["version"]:
        return "%s: archive is version %s but the lock says %s" % (package["name"], info.get("version"), package["version"])
    return None

def _dependencies(manifest):
    info = manifest.get("collection_info", {}) if manifest else {}
    return sorted((info.get("dependencies") or {}).keys())

def ansible_with_deps(name, manifests):
    """Returns the collection and every collection it needs, sorted."""
    found = {name: True}
    pending = [name]
    for _ in manifests:
        pending = {dep: True for current in pending for dep in _dependencies(manifests[current]) if dep not in found}
        found.update(pending)
    return sorted(found)

def ansible_missing_deps(packages, manifests):
    """Returns one message per dependency that no lock package provides."""
    locked = {package["name"]: True for package in packages}
    missing = []
    for package in packages:
        for dep in _dependencies(manifests.get(package["name"])):
            if dep not in locked:
                missing.append("%s depends on %s, which is not in the lock" % (package["name"], dep))
    return missing

def _labels(labels):
    return ", ".join(['"%s"' % label for label in labels])

def _fail(message):
    fail("ansible collections: " + message)

def _collections_repo_impl(rctx):
    lock = json.decode(rctx.attr.lock)
    packages = lock["packages"]
    manifests = {}
    for package in packages:
        name = package["name"]
        parts = ansible_split_name(name)
        if parts == None:
            _fail("%r is not namespace.collection in lowercase letters, digits and underscores" % name)
        root = "%s/ansible_collections/%s/%s" % ((name,) + parts)
        for archive in package.get("archives", []):
            fetch_pinned(
                rctx,
                urls = archive["urls"],
                auth = netrc_auth(rctx, archive["urls"]),
                sha256 = archive["sha256"],
                output = root,
                strip_prefix = archive.get("strip_prefix", ""),
                type = archive.get("type", "tar.gz"),
            )
        manifest_path = rctx.path(root + "/MANIFEST.json")
        if not manifest_path.exists:
            _fail("%s: archive has no MANIFEST.json at its root" % name)
        manifest = json.decode(rctx.read(manifest_path))
        mismatch = ansible_manifest_error(package, manifest)
        if mismatch:
            _fail(mismatch)
        manifests[name] = manifest
    missing = ansible_missing_deps(packages, manifests)
    if missing:
        _fail("\n".join(missing))
    write_locked_metadata(rctx, "ansible", packages)
    for name in manifests:
        rctx.file(name + "/BUILD.bazel", with_package_metadata(_COLLECTION_BUILD.format(
            name = name,
            base = "ansible_collections/" + name.replace(".", "/"),
            srcs = _labels(["//%s:files" % dep for dep in ansible_with_deps(name, manifests)]),
        ), [name]))
    rctx.file("BUILD.bazel", _COLLECTIONS_BUILD.format(srcs = _labels(["//" + name for name in manifests])))
    return rctx.repo_metadata(reproducible = True)

collections_repo = repository_rule(
    implementation = _collections_repo_impl,
    attrs = {
        "lock": attr.string(mandatory = True, doc = "The decoded dx lock as JSON text."),
    },
    doc = "Lays out the locked collections under <ns>.<coll>/ansible_collections/<ns>/<coll>/.",
)
