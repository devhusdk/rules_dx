"""Fetches the MSYS2 base archive that core/msys2/pins.json pins."""

load(":fetch.bzl", "fetch_pin")

visibility("public")

_PINS = Label("//core/msys2:pins.json")

def msys2_fetch(rctx, output):
    """Unpacks the pinned MSYS2 base archive into output, reading the pin at fetch time."""
    cell = json.decode(rctx.read(_PINS))["cells"]["windows_x86_64"]
    fetch_pin(rctx, cell, output = output, strip_prefix = cell["strip_prefix"])
