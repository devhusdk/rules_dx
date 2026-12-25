"""The fpm hub: one repository whose packages are the locked fpm archives."""

load("//core:pins.bzl", "lock_extension")

visibility(["//fortran", "//fortran/tests"])

_FORTRAN_DEFS = str(Label("//fortran/private:defs.bzl"))

def build_file(package):
    """Returns the BUILD file text of a decoded lock package."""
    return "\n".join([
        'load("%s", "fpm_package")' % _FORTRAN_DEFS,
        "",
        "fpm_package(",
        '    name = "%s",' % package["name"],
        "    deps = %s," % json.encode(["//" + dep for dep in package.get("deps", [])]),
        ")",
        "",
    ])

fpm = lock_extension("fpm", build_file)
