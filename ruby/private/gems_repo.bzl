"""The cached repository rule that builds one Bundler tree from the dx lock of one gem set."""

load("@dx_pins_data//:dx_ruby.bzl", "DATA")
load("//core:fetch_files.bzl", "fetch_files")
load("//core:host.bzl", "host_cell")
load("//core:package_metadata.bzl", "with_package_metadata", "write_locked_metadata")
load(":cargo_lock.bzl", "cargo_crates")

visibility(["//ruby/..."])

_BUNDLER = DATA["archives"]["bundler"]

_REMOTE = "https://rubygems.org/"

_CACHE = "vendor/cache"

_BINSTUBS = "bin/private"

_SHIM_THE_INSTALL_DELETES = "bundler"

_CRATE_URL = "https://static.crates.io/crates/{name}/{name}-{version}.crate"

_RUNTIME_ENV = {"BUNDLE_FROZEN": "true"}

def _gemfile(packages):
    lines = ["source \"%s\"" % _REMOTE.rstrip("/"), ""]
    for package in packages:
        lines.append("gem \"%s\", \"= %s\"" % (package["name"], package["version"]))
    return "\n".join(lines) + "\n"

def locked_gem(package, host):
    """Returns the archive a host installs for one locked gem, with its full name and the platform of a platform build, or None when the gem has no build for the host."""
    pins = [pin for pin in package.get("archives", []) if pin.get("platform", host) == host]
    if len(pins) != 1:
        return None
    full_name = pins[0]["urls"][0].rpartition("/")[2].removesuffix(".gem") if "platform" in pins[0] else "%s-%s" % (package["name"], package["version"])
    return struct(
        full_name = full_name,
        pin = pins[0],
        platform = full_name.removeprefix("%s-%s" % (package["name"], package["version"])).removeprefix("-"),
        version = full_name.removeprefix(package["name"] + "-"),
    )

def _gemfile_lock(packages, installed):
    lines = ["GEM", "  remote: " + _REMOTE, "  specs:"]
    for package, gem in zip(packages, installed):
        lines.append("    %s (%s)" % (package["name"], gem.version))
        deps = package.get("extra", {}).get("gem_deps", {})
        for dep in sorted(deps):
            lines.append("      %s (%s)" % (dep, deps[dep]) if deps[dep] else "      " + dep)
    platforms = sorted({gem.platform: True for gem in installed if gem.platform}.keys())
    lines += ["", "PLATFORMS", "  ruby"] + ["  " + platform for platform in platforms] + ["", "DEPENDENCIES"]
    for package in packages:
        lines.append("  %s (= %s)" % (package["name"], package["version"]))
    lines += ["", "CHECKSUMS"]
    for package, gem in zip(packages, installed):
        lines.append("  %s (%s) sha256=%s" % (package["name"], gem.version, gem.pin["sha256"]))
    lines += ["", "BUNDLED WITH", "   " + _BUNDLER["version"], ""]
    return "\n".join(lines)

def _gem_path(full_name):
    return "%s/%s.gem" % (_CACHE, full_name)

def _download(pin, full_name):
    return struct(
        canonical_id = " ".join(pin["urls"]),
        path = _gem_path(full_name),
        sha256 = pin["sha256"],
        urls = pin["urls"],
    )

def has_native_extension(metadata):
    """Whether the YAML metadata of a gem names an extension to compile."""
    return "\nextensions: []\n" not in metadata

def _cargo_locks(rctx, data):
    """Reads the Cargo.lock files at the root and in the ext/ directories of an unpacked gem."""
    directories = [rctx.path(data)]
    ext = rctx.path(data + "/ext")
    if ext.exists:
        directories += ext.readdir()
    locks = [directory.get_child("Cargo.lock") for directory in directories]
    return [rctx.read(lock) for lock in locks if lock.exists]

def _contents(rctx, full_name):
    """Reads from one gem the names in its bin/ and exe/ directories, whether it has a native extension, and its Cargo.lock files."""
    unpacked = "_unpacked/" + full_name
    rctx.extract(_gem_path(full_name), output = unpacked, type = "tar")
    rctx.extract(unpacked + "/metadata.gz", output = unpacked + "/metadata")
    data = rctx.path(unpacked + "/data.tar.gz")
    found = []
    if data.exists:
        rctx.extract(data, output = unpacked + "/data", type = "tar.gz")
        for directory in ["bin", "exe"]:
            child = rctx.path(unpacked + "/data/" + directory)
            if child.exists:
                found += [executable.basename for executable in child.readdir()]
    return struct(
        executables = found,
        native = has_native_extension(rctx.read(unpacked + "/metadata/metadata")),
        cargo_locks = _cargo_locks(rctx, unpacked + "/data") if data.exists else [],
    )

def executable_names(listings):
    """The sorted bin shim names of the gem executables listed per gem, each once, as bin/ and exe/ or two gems may share a name, without the shim the install deletes."""
    return sorted({name: True for listing in listings for name in listing if name != _SHIM_THE_INSTALL_DELETES}.keys())

def _rust_crates(packages, contents):
    """Returns the download of each crate that the gems with a Rust extension pin, by its path."""
    crates = {}
    for package, gem in zip(packages, contents):
        if "rb_sys" not in package.get("extra", {}).get("gem_deps", {}) or not gem.native:
            continue
        if not gem.cargo_locks:
            fail("gem %s builds with rb_sys and ships no Cargo.lock, so its crates cannot be pinned" % package["name"])
        for text in gem.cargo_locks:
            found = cargo_crates(text)
            if found.problems:
                fail("gem %s: %s" % (package["name"], "; ".join(found.problems)))
            for crate in found.crates:
                path = "rust_crates/%s-%s.crate" % (crate.name, crate.version)
                url = _CRATE_URL.format(name = crate.name, version = crate.version)
                crates[path] = struct(canonical_id = url, path = path, sha256 = crate.sha256, urls = [url])
    return crates

def _ruby_gems_impl(rctx):
    lock = json.decode(rctx.attr.lock)
    packages = sorted(lock["packages"], key = lambda package: package["name"])
    name = rctx.original_name
    bundler = "bundler-" + _BUNDLER["version"]
    downloads = {bundler: _download(_BUNDLER, bundler)}
    host = host_cell(rctx)
    installed = []
    for package in packages:
        gem = locked_gem(package, host)
        if not gem:
            fail("gem %s %s of hub %s has no build for %s" % (package["name"], package["version"], name, host))
        installed.append(gem)
        downloads[gem.full_name] = _download(gem.pin, gem.full_name)
    full_names = [gem.full_name for gem in installed]
    fetch_files(rctx, downloads.values())
    contents = [_contents(rctx, full_name) for full_name in full_names]
    rctx.delete("_unpacked")
    crates = _rust_crates(packages, contents)
    fetch_files(rctx, [crates[path] for path in sorted(crates)])
    locked_gems = [full_name for full_name in full_names if full_name != bundler]
    gems = [":" + full_name for full_name in locked_gems + [bundler]]
    fragments = ["rb_gem(\n    name = %r,\n    gem = %r,\n)\n" % (full_name, _gem_path(full_name)) for full_name in locked_gems]
    fragments.append("rb_gem_install(\n    name = %r,\n    gem = %r,\n)\n" % (bundler, _gem_path(bundler)))
    native_gems = json.decode(rctx.attr.native_gems)
    for package, gem in zip(packages, contents):
        if package["name"] in native_gems and not gem.native:
            fail("ruby.native_gem names the gem %s of hub %s, which has no native extension" % (package["name"], name))
    settings = {gem: "native_gem-" + gem for gem in native_gems}
    fragments += ["native_gem(\n    name = %r,\n    gem = %r,\n    libs = %r,\n    options = %r,\n)\n" % (settings[gem], gem, native["libs"], native["options"]) for gem, native in native_gems.items()]
    preload = [":" + target for target in settings.values()]
    if crates:
        fragments.append("rust_gems(\n    name = \"rust_gems\",\n    crates = %r,\n)\n" % sorted(crates))
        preload.append(":rust_gems")
    gemfile = rctx.attr.gemfile
    rctx.file(gemfile, _gemfile(packages))
    rctx.file(gemfile + ".lock", _gemfile_lock(packages, installed))
    write_locked_metadata(rctx, lock["ecosystem"], packages)
    rctx.file("BUILD.bazel", with_package_metadata("\n".join([
        "load(\"@rules_dx//ruby/private:native_gem.bzl\", \"native_gem\")",
        "load(\"@rules_dx//ruby/private:rust_gems.bzl\", \"rust_gems\")",
        "load(\"@rules_ruby//ruby:defs.bzl\", \"rb_bundle_install\", \"rb_gem\", \"rb_gem_install\")",
        "",
        "package(default_visibility = [\"//visibility:public\"])",
        "",
        "rb_bundle_install(\n    name = %r,\n    gemfile = %r,\n    gemfile_lock = %r,\n    gems = %r,\n    env = %r,\n    native_extensions = %r,\n    preload = %r,\n)\n" % (name, gemfile, gemfile + ".lock", gems, _RUNTIME_ENV, any([gem.native for gem in contents]), preload),
    ] + fragments), [package["name"] for package in packages]))
    for package in packages:
        rctx.file("%s/BUILD.bazel" % package["name"], with_package_metadata("\n".join([
            "package(default_visibility = [\"//visibility:public\"])",
            "",
            "alias(\n    name = %r,\n    actual = %r,\n)\n" % (package["name"], "//:" + name),
        ]), [package["name"]]))
    binaries = []
    for executable in executable_names([gem.executables for gem in contents]):
        rctx.file("%s/%s" % (_BINSTUBS, executable))
        binaries.append("rb_binary(\n    name = %r,\n    main = %r,\n    deps = [%r],\n)\n" % (executable, "private/" + executable, "//:" + name))
    rctx.file("bin/BUILD.bazel", "\n".join([
        "load(\"@rules_ruby//ruby:defs.bzl\", \"rb_binary\")",
        "",
        "package(default_visibility = [\"//visibility:public\"])",
        "",
    ] + binaries))
    return rctx.repo_metadata(reproducible = True)

ruby_gems = repository_rule(
    implementation = _ruby_gems_impl,
    doc = "Downloads each gem of a dx Ruby lock by its sha256 and the pinned Bundler, and installs them as one `rb_bundle_install` tree with an alias per gem and `bin` shims for gem executables.",
    attrs = {
        "gemfile": attr.string(mandatory = True, doc = "The Gemfile path the ruby lang.json hub declares."),
        "lock": attr.string(mandatory = True, doc = "The decoded dx Ruby lock as JSON text."),
        "native_gems": attr.string(default = "{}", doc = "The `libs` and `options` per gem of the `native_gem` tags, as JSON text."),
    },
)
