"""The composer hub: one repository whose packages are built from the lock."""

load("//core:lock_repo.bzl", "FILES_TARGET", "lock_repo")
load("//core:pins.bzl", "LOCK_ATTRS", "create_hubs", "read_lock")
load(":repo.bzl", "composer_problems")

visibility(["//php", "//php/tests"])

_FILES_ROOT = "files"

# Why: a Composer vendor name starts with a letter or digit, so no package of the lock has this folder.
_SHARED = "_dx"

_PHP_BZL = str(Label("//php/private:php.bzl"))

def build_file(package):
    """Returns the BUILD file text of a decoded lock package."""
    name = package["name"]
    return "\n".join([
        'load("%s", "php_composer_package")' % _PHP_BZL,
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
        "php_composer_package(",
        '    name = "%s",' % name.split("/")[-1],
        '    srcs = ["//%s/%s:%s"],' % (name, _FILES_ROOT, FILES_TARGET),
        '    autoload = "//%s:autoload",' % _SHARED,
        '    files_root = "%s",' % _FILES_ROOT,
        "    manifest_json = %s," % repr(json.encode(package["extra"]["composer_manifest"])),
        "    package = %s," % repr(name),
        '    tree = "//%s:%s",' % (_SHARED, name),
        "    version = %s," % repr(package["version"]),
        "    deps = [%s]," % ", ".join(['"//%s"' % dep for dep in package.get("deps", [])]),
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
        lock_repo(
            name = tag.name,
            builds = {package["name"]: build_file(package) for package in lock["packages"]},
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
