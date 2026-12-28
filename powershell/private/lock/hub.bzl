"""The powershell hub: one repository whose packages are the locked Gallery modules."""

load("//core:pins.bzl", "lock_extension")

visibility(["//powershell"])

_PACKAGING = ["_rels/**", "package/**", "[Content_Types].xml", "%5BContent_Types%5D.xml", ".signature.p7s"]

def build_file(package):
    """Returns the BUILD file text of a decoded lock package."""
    name = package["name"]
    return "\n".join([
        'load("@rules_powershell//powershell:defs.bzl", "pwsh_library")',
        "",
        '_MANIFEST = [file for file in glob(["*"]) if file.lower() == %s]' % json.encode(name.lower() + ".psd1"),
        '_SCRIPT = [file for file in glob(["*"]) if file.lower() == %s]' % json.encode(name.lower() + ".psm1"),
        "_MANIFEST or fail(%s)" % json.encode("the PowerShell Gallery package %s has no module manifest %s.psd1" % (name, name)),
        "",
        "pwsh_library(",
        '    name = "%s",' % name,
        "    srcs = _MANIFEST + _SCRIPT,",
        "    data = glob(",
        '        ["**"],',
        '        exclude = ["BUILD.bazel"] + _MANIFEST + _SCRIPT + %s,' % json.encode(_PACKAGING),
        "    ),",
        '    visibility = ["//visibility:public"],',
        ")",
        "",
    ])

powershell = lock_extension("powershell", build_file)
