"""The deno extension: the remote modules of a deno.lock, downloaded by checksum."""

visibility(["//javascript/..."])

_JSR = "https://jsr.io/"

_VERSIONS = ["4", "5"]

_JSON = {"content-type": "application/json"}

def lock_entries(lock):
    """Returns the files a decoded deno.lock names as struct(jsr, remote, redirects, error)."""
    if lock.get("version") not in _VERSIONS:
        return struct(error = "deno.lock version {} is not one of {}; write it again with a current deno".format(lock.get("version"), ", ".join(_VERSIONS)))
    if lock.get("npm"):
        return struct(error = "npm: dependencies in deno.lock are not supported: " + ", ".join(sorted(lock["npm"].keys())))
    jsr = []
    for key, value in sorted(lock.get("jsr", {}).items()):
        name, _, version = key.rpartition("@")
        scope, _, package = name.partition("/")
        jsr.append(struct(package = package, scope = scope.removeprefix("@"), sha256 = value["integrity"], version = version))
    remote = sorted(lock.get("remote", {}).items())
    for url, _ in remote:
        if not url.startswith("https://") and not url.startswith("http://"):
            return struct(error = "deno.lock: remote module {} is not an http or https URL".format(url))
    return struct(error = None, jsr = jsr, redirects = sorted(lock.get("redirects", {}).items()), remote = remote)

def manifest_entries(base, meta):
    """Returns (url, sha256) of each file a decoded <version>_meta.json lists below base."""
    return [
        (base + path, info["checksum"].removeprefix("sha256-"))
        for path, info in sorted(meta["manifest"].items())
    ]

def _deno_lock_impl(rctx):
    entries = lock_entries(json.decode(rctx.read(rctx.attr.lock)))
    if entries.error:
        fail("{}: {}".format(rctx.attr.lock, entries.error))
    index = []
    pending = []

    def add(url, headers):
        file = "files/{}".format(len(index))
        index.append({"file": file, "headers": headers, "url": url})
        return file

    def fetch(url, sha256, headers):
        pending.append(rctx.download(url = url, output = add(url, headers), sha256 = sha256, block = False))

    metas = []
    versions = {}
    for package in entries.jsr:
        name = "@{}/{}".format(package.scope, package.package)
        url = "{}{}/{}_meta.json".format(_JSR, name, package.version)
        file = add(url, _JSON)
        rctx.download(url = url, output = file, sha256 = package.sha256)
        metas.append(("{}{}/{}".format(_JSR, name, package.version), file))
        versions.setdefault(name, (package.scope, package.package, []))[2].append(package.version)
    for name, (scope, package, found) in versions.items():
        rctx.file(add("{}{}/meta.json".format(_JSR, name), _JSON), json.encode({"name": package, "scope": scope, "versions": {version: {} for version in found}}))
    for base, file in metas:
        for url, sha256 in manifest_entries(base, json.decode(rctx.read(file))):
            fetch(url, sha256, {})
    for url, sha256 in entries.remote:
        fetch(url, sha256, {})
    for url, target in entries.redirects:
        rctx.file(add(url, {"location": target}), "")
    for download in pending:
        download.wait()
    rctx.file("index.json", json.encode(index))
    rctx.file("BUILD.bazel", """load("@rules_dx//javascript/private/deno:defs.bzl", "deno_dependencies")

deno_dependencies(
    name = "deps",
    files = glob(["files/*"], allow_empty = True),
    index = "index.json",
    visibility = ["//visibility:public"],
)
""")
    return rctx.repo_metadata(reproducible = True)

_deno_lock = repository_rule(
    implementation = _deno_lock_impl,
    attrs = {"lock": attr.label(mandatory = True, allow_single_file = True)},
)

def _deno_impl(mctx):
    for mod in mctx.modules:
        for tag in mod.tags.lock:
            _deno_lock(name = tag.name, lock = tag.lock)
    return mctx.extension_metadata(reproducible = True)

deno = module_extension(
    implementation = _deno_impl,
    doc = "Fetches the jsr: and https: modules of deno.lock files.",
    tag_classes = {"lock": tag_class(
        doc = "One deno.lock; its modules are @<name>//:deps.",
        attrs = {
            "lock": attr.label(mandatory = True, allow_single_file = True, doc = "The deno.lock file."),
            "name": attr.string(mandatory = True, doc = "Repository name."),
        },
    )},
)
