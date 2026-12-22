"""Anonymous ghcr.io pull tokens for repository rules."""

visibility("//...")

def ghcr_headers(rctx, scope):
    """Download headers that carry an anonymous ghcr.io pull token for scope; ghcr.io answers 401 without one."""
    rctx.download(url = "https://ghcr.io/token?service=ghcr.io&scope=" + scope, output = "_ghcr_token.json")
    token = json.decode(rctx.read("_ghcr_token.json")).get("token")
    rctx.delete("_ghcr_token.json")
    if not token:
        fail("{}: ghcr.io gave no token for {}".format(rctx.name, scope))
    return {"Authorization": ["Bearer " + token]}
