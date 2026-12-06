"""Qt-only 7-Zip checks: which pinned extractors unpack rpm packages and which hosts have none."""

load("//core:seven_zip.bzl", "seven_zip_extractors", "seven_zip_host_error")

def seven_zip_reads_rpm(extractor):
    """Returns whether one pinned extractor unpacks the rpm and cpio runtime packages."""

    return extractor.binary.removesuffix(".exe") != "7zr"

def seven_zip_host_unsupported(rctx):
    """Returns why no pinned extractor runs on the repository host, or "" when one does."""
    extractors = seven_zip_extractors(json.decode(rctx.read(Label("//qt:pins.json"))))
    return seven_zip_host_error(extractors, rctx.os.name, rctx.os.arch)
