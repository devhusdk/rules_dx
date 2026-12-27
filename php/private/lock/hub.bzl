"""The composer hub: one repository whose packages are built from the lock."""

load("//core:lock_repo.bzl", "FILES_TARGET")
load("//core:pins.bzl", "lock_extension")
load(":repo.bzl", "composer_problems")

visibility(["//php", "//php/tests"])

_FILES_ROOT = "files"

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
        '    files_root = "%s",' % _FILES_ROOT,
        "    manifest_json = %s," % repr(json.encode(package["extra"]["composer_manifest"])),
        "    package = %s," % repr(name),
        "    version = %s," % repr(package["version"]),
        "    deps = [%s]," % ", ".join(['"//%s"' % dep for dep in package.get("deps", [])]),
        ")",
        "",
    ])

composer = lock_extension("composer", build_file, composer_problems, files_root = _FILES_ROOT)
