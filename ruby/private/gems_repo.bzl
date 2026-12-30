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

def _direct_gems(packages):
    return [package for package in packages if "gemfile" in package.get("extra", {})]

def gemfile_entry(package):
    """Returns the Gemfile text of one gem the workspace Gemfile names, with its groups and options."""
    declared = package["extra"]["gemfile"]
    options = declared.get("options", [])
    blocks = [option for option in options if option.startswith(("platforms ", "platform "))]
    arguments = ["\"%s\"" % package["name"], "\"= %s\"" % package["version"]]
    if "groups" in declared:
        arguments.append("group: [%s]" % ", ".join([repr(group) for group in declared["groups"]]))
    arguments += [option for option in options if option not in blocks]
    text = "gem " + ", ".join(arguments)
    for block in reversed(blocks):
        text = "%s do\n%s\nend" % (block, text)
    return text

def _gemfile(packages):
    lines = ["source \"%s\"" % _REMOTE.rstrip("/"), ""]
    lines += [gemfile_entry(package) for package in _direct_gems(packages)]
    return "\n".join(lines) + "\n"

def locked_gem(package, host, from_source = False):
    """Returns the archive a host installs for one locked gem, with its full name and the platform of a platform build, or None when the gem has no build for the host."""
    archives = package.get("archives", [])
    source = [pin for pin in archives if "platform" not in pin]
    built = [pin for pin in archives if pin.get("platform") == host]
    pins = source if source and (from_source or not built) else built
    if len(pins) != 1:
        return None
    full_name = pins[0]["urls"][0].rpartition("/")[2].removesuffix(".gem") if "platform" in pins[0] else "%s-%s" % (package["name"], package["version"])
    return struct(
        full_name = full_name,
        pin = pins[0],
        platform = full_name.removeprefix("%s-%s" % (package["name"], package["version"])).removeprefix("-"),
        version = full_name.removeprefix(package["name"] + "-"),
    )

_CROSS_CELLS = {"linux_arm64": "linux_x86_64", "linux_x86_64": "linux_arm64"}

def installed_gems(packages, host, from_source):
    """Returns per gem the builds to install: the host's, then the one of the other Linux CPU where it differs, or None when the host has no build."""
    installed = []
    for package in packages:
        source = package["name"] in from_source
        gem = locked_gem(package, host, source)
        cross = locked_gem(package, _CROSS_CELLS[host], source) if host in _CROSS_CELLS else None
        installed.append([gem] + ([cross] if cross and cross.full_name != gem.full_name else []) if gem else None)
    return installed

def _gemfile_lock(packages, installed):
    lines = ["GEM", "  remote: " + _REMOTE, "  specs:"]
    builds = [(package, gem) for package, gems in zip(packages, installed) for gem in gems]
    for package, gem in builds:
        lines.append("    %s (%s)" % (package["name"], gem.version))
        extra = package.get("extra", {})
        deps = extra.get("gem_platform_deps", {}).get(gem.pin.get("platform"), extra.get("gem_deps", {}))
        for dep in sorted(deps):
            lines.append("      %s (%s)" % (dep, deps[dep]) if deps[dep] else "      " + dep)
    platforms = sorted({gem.platform: True for _, gem in builds if gem.platform}.keys())
    lines += ["", "PLATFORMS", "  ruby"] + ["  " + platform for platform in platforms] + ["", "DEPENDENCIES"]
    for package in _direct_gems(packages):
        lines.append("  %s (= %s)" % (package["name"], package["version"]))
    lines += ["", "CHECKSUMS"]
    for package, gem in builds:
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

def _ignores_target_rbconfig(extension):
    """Whether RubyGems builds this extension file with Rake or CMake."""
    name = extension.lower()
    return "rakefile" in name or "mkrf_conf" in name or name == "cmakelists.txt"

def extension_files(metadata):
    """The base names of the files the YAML metadata of a gem lists as its extensions."""
    listed = metadata.split("\nextensions:\n", 1)
    names = []
    for line in listed[1].split("\n") if len(listed) == 2 else []:
        if not line.startswith("- "):
            break
        names.append(line[2:].strip("\"'").split("/")[-1])
    return names

def _cargo_locks(rctx, data):
    """Reads the Cargo.lock files at the root and in the ext/ directories of an unpacked gem."""
    directories = [rctx.path(data)]
    ext = rctx.path(data + "/ext")
    if ext.exists:
        directories += ext.readdir()
    locks = [directory.get_child("Cargo.lock") for directory in directories]
    return [rctx.read(lock) for lock in locks if lock.exists]

def _contents(rctx, full_name):
    """Reads from one gem the names in its bin/ and exe/ directories, its extensions and its Cargo.lock files."""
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
    metadata = rctx.read(unpacked + "/metadata/metadata")
    return struct(
        executables = found,
        extensions = extension_files(metadata),
        native = has_native_extension(metadata),
        cargo_locks = _cargo_locks(rctx, unpacked + "/data") if data.exists else [],
    )

def executable_names(listings):
    """The sorted bin shim names of the gem executables listed per gem, each once, as bin/ and exe/ or two gems may share a name, without the shim the install deletes."""
    return sorted({name: True for listing in listings for name in listing if name != _SHIM_THE_INSTALL_DELETES}.keys())

def _rust_crates(packages, contents):
    """Returns the download of each crate that the gems with a Rust extension pin, by its path."""
    crates = {}
    for package, gem in zip(packages, contents):
        uses_rb_sys = "rb_sys" in package.get("extra", {}).get("gem_deps", {})
        if not gem.native or not (uses_rb_sys or "Cargo.toml" in gem.extensions):
            continue
        if not gem.cargo_locks:
            fail("gem %s builds with Cargo and ships no Cargo.lock, so its crates cannot be pinned" % package["name"])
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
    if packages and not _direct_gems(packages):
        fail("the lock of hub %s marks no gem of its Gemfile; run `dx update --apply` to write it again" % name)
    bundler = "bundler-" + _BUNDLER["version"]
    downloads = {bundler: _download(_BUNDLER, bundler)}
    host = host_cell(rctx)
    native_gems = json.decode(rctx.attr.native_gems)
    installed = installed_gems(packages, host, native_gems)
    builds = []
    for package, gems in zip(packages, installed):
        if not gems:
            fail("gem %s %s of hub %s has no build for %s" % (package["name"], package["version"], name, host))
        for gem in gems:
            builds.append((package, gem))
            downloads[gem.full_name] = _download(gem.pin, gem.full_name)
    full_names = [gem.full_name for _, gem in builds]
    fetch_files(rctx, downloads.values())
    contents = [_contents(rctx, full_name) for full_name in full_names]
    rctx.delete("_unpacked")
    crates = _rust_crates([package for package, _ in builds], contents)
    fetch_files(rctx, [crates[path] for path in sorted(crates)])
    locked_gems = [full_name for full_name in full_names if full_name != bundler]
    gems = [":" + full_name for full_name in locked_gems + [bundler]]
    fragments = ["rb_gem(\n    name = %r,\n    gem = %r,\n)\n" % (full_name, _gem_path(full_name)) for full_name in locked_gems]
    fragments.append("rb_gem_install(\n    name = %r,\n    gem = %r,\n)\n" % (bundler, _gem_path(bundler)))
    for (package, _), gem in zip(builds, contents):
        if package["name"] in native_gems and not gem.native:
            fail("ruby.native_gem names the gem %s of hub %s, which has no native extension" % (package["name"], name))
    settings = {gem: "native_gem-" + gem for gem in native_gems}
    fragments += ["native_gem(\n    name = %r,\n    gem = %r,\n    libs = %r,\n    options = %r,\n)\n" % (settings[gem], gem, native["libs"], native["options"]) for gem, native in native_gems.items()]
    preload = [":" + target for target in settings.values()]
    rust = crates or any(["Cargo.toml" in gem.extensions for gem in contents])
    if rust:
        fragments.append("rust_gems(\n    name = \"rust_gems\",\n    crates = %r,\n)\n" % sorted(crates))
        preload.append(":rust_gems")
    loads = []
    if any(["CMakeLists.txt" in gem.extensions for gem in contents]):
        loads.append("load(\"@rules_dx//ruby/private:cmake_gems.bzl\", \"cmake_gems\")")
        fragments.append("cmake_gems(\n    name = \"cmake_gems\",\n)\n")
        preload.append(":cmake_gems")
    if rust or any([_ignores_target_rbconfig(extension) for gem in contents for extension in gem.extensions]):
        preload.append("@rules_dx//ruby/private:builder_gems.rb")
    native_extensions = any([gem.native for gem in contents])
    if native_extensions:
        preload.append("@rules_dx//ruby/private:mini_portile_host.rb")
    gemfile = rctx.attr.gemfile
    rctx.file(gemfile, _gemfile(packages))
    rctx.file(gemfile + ".lock", _gemfile_lock(packages, installed))
    write_locked_metadata(rctx, lock["ecosystem"], packages)
    rctx.file("BUILD.bazel", with_package_metadata("\n".join(loads + [
        "load(\"@rules_dx//ruby/private:native_gem.bzl\", \"native_gem\")",
        "load(\"@rules_dx//ruby/private:rust_gems.bzl\", \"rust_gems\")",
        "load(\"@rules_ruby//ruby:defs.bzl\", \"rb_bundle_install\", \"rb_gem\", \"rb_gem_install\")",
        "",
        "package(default_visibility = [\"//visibility:public\"])",
        "",
        "rb_bundle_install(\n    name = %r,\n    gemfile = %r,\n    gemfile_lock = %r,\n    gems = %r,\n    env = %r,\n    native_extensions = %r,\n    preload = %r,\n)\n" % (name, gemfile, gemfile + ".lock", gems, _RUNTIME_ENV, native_extensions, preload),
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
