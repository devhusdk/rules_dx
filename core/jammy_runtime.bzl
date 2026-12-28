"""Ubuntu 22.04 runtime packages toolchains and browsers unpack, pinned in core/jammy/pins.json."""

load("@dx_pins_data//:dx_jammy.bzl", "DATA")

visibility("//...")

_SNAPSHOT = "https://snapshot.ubuntu.com/ubuntu"

_LAUNCHPAD = "https://launchpad.net/ubuntu/+archive/primary/+files"

def jammy_deb_urls(snapshot, pool, deb):
    """Returns the URLs of one .deb that outlive its next update: the dated Ubuntu snapshot, then launchpad."""
    return [
        "/".join([_SNAPSHOT, snapshot, "pool", pool, deb]),
        _LAUNCHPAD + "/" + deb,
    ]

def _package(name, pin):
    return struct(
        copyright = pin["copyright"],
        deb = pin["deb"],
        libraries = pin["libraries"],
        license = pin.get("license", ""),
        package = name,
        sha256 = pin["sha256"],
        urls = jammy_deb_urls(DATA["version"], pin["pool"], pin["deb"]),
    )

def jammy_packages(cell, names):
    """Returns the pinned packages of one Linux cell by name, as deb_closure reads them."""
    return [_package(name, DATA["packages"][cell][name]) for name in names]
