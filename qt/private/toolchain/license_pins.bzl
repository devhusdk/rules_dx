"""The licence texts qt/pins.json pins."""

load("@dx_pins_data//:dx_qt.bzl", "DATA")

visibility("private")

QT_LICENSE_PINS = {
    key: struct(sha256 = entry["sha256"], url = entry["urls"][0])
    for key, entry in DATA["archives"].items()
    if not key.startswith("dejavu/")
}
