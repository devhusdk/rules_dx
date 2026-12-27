"""Digest-pinned download and extraction helpers shared by repository rules; kept apart from //core:repo.bzl so a change to the shared repository rules does not re-key every fetch."""

visibility("//...")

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

_SOURCE_HOST = "https://raw.githubusercontent.com/"

_SOURCE_INDEX = Label("@dx_source_index//:BUILD.bazel")

_SOURCE_FILES = Label("@dx_source_files//:BUILD.bazel")

def is_source_url(url):
    """Returns whether url reads a file from the repository browser of GitHub, which is not made for downloads."""
    return url.startswith(_SOURCE_HOST)

def source_file_path(urls, sha256):
    """Returns the path of a pinned source file inside @dx_source_files."""
    return sha256 + "/" + urls[0].rpartition("/")[2]

def source_file_line(path, urls):
    """Returns the line of the SOURCES file of @dx_source_files for the file at path."""
    return " ".join([path] + urls)

def _has_source(sources, path, url):
    for line in sources.splitlines():
        fields = line.split(" ")
        if fields[0] == path:
            return url in fields[1:]
    return False

def copy_source_file(rctx, urls, sha256, path, executable = False):
    """Copies a file pinned on the source host from @dx_source_files to path; returns False when it is from another host or not in there under its url, and touches the archive only for a path in @dx_source_index."""
    if not sha256 or not is_source_url(urls[0]):
        return False
    source = source_file_path(urls, sha256)
    if not rctx.path(_SOURCE_INDEX).dirname.get_child(source).exists:
        return False
    archive = rctx.path(_SOURCE_FILES).dirname
    if not _has_source(rctx.read(archive.get_child("SOURCES"), watch = "no"), source, urls[0]):
        return False
    rctx.copy(archive.get_child(source), path, executable = executable)
    return True

def fetch_pinned(rctx, urls, canonical_id = "", sha256 = "", integrity = "", output = "", download_as = "", executable = False, strip_prefix = "", strip_components = 0, type = "", headers = {}, auth = {}, allow_fail = False):
    """Downloads one digest-pinned archive from `urls`, keyed by the joined urls unless canonical_id is set, and returns the download result."""
    canonical_id = canonical_id or " ".join(urls)
    error = digest_error(rctx.name, sha256, integrity)
    if error:
        fail(error)
    if download_as:
        if copy_source_file(rctx, urls, sha256, download_as, executable):
            return struct(sha256 = sha256, success = True)
        return rctx.download(url = urls, output = download_as, sha256 = sha256, integrity = integrity, executable = executable, canonical_id = canonical_id, headers = headers, auth = auth, allow_fail = allow_fail)
    return rctx.download_and_extract(url = urls, output = output, sha256 = sha256, integrity = integrity, canonical_id = canonical_id, stripPrefix = strip_prefix, strip_components = strip_components, type = type, headers = headers, auth = auth, allow_fail = allow_fail)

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
