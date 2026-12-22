"""Repository-rule helper that unpacks pinned .deb shared libraries into a closure directory."""

load("//core:fetch_files.bzl", "fetch_files")

visibility("//...")

def deb_closure(rctx, urls, packages, closure):
    """Extracts the libraries and copyright of each pinned .deb."""
    fetch_files(rctx, [struct(
        canonical_id = "dx-deb:" + package.deb.rpartition("/")[2],
        path = "_debs/{}.deb".format(package.package),
        sha256 = package.sha256,
        urls = urls(package),
    ) for package in packages])
    for package in packages:
        scratch = "_debs/" + package.package
        rctx.extract(scratch + ".deb", output = scratch)
        data = [entry for entry in rctx.path(scratch).readdir() if entry.basename.startswith("data.tar")]
        if len(data) != 1:
            fail("{} has no single data archive".format(package.deb))
        rctx.extract(data[0], output = scratch + "/data")
        for soname, path in package.libraries.items():
            source = rctx.path(scratch + "/data/" + path)
            if not source.exists:
                fail("{} does not ship {}".format(package.deb, path))
            rctx.rename(source.realpath, closure + "/lib/" + soname)
        if package.copyright != None:
            copyright = rctx.path(scratch + "/data/" + package.copyright)
            if not copyright.exists:
                fail("{} does not ship {}".format(package.deb, package.copyright))
            rctx.file(closure + "/licenses/" + package.package, rctx.read(copyright), executable = False)
    rctx.delete("_debs")
