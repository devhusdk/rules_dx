"""The composer hub: one repository whose packages are built from the lock."""

load("//core:lock_repo.bzl", "FILES_TARGET", "lock_repo")
load("//core:pins.bzl", "LOCK_ATTRS", "create_hubs", "read_lock")
load(":repo.bzl", "composer_problems")

visibility(["//php", "//php/tests"])

_FILES_ROOT = "files"

# Why: a Composer vendor name starts with a letter or digit, so no package of the lock has this folder.
_SHARED = "_dx"

_PHP_BZL = str(Label("//php/private:php.bzl"))

def _reachable(deps, start):
    """Returns the packages that `start` needs, directly or not, as a set of names."""
    seen = {}
    frontier = deps[start]
    for _ in deps:
        frontier = {name: None for name in frontier if name not in seen}
        if not frontier:
            break
        seen.update(frontier)
        frontier = [dep for name in frontier for dep in deps[name]]
    return seen

def dependency_cycles(packages):
    """Returns the packages that need each other, by the name of each package of such a circle: the sorted names of the whole circle."""
    deps = {package["name"]: package.get("deps", []) for package in packages}
    for _ in packages:
        leaves = [name for name, needs in deps.items() if not needs]
        if not leaves:
            break
        deps = {name: [dep for dep in needs if deps[dep]] for name, needs in deps.items() if needs}
    reachable = {name: _reachable(deps, name) for name in deps}
    return {
        name: sorted([other for other in reachable[name] if name in reachable[other]])
        for name in deps
        if name in reachable[name]
    }

def _own_target(name):
    return name.split("/")[-1] + ".own"

def build_file(package, cycle = []):
    """Returns the BUILD file text of a decoded lock package; `cycle` names the packages it needs that also need it, itself included."""
    name = package["name"]
    target = name.split("/")[-1]
    cycle_target = [
        "php_composer_cycle(",
        '    name = "%s",' % target,
        "    deps = [%s]," % ", ".join(['"//%s:%s"' % (member, _own_target(member)) for member in cycle]),
        ")",
        "",
    ] if cycle else []
    return "\n".join([
        'load("%s", %s"php_composer_package")' % (_PHP_BZL, '"php_composer_cycle", ' if cycle else ""),
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
    ] + cycle_target + [
        "php_composer_package(",
        '    name = "%s",' % (_own_target(name) if cycle else target),
        '    srcs = ["//%s/%s:%s"],' % (name, _FILES_ROOT, FILES_TARGET),
        '    autoload = "//%s:autoload",' % _SHARED,
        '    files_root = "%s",' % _FILES_ROOT,
        "    manifest_json = %s," % repr(json.encode(package["extra"]["composer_manifest"])),
        "    package = %s," % repr(name),
        '    tree = "//%s:%s",' % (_SHARED, name),
        "    version = %s," % repr(package["version"]),
        "    deps = [%s]," % ", ".join(['"//%s"' % dep for dep in package.get("deps", []) if dep not in cycle]),
        ")",
        "",
    ])

def shared_build_file(packages):
    """Returns the BUILD file text of the folder that holds one copy of every decoded lock package, side by side as Composer installs them."""
    lines = [
        'load("%s", "php_package_tree", "php_shared_autoload")' % _PHP_BZL,
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
        'php_shared_autoload(name = "autoload")',
        "",
    ]
    for package in packages:
        name = package["name"]
        lines.extend([
            "php_package_tree(",
            '    name = "%s",' % name,
            '    srcs = ["//%s/%s:%s"],' % (name, _FILES_ROOT, FILES_TARGET),
            '    files_root = "%s/%s",' % (name, _FILES_ROOT),
            '    package = "%s",' % name,
            ")",
            "",
        ])
    return "\n".join(lines)

def _composer_impl(mctx):
    def create(tag):
        lock = read_lock(mctx, tag, composer_problems)
        cycles = dependency_cycles(lock["packages"])
        lock_repo(
            name = tag.name,
            builds = {package["name"]: build_file(package, cycles.get(package["name"], [])) for package in lock["packages"]},
            files = {_SHARED + "/BUILD.bazel": shared_build_file(lock["packages"])},
            files_root = _FILES_ROOT,
            lock = json.encode(lock),
            patches = tag.patches,
        )
        return [tag.name]

    return create_hubs(mctx, "composer", create)

composer = module_extension(
    implementation = _composer_impl,
    tag_classes = {"lock": tag_class(attrs = LOCK_ATTRS | {
        "patches": attr.label_list(doc = "Patches applied in order with strip 1 to the unpacked packages. Each path starts with the name of a package in the lock."),
    })},
)
