"""Pinned 7-Zip extractors that unpack the Qt SDK .7z archives."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:host.bzl", "host_cell", "host_cell_of")

def seven_zip_extractors(pins):
    """Returns the pinned 7-Zip extractor of every host cell in a decoded qt/pins.json."""
    return {
        host: struct(archive = entry["archive"], binary = entry["binary"], sha256 = entry["sha256"], url = entry["urls"][0])
        for host, entry in pins["seven_zip"].items()
    }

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

def seven_zip_reads_rpm(extractor):
    """Returns whether one pinned extractor unpacks the rpm and cpio runtime packages."""

    return extractor.binary.removesuffix(".exe") != "7zr"

def seven_zip_host_error(extractors, os_name, arch):
    """Returns why no pinned extractor runs on the host, or "" when one does."""
    if host_cell_of(os_name, arch) in extractors:
        return ""
    return "the pinned 7-Zip extractor runs on " + ", ".join(sorted(extractors.keys())) + " hosts only, not " + os_name + " " + arch

def seven_zip_host_unsupported(rctx):
    """Returns why no pinned extractor runs on the repository host, or "" when one does."""
    extractors = seven_zip_extractors(json.decode(rctx.read(Label("//qt:pins.json"))))
    return seven_zip_host_error(extractors, rctx.os.name, rctx.os.arch)

def seven_zip_host(rctx):
    """Returns the pinned extractor of the repository host."""
    extractors = seven_zip_extractors(json.decode(rctx.read(Label("//qt:pins.json"))))
    error = seven_zip_host_error(extractors, rctx.os.name, rctx.os.arch)
    if error:
        fail(error)
    return extractors[host_cell(rctx)]

def seven_zip_extract(rctx, binary, archive, output, args = []):
    """Extracts one .7z archive into output with the fetched extractor, failing with its output."""
    result = rctx.execute([binary, "x", "-y", "-bd", "-o" + output] + args + [str(archive)])
    if result.return_code != 0:
        fail("cannot extract '" + str(archive) + "': " + result.stdout + result.stderr)
