"""Pinned 7-Zip extractors that unpack .7z archives."""

load("//core/private/pins:dx_seven_zip.bzl", "DATA")
load(":fetch.bzl", "fetch_pinned")
load(":host.bzl", "host_cell", "host_cell_of")
load(":platform_key.bzl", "strip_exe")

visibility("public")

def seven_zip_extractors(cells):
    """Returns the pinned 7-Zip extractor of every host cell in the decoded pin cells."""
    return {
        host: struct(archive = entry["archive"], binary = entry["binary"], sha256 = entry["sha256"], url = entry["urls"][0])
        for host, entry in cells.items()
    }

_EXTRACTORS = seven_zip_extractors(DATA["cells"])

def seven_zip_reads_rpm(extractor):
    """Returns whether one pinned extractor unpacks the rpm and cpio runtime packages."""
    return strip_exe(extractor.binary) != "7zr"

def seven_zip_host_unsupported(rctx):
    """Returns why no pinned extractor runs on the repository host, or "" when one does."""
    return seven_zip_host_error(_EXTRACTORS, rctx.os.name, rctx.os.arch)

def seven_zip_fetch(rctx, output):
    """Downloads the pinned extractor of the repository host into output and returns its path."""
    extractor = seven_zip_host(rctx)
    canonical_id = "dx-7zip:" + extractor.url
    if extractor.archive == None:
        fetch_pinned(
            rctx,
            urls = extractor.url,
            download_as = output + "/" + extractor.binary,
            sha256 = extractor.sha256,
            executable = True,
            canonical_id = canonical_id,
        )
    else:
        fetch_pinned(
            rctx,
            urls = extractor.url,
            output = output,
            sha256 = extractor.sha256,
            canonical_id = canonical_id,
        )
    return str(rctx.path(output + "/" + extractor.binary))

def seven_zip_host_error(extractors, os_name, arch):
    """Returns why no pinned extractor runs on the host, or "" when one does."""
    if host_cell_of(os_name, arch) in extractors:
        return ""
    return "the pinned 7-Zip extractor runs on " + ", ".join(sorted(extractors.keys())) + " hosts only, not " + os_name + " " + arch

def seven_zip_host(rctx):
    """Returns the pinned extractor of the repository host."""
    error = seven_zip_host_unsupported(rctx)
    if error:
        fail(error)
    return _EXTRACTORS[host_cell(rctx)]

def seven_zip_extract(rctx, binary, archive, output, args = []):
    """Extracts one .7z archive into output with the fetched extractor, failing with its output."""
    result = rctx.execute([binary, "x", "-y", "-bd", "-o" + output] + args + [str(archive)])
    if result.return_code != 0:
        fail("cannot extract '" + str(archive) + "': " + result.stdout + result.stderr)
