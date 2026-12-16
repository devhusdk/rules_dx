"""Names the MSYS2 base archive that core/msys2/pins.json pins."""

visibility("public")

_PINS = Label("//core/msys2:pins.json")

def msys2_archive(rctx):
    """Returns the pinned MSYS2 base archive as urls, sha256, strip_prefix and canonical_id, reading the pin at fetch time."""
    cell = json.decode(rctx.read(_PINS))["cells"]["windows_x86_64"]
    return struct(
        urls = cell["urls"],
        sha256 = cell["sha256"],
        strip_prefix = cell["strip_prefix"],
        canonical_id = " ".join(cell["urls"]),
    )
