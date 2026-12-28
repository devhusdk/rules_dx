"""The Qt release, mirrors and Windows font every cell shares."""

load("@dx_pins_data//:dx_qt.bzl", "DATA")

visibility(["//deploy/private", "//qt/tests"])

_PINS = DATA

QT_VERSION = _PINS["version"]

QT_MIRROR = _PINS["qt_mirror"]

RUNTIME_MIRROR = _PINS["runtime_mirror"]

WINDOWS_FONT = struct(
    sha256 = _PINS["archives"]["dejavu/dejavu-fonts-ttf-2.37.tar.bz2"]["sha256"],
    url = _PINS["archives"]["dejavu/dejavu-fonts-ttf-2.37.tar.bz2"]["urls"][0],
)
