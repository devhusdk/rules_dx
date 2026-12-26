"""Downloads many pinned files of one repository at the same time; kept apart from //core:fetch.bzl so a change here does not re-key every fetch."""

load(":fetch.bzl", "copy_source_file", "digest_error")

visibility("//...")

def fetch_files(rctx, files):
    """Starts the download of every file, a struct with urls, sha256, path and canonical_id, and returns when all are done."""
    downloads = []
    for file in files:
        error = digest_error(rctx.name, file.sha256, "")
        if error:
            fail(error)
        if copy_source_file(rctx, file.urls, file.sha256, file.path):
            continue
        downloads.append(rctx.download(
            url = file.urls,
            output = file.path,
            sha256 = file.sha256,
            canonical_id = file.canonical_id,
            block = False,
        ))
    for download in downloads:
        download.wait()
