"""The cpan hub: one repository whose packages are the locked CPAN distributions."""

load("//core:pins.bzl", "lock_extension")

visibility(["//perl"])

_PACKAGE_BZL = str(Label("//perl/private/lock:package.bzl"))

def build_file(package):
    """Returns the BUILD file text of a decoded lock package."""
    return "\n".join([
        'load("%s", "cpan_package")' % _PACKAGE_BZL,
        "",
        "cpan_package(",
        '    name = "%s",' % package["name"],
        "    deps = [%s]," % ", ".join(['"//%s"' % dep for dep in package.get("deps", [])]),
        ")",
        "",
    ])

cpan = lock_extension("cpan", build_file)
