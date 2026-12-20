"""Digest-pinned download and extraction helpers shared by repository rules; kept apart from //core:repo.bzl so a change to the shared repository rules does not re-key every fetch."""

visibility(["//android/...", "//ansible/...", "//appimage/...", "//apple/...", "//bicep/...", "//cc/...", "//cli/...", "//core/...", "//cuda/...", "//d/...", "//deploy/...", "//elixir/...", "//erlang/...", "//fortran/...", "//gazelle/...", "//haskell/...", "//java/...", "//julia/...", "//msix/...", "//ocaml/...", "//php/...", "//python/...", "//qt/...", "//ruby/...", "//rust/...", "//swift/...", "//terraform/...", "//tools/...", "//typescript/..."])

def digest_error(name, sha256, integrity):
    """Returns the error for an archive pinned by neither sha256 nor integrity, or ""."""
    if sha256 or integrity:
        return ""
    return name + ": set sha256 or integrity; an archive without a digest is not pinned"

def output_error(name, kind, output):
    """Returns the error for a file or jar pin that sets output, or ""."""
    if output and kind in ["file", "jar"]:
        return "{}: output is for archives only, not type {}".format(name, kind)
    return ""

def fetch_pinned(rctx, urls, canonical_id = "", sha256 = "", integrity = "", output = "", download_as = "", executable = False, strip_prefix = "", type = "", headers = {}, auth = {}, allow_fail = False):
    """Downloads one digest-pinned archive from `urls`, keyed by the joined urls unless canonical_id is set, and returns the download result."""
    canonical_id = canonical_id or " ".join(urls)
    error = digest_error(rctx.name, sha256, integrity)
    if error:
        fail(error)
    if download_as:
        return rctx.download(url = urls, output = download_as, sha256 = sha256, integrity = integrity, executable = executable, canonical_id = canonical_id, headers = headers, auth = auth, allow_fail = allow_fail)
    return rctx.download_and_extract(url = urls, output = output, sha256 = sha256, integrity = integrity, canonical_id = canonical_id, stripPrefix = strip_prefix, type = type, headers = headers, auth = auth, allow_fail = allow_fail)

def fetch_pin(rctx, pin, **kwargs):
    """Downloads the pin, a struct or dict with urls and sha256, through fetch_pinned."""
    if type(pin) == "dict":
        return fetch_pinned(rctx, urls = pin["urls"], sha256 = pin["sha256"], **kwargs)
    return fetch_pinned(rctx, urls = pin.urls, sha256 = pin.sha256, **kwargs)

def _under(output, path):
    return path if output == "." else output + "/" + path

def gem_extract(rctx, url, sha256, canonical_id, output, required):
    """Unpacks the data.tar.gz of a pinned .gem into output and checks the required paths."""
    fetch_pinned(rctx, urls = url, sha256 = sha256, canonical_id = canonical_id, output = "_gem", type = "tar")
    data = "_gem/data.tar.gz"
    if not rctx.path(data).exists:
        fail("{}: '{}' holds no data.tar.gz".format(rctx.name, url))
    rctx.extract(archive = data, output = output)
    rctx.delete("_gem")
    for path in required:
        if not rctx.path(_under(output, path)).exists:
            fail("{}: '{}' holds no {}".format(rctx.name, url, path))
