"""Netrc credentials for the repository rules that download the packages a lock names, matching what `dx_http` sends at lock time."""

load("@bazel_tools//tools/build_defs/repo:utils.bzl", "read_user_netrc", "use_netrc")

visibility("//...")

def netrc_auth(rctx, urls):
    """Returns the auth dict for the https urls from the netrc file of the user, ignoring its default entry."""
    urls = [url for url in ([urls] if type(urls) == "string" else urls) if url.lower().startswith("https://")]
    if not urls:
        return {}
    netrc = dict(read_user_netrc(rctx))
    netrc.pop("", None)
    return use_netrc(netrc, urls, {})
