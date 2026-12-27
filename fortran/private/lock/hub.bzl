"""The fpm hub: one repository whose packages are the locked fpm archives."""

load("//core:pins.bzl", "lock_extension")

visibility(["//fortran", "//fortran/tests"])

_FORTRAN_DEFS = str(Label("//fortran/private:defs.bzl"))

def build_file(package, libs = {}):
    """Returns the BUILD file text of a decoded lock package; `libs` holds the label of a library per name a package links with."""
    extra = package["extra"]
    return "\n".join([
        'load("%s", "fpm_package")' % _FORTRAN_DEFS,
        "",
        "fpm_package(",
        '    name = "%s",' % package["name"],
        "    source_dir = %s," % json.encode(extra["fpm_source_dir"]),
        "    defines = %s," % json.encode(extra.get("fpm_defines", [])),
        "    include_dirs = %s," % json.encode(extra.get("fpm_include_dirs", ["include"])),
        "    preprocess = %s," % extra.get("fpm_preprocess", False),
        "    deps = %s," % json.encode(["//" + dep for dep in package.get("deps", [])]),
        "    libs = %s," % json.encode([str(libs[lib]) for lib in extra.get("fpm_libs", []) if lib in libs]),
        ")",
        "",
    ])

def fpm_problems(lock):
    """Returns why a decoded dx lock that `lock_problems` accepts lacks what the hub needs: one message per problem, empty when it has all."""
    return [
        "package %s has no record of its source directory: run `dx generate --apply`" % package["name"]
        for package in lock["packages"]
        if "fpm_source_dir" not in package.get("extra", {})
    ]

fpm = lock_extension("fpm", build_file, fpm_problems, attrs = {
    "libs": attr.string_keyed_label_dict(doc = "The library per name that packages link with, such as `blas`."),
})
