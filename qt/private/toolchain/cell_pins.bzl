"""The SDK archives and Linux runtime closures qt/pins.json pins per cell."""

load("@dx_pins_data//:dx_qt.bzl", "DATA")
load(":license_pins.bzl", "QT_LICENSE_PINS")

visibility("private")

QT_RELEASE = DATA["sdk_release"]

def sdk_directory(cell):
    """Returns the directory of one cell below the Qt mirror."""
    return DATA["sdk"][cell]["directory"]

def sdk_archives(cell):
    """Returns the pinned Qt archives of one cell by module."""
    return {
        key: struct(archive = QT_RELEASE + pin["archive"], sha256 = pin["sha256"])
        for key, pin in DATA["sdk"][cell]["archives"].items()
    }

def linux_runtime(cell, shared_texts):
    """Returns the runtime closure of one Linux cell; shared_texts maps a licence text of it to its key in QT_LICENSE_PINS."""
    pins = DATA["runtimes"][cell]
    texts = {key: struct(**text) for key, text in pins["license_texts"].items()}
    texts.update({key: QT_LICENSE_PINS[shared] for key, shared in shared_texts.items()})
    return struct(**(pins | {
        "font": struct(**pins["font"]),
        "license_texts": {key: texts[key] for key in sorted(texts)},
        "packages": [struct(**package) for package in pins["packages"]],
    }))
