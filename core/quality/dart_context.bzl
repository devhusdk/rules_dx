"""Pure helpers that describe the Dart project layout."""

load("@dx_langs//:langs.bzl", "LOCK_REGISTRY")

visibility(["//core/...", "//dart/..."])

_PUBSPEC = LOCK_REGISTRY["pub"]["manifest"]

DART_FORMAT = "format"
DART_ANALYZE = "analyze"

def _is_external(package_root):
    return package_root.startswith("../")

def dart_external_root(package_root):
    """Maps an external package root onto the scratch directory."""
    return "_external/" + package_root[3:]

def dart_merge_packages(packages, extra):
    """Returns packages plus the extra ones whose root is not already listed."""
    known = {pkg.package_root: True for pkg in packages}
    return packages + [pkg for pkg in extra if pkg.package_root not in known]

def dart_config_packages(packages, mode):
    """Returns the packages `package_config.json` lists, one per root and sorted by root, naming the unnamed ones."""
    roots = {}
    for pkg in packages:
        if _is_external(pkg.package_root) and mode != DART_ANALYZE:
            continue
        if pkg.package_root not in roots:
            roots[pkg.package_root] = pkg
    listed = []
    names = {}
    for package_root in sorted(roots):
        pkg = roots[package_root]
        if not pkg.package_name:
            pkg = struct(
                package_name = "dx_package_%d" % len(listed),
                package_root = package_root,
                language_version = getattr(pkg, "language_version", ""),
            )
        name = pkg.package_name
        if mode == DART_ANALYZE and name in names:
            fail("dart: package %s is rooted at both '%s' and '%s'" % (name, names[name], package_root))
        names[name] = package_root
        listed.append(pkg)
    return listed

def dart_package_entry(pkg):
    """Returns the `package_config.json` entry of one package as JSON."""
    root = dart_external_root(pkg.package_root) if _is_external(pkg.package_root) else pkg.package_root
    entry = {
        "name": pkg.package_name,
        "packageUri": "lib/",
        "rootUri": "../" + root,
    }
    version = getattr(pkg, "language_version", "")
    if version:
        entry["languageVersion"] = version
    return json.encode(entry)

def _ancestor_dirs(paths):
    """Returns the set of directories that hold one of the paths at any depth, with "" for the workspace root."""
    ancestors = {"": True}
    for directory in {path.rpartition("/")[0]: True for path in paths}:
        parts = directory.split("/")
        for depth in range(len(parts)):
            ancestors["/".join(parts[:depth + 1])] = True
    return ancestors

def dart_pubspec_stubs(packages, checked):
    """Returns one stub pubspec per in-repo package root above a checked path, because the analyzer reads the pubspec of no other package, sorted by root: its path, the lines before its dependencies and every package name with its own first, or None if it is the only package."""
    versions = {}
    chosen = {}
    ancestors = _ancestor_dirs(checked)
    for pkg in packages:
        name = pkg.package_name
        if not name:
            continue
        version = getattr(pkg, "language_version", "")
        if version and name not in versions:
            versions[name] = version
        if pkg.package_root in ancestors and name <= chosen.get(pkg.package_root, name):
            chosen[pkg.package_root] = name
    names = sorted({pkg.package_name: True for pkg in packages if pkg.package_name})
    shared = depset(names)
    stubs = []
    for package_root in sorted(chosen):
        name = chosen[package_root]
        sdk = "^%s.0" % versions[name] if name in versions else ">=3.0.0 <4.0.0"
        stubs.append(struct(
            path = (package_root + "/" + _PUBSPEC) if package_root else _PUBSPEC,
            header = 'name: %s\nenvironment:\n  sdk: "%s"' % (name, sdk),
            own_name_first = depset([name], transitive = [shared], order = "preorder") if len(names) > 1 else None,
        ))
    return stubs
