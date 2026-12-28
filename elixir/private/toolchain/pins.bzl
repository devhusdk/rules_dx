"""Pinned Elixir distribution identities; the archive data is in pins.json."""

load("@dx_pins_data//:dx_elixir.bzl", "DATA")

visibility(["//elixir/private", "//elixir/tests", "//elixir/tests/fixtures/runtime"])

_PINS = DATA

ELIXIR_VERSION = _PINS["version"]

ELIXIR_OTP_MAJOR = _PINS["otp_major"]

ELIXIR = _PINS["archives"]["elixir"]

CREDO_PACKAGES = {
    name: struct(sha256 = pin["sha256"], version = pin["version"])
    for name, pin in _PINS["hex"].items()
}
