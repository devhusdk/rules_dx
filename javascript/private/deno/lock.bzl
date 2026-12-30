"""The deno extension: the remote modules and npm packages of a deno.lock, downloaded by checksum."""

visibility(["//javascript/..."])

_JSR = "https://jsr.io/"

_VERSIONS = ["4", "5"]

_JSON = {"content-type": "application/json"}

_NPM = "https://registry.npmjs.org/"

_NPM_OS = {"linux": "linux", "macos": "darwin", "windows": "win32"}

_NPM_CPU = {"arm64": "arm64", "x86_64": "x64"}

def npm_platforms(cells):
    """Returns the "<os>/<cpu>" npm names of the pins.json cell names."""
    found = []
    for cell in cells:
        os, _, cpu = cell.partition("_")
        found.append("{}/{}".format(_NPM_OS[os], _NPM_CPU[cpu]))
    return sorted(found)

def _allows(values, value):
    if "!" + value in values:
        return False
    return value in values or all([entry.startswith("!") for entry in values])

def _runs_on(package, platforms):
    for platform in platforms:
        os, _, cpu = platform.partition("/")
        if _allows(package.get("os", []), os) and _allows(package.get("cpu", []), cpu):
            return True
    return False

def _npm_entries(packages, platforms):
    found = {}
    for key, value in sorted(packages.items()):
        at = key.find("@", 1)
        name = key[:at]
        version = key[at + 1:].partition("_")[0]
        if not value.get("integrity"):
            return struct(error = "deno.lock: npm package {} has no integrity".format(key))
        found[(name, version)] = struct(
            integrity = value["integrity"],
            name = name,
            url = value.get("tarball", "{}{}/-/{}-{}.tgz".format(_NPM, name, name.rpartition("/")[2], version)),
            version = version,
            wanted = _runs_on(value, platforms),
        )
    return struct(error = None, packages = found.values())

def lock_entries(lock, platforms):
    """Returns the files a decoded deno.lock names as struct(jsr, npm, remote, redirects, error)."""
    if lock.get("version") not in _VERSIONS:
        return struct(error = "deno.lock version {} is not one of {}; write it again with a current deno".format(lock.get("version"), ", ".join(_VERSIONS)))
    npm = _npm_entries(lock.get("npm", {}), platforms)
    if npm.error:
        return struct(error = npm.error)
    jsr = []
    for key, value in sorted(lock.get("jsr", {}).items()):
        name, _, version = key.rpartition("@")
        scope, _, package = name.partition("/")
        jsr.append(struct(package = package, scope = scope.removeprefix("@"), sha256 = value["integrity"], version = version))
    remote = sorted(lock.get("remote", {}).items())
    for url, _ in remote:
        if not url.startswith("https://") and not url.startswith("http://"):
            return struct(error = "deno.lock: remote module {} is not an http or https URL".format(url))
    return struct(error = None, jsr = jsr, npm = npm.packages, redirects = sorted(lock.get("redirects", {}).items()), remote = remote)

def manifest_entries(base, meta):
    """Returns (url, sha256) of each file a decoded <version>_meta.json lists below base."""
    return [
        (base + path, info["checksum"].removeprefix("sha256-"))
        for path, info in sorted(meta["manifest"].items())
    ]

def _deno_lock_impl(rctx):
    entries = lock_entries(json.decode(rctx.read(rctx.attr.lock)), rctx.attr.platforms)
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
    npm = []
    for package in entries.npm:
        entry = {"integrity": package.integrity, "name": package.name, "url": package.url, "version": package.version}
        if package.wanted:
            entry["file"] = "npm/{}.tgz".format(len(npm))
            pending.append(rctx.download(url = package.url, output = entry["file"], integrity = package.integrity, block = False))
        npm.append(entry)
    for download in pending:
        download.wait()
    rctx.file("index.json", json.encode({"modules": index, "npm": npm}))
    rctx.file("BUILD.bazel", """load("@rules_dx//javascript/private/deno:defs.bzl", "deno_dependencies")

deno_dependencies(
    name = "deps",
    files = glob(["files/*", "npm/*"], allow_empty = True),
    index = "index.json",
    visibility = ["//visibility:public"],
)
""")
    return rctx.repo_metadata(reproducible = True)

_deno_lock = repository_rule(
    implementation = _deno_lock_impl,
    attrs = {
        "lock": attr.label(mandatory = True, allow_single_file = True),
        "platforms": attr.string_list(mandatory = True),
    },
)

def _deno_impl(mctx):
    platforms = npm_platforms(json.decode(mctx.read(Label("//javascript:pins.json")))["cells"])
    for mod in mctx.modules:
        for tag in mod.tags.lock:
            _deno_lock(name = tag.name, lock = tag.lock, platforms = platforms)
    return mctx.extension_metadata(reproducible = True)

deno = module_extension(
    implementation = _deno_impl,
    doc = "Fetches the jsr:, npm: and https: modules of deno.lock files.",
    tag_classes = {"lock": tag_class(
        doc = "One deno.lock; its modules are @<name>//:deps.",
        attrs = {
            "lock": attr.label(mandatory = True, allow_single_file = True, doc = "The deno.lock file."),
            "name": attr.string(mandatory = True, doc = "Repository name."),
        },
    )},
)
