"""Downloads of pinned archives that ghcr.io serves to an anonymous pull token only."""

load(":fetch.bzl", "fetch_pin")

visibility("//...")

def ghcr_headers(rctx, scope):
    """Download headers that carry an anonymous ghcr.io pull token for scope; ghcr.io answers 401 without one."""
    rctx.download(url = "https://ghcr.io/token?service=ghcr.io&scope=" + scope, output = "_ghcr_token.json")
    token = json.decode(rctx.read("_ghcr_token.json")).get("token")
    rctx.delete("_ghcr_token.json")
    if not token:
        fail("{}: ghcr.io gave no token for {}".format(rctx.name, scope))
    return {"Authorization": ["Bearer " + token]}

def fetch_cell(rctx, pin, output = ""):
    """Extracts one cell's pinned archive into output; a pin with a ghcr_scope is asked for without a token first, so a mirror or a cached copy serves it."""
    extract = {"output": output, "strip_prefix": pin.get("strip_prefix", ""), "type": pin.get("type", "")}
    scope = pin.get("ghcr_scope")
    if scope:
        if fetch_pin(rctx, pin, allow_fail = True, **extract).success:
            return
        extract["headers"] = ghcr_headers(rctx, scope)
    fetch_pin(rctx, pin, **extract)
