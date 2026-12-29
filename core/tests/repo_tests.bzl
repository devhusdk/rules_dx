"""Unit tests for the repository rule helpers."""

load("@dx_pins_data//:pins_data.bzl", "PINS")
load("//core:archive_starlark.bzl", "copy_starlark")
load("//core:cell_archive.bzl", "cell_fetch")
load("//core:deb_closure.bzl", "deb_closure")
load("//core:drop.bzl", "drop_paths", "unshipped_error")
load("//core:fetch.bzl", "digest_error", "fetch_pinned", "gem_extract", "output_error")
load("//core:fetch_files.bzl", "fetch_files")
load("//core:netrc.bzl", "netrc_auth")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

visibility("private")

def _fake_rctx(gem_files):
    calls = []
    present = {}

    def download_and_extract(url, output, sha256, integrity, canonical_id, stripPrefix, type, **_options):
        calls.append(["download", url, output, sha256, integrity, type, canonical_id, stripPrefix])
        present[output + "/data.tar.gz"] = True

    def extract(archive, output = "."):
        calls.append(["extract", archive, output])
        for f in gem_files:
            present[output + "/" + f] = True

    def delete(p):
        calls.append(["delete", p])
        present.pop(p, None)

    def path(p):
        return struct(exists = p in present)

    return struct(
        name = "fake",
        calls = calls,
        download_and_extract = download_and_extract,
        extract = extract,
        delete = delete,
        path = path,
    )

def _gem_extract_checks():
    rctx = _fake_rctx(["lib/demo.rb", "README"])
    gem_extract(
        rctx,
        url = "https://example.test/demo-1.gem",
        sha256 = "abc",
        canonical_id = "dx-demo:https://example.test/demo-1.gem",
        output = "demo-1",
        required = ["lib/demo.rb"],
    )
    return [
        expect_equal("gem unpacks data.tar.gz into the output and drops the scratch dir", rctx.calls, [
            ["download", "https://example.test/demo-1.gem", "_gem", "abc", "", "tar", "dx-demo:https://example.test/demo-1.gem", ""],
            ["extract", "_gem/data.tar.gz", "demo-1"],
            ["delete", "_gem"],
        ]),
    ]

def _drop_paths_checks():
    rctx = _fake_rctx(["bin/tool", "bin/viewer", "share/man"])
    rctx.extract("tool.tar.xz", output = "sdk")
    unshipped = unshipped_error(rctx, ["sdk/bin/tool", "sdk/bin/renamed", "sdk/share/info"])
    drop_paths(rctx, ["sdk/bin/viewer", "sdk/share/man"], required = ["sdk/bin/tool"])
    return [
        expect_equal("drop_paths deletes the listed paths only", rctx.calls[1:], [
            ["delete", "sdk/bin/viewer"],
            ["delete", "sdk/share/man"],
        ]),
        expect_equal("a listed path the archive no longer ships is an error that names it", unshipped, "fake archive does not ship sdk/bin/renamed, sdk/share/info"),
        expect_equal("shipped paths are no error", unshipped_error(rctx, ["sdk/bin/tool"]), ""),
    ]

def _fetch_fake():
    calls = []

    def download(url, output, sha256, integrity, executable, canonical_id, headers, auth, allow_fail):
        calls.append(["download", url, output, sha256, integrity, executable, canonical_id, headers, auth, allow_fail])
        return struct(success = not allow_fail)

    def download_and_extract(url, output, sha256, integrity, canonical_id, stripPrefix, strip_components, type, headers, auth, allow_fail):
        calls.append(["download_and_extract", url, output, sha256, integrity, canonical_id, stripPrefix, strip_components, type, headers, auth, allow_fail])
        return struct(success = not allow_fail)

    return struct(name = "fake", calls = calls, download = download, download_and_extract = download_and_extract)

def _fetch_pinned_checks():
    rctx = _fetch_fake()
    fetch_pinned(rctx, urls = ["https://a.test/x.tgz", "https://b.test/x.tgz"], sha256 = "abc", canonical_id = "dx-x:1", strip_prefix = "x-1", type = "tar.gz")
    fetch_pinned(rctx, urls = ["https://a.test/tool"], integrity = "sha512-abc", canonical_id = "dx-tool:1", download_as = "tool", executable = True)
    probe = fetch_pinned(rctx, urls = "https://ghcr.test/blob", sha256 = "def", canonical_id = "dx-blob:1", download_as = "blob", allow_fail = True)
    retry = fetch_pinned(rctx, urls = "https://ghcr.test/blob", sha256 = "def", canonical_id = "dx-blob:1", strip_components = 1, headers = {"Authorization": ["Bearer t"]}, auth = {"https://ghcr.test/blob": {"type": "basic"}})
    return [
        expect_equal("fetch_pinned passes the digest, canonical id, mirror order, headers, auth and allow_fail to the downloader", rctx.calls, [
            ["download_and_extract", ["https://a.test/x.tgz", "https://b.test/x.tgz"], "", "abc", "", "dx-x:1", "x-1", 0, "tar.gz", {}, {}, False],
            ["download", ["https://a.test/tool"], "tool", "", "sha512-abc", True, "dx-tool:1", {}, {}, False],
            ["download", "https://ghcr.test/blob", "blob", "def", "", False, "dx-blob:1", {}, {}, True],
            ["download_and_extract", "https://ghcr.test/blob", "", "def", "", "dx-blob:1", "", 1, "", {"Authorization": ["Bearer t"]}, {"https://ghcr.test/blob": {"type": "basic"}}, False],
        ]),
        expect_equal("fetch_pinned returns the result of an allowed failure so callers can fall back", probe.success, False),
        expect_equal("fetch_pinned returns the download result", retry.success, True),
    ]

def _netrc_auth_checks():
    reads = []
    netrc = "default login anyone password nothing\nmachine a.test login robot password made-up\n"

    def read(file, **_kwargs):
        reads.append(file)
        return netrc

    rctx = struct(os = struct(name = "linux", environ = {"NETRC": "/netrc"}), read = read)
    entry = {"login": "robot", "password": "made-up", "type": "basic"}
    plain = netrc_auth(rctx, ["http://a.test/x"])
    unread = list(reads)
    return [
        expect_equal("netrc_auth reads no credentials for a plain http url", [plain, unread], [{}, []]),
        expect_equal("netrc_auth sends a credential to its own host over https only, never the default entry", netrc_auth(rctx, ["https://a.test/x", "http://a.test/y", "https://b.test/z"]), {"https://a.test/x": entry}),
        expect_equal("netrc_auth takes one url as a string", netrc_auth(rctx, "https://a.test/x"), {"https://a.test/x": entry}),
    ]

def _download_fake():
    calls = []

    def download(url, output, sha256, canonical_id, block):
        calls.append(["download", url, output, sha256, canonical_id, block])
        return struct(wait = lambda: calls.append(["wait", output]))

    return calls, download

def _fetch_files_checks():
    calls, download = _download_fake()
    fetch_files(struct(name = "fake", download = download), [
        struct(canonical_id = "dx-a", path = "a", sha256 = "abc", urls = ["https://a.test/a", "https://b.test/a"]),
        struct(canonical_id = "dx-b", path = "b", sha256 = "def", urls = ["https://a.test/b"]),
    ])
    return [
        expect_equal("fetch_files starts every download before it waits for one", calls, [
            ["download", ["https://a.test/a", "https://b.test/a"], "a", "abc", "dx-a", False],
            ["download", ["https://a.test/b"], "b", "def", "dx-b", False],
            ["wait", "a"],
            ["wait", "b"],
        ]),
    ]

_SOURCE_URL = "https://raw.githubusercontent.com/o/r/v1/LICENSE"

def _source_file_checks():
    calls, download = _download_fake()
    pinned = []
    opened = []

    index = ["abc/LICENSE", "moved/LICENSE", "gone/LICENSE"]
    sources = "abc/LICENSE https://a.test/x {url}\nmoved/LICENSE {url}.old\n".format(url = _SOURCE_URL)

    def path(label):
        if label.repo_name.endswith("dx_source_index"):
            return struct(dirname = struct(get_child = lambda name: struct(exists = name in index)))
        opened.append(label.repo_name.rpartition("+")[2])
        return struct(dirname = struct(get_child = lambda name: struct(name = name)))

    rctx = struct(
        name = "fake",
        copy = lambda source, path, executable: calls.append(["copy", source.name, path, executable]),
        download = lambda **options: pinned.append(options["url"]) if options.get("block", True) else download(**options),
        path = path,
        read = lambda file, watch: {"SOURCES": sources}[file.name],
    )
    fetch_pinned(rctx, [_SOURCE_URL], sha256 = "new", download_as = "b")
    fetch_pinned(rctx, ["https://a.test/LICENSE"], sha256 = "abc", download_as = "c")
    untouched = list(opened)
    fetch_pinned(rctx, [_SOURCE_URL], sha256 = "abc", download_as = "bin/a", executable = True)
    fetch_pinned(rctx, [_SOURCE_URL], sha256 = "moved", download_as = "stale")
    fetch_pinned(rctx, [_SOURCE_URL], sha256 = "gone", download_as = "missing")
    fetch_files(rctx, [
        struct(canonical_id = "dx-d", path = "d", sha256 = "abc", urls = [_SOURCE_URL]),
        struct(canonical_id = "dx-e", path = "e", sha256 = "new", urls = [_SOURCE_URL]),
    ])
    return [
        expect_equal("a file that is not in the archive does not fetch the archive", untouched, []),
        expect_equal("a file pinned on the source host is copied from @dx_source_files, and downloaded only when it is not in there", calls, [
            ["copy", "abc/LICENSE", "bin/a", True],
            ["copy", "abc/LICENSE", "d", False],
            ["download", [_SOURCE_URL], "e", "new", "dx-e", False],
            ["wait", "e"],
        ]),
        expect_equal("fetch_pinned downloads a file that is from another host, not in @dx_source_files, or in there from another url", pinned, [[_SOURCE_URL], ["https://a.test/LICENSE"], [_SOURCE_URL], [_SOURCE_URL]]),
    ]

def _cell_fake():
    calls = []
    files = {}

    def download_and_extract(url, sha256, stripPrefix, type, **_options):
        calls.append(["download_and_extract", url, sha256, stripPrefix, type])
        files["bin/tool"] = True
        files["share/doc"] = True
        return struct(success = True)

    def delete(path):
        calls.append(["delete", path])

    def file(path, content, **_options):
        calls.append(["file", path, content])

    return struct(
        name = "fake",
        calls = calls,
        delete = delete,
        download_and_extract = download_and_extract,
        file = file,
        path = lambda p: struct(exists = p in files),
        repo_metadata = lambda reproducible: reproducible,
    )

def _cell_fetch_checks():
    rctx = _cell_fake()
    cell_fetch(rctx, "tool", {
        "binary": "bin/tool",
        "dropped": ["share/doc"],
        "files": {"etc/tool.conf": "tmp = /tmp\n"},
        "overlays": [{"sha256": "def", "type": "tar.zst", "urls": ["https://a.test/extra.pkg.tar.zst"]}],
        "sha256": "abc",
        "strip_prefix": "base",
        "urls": ["https://a.test/base.tar.zst"],
    }, "filegroup()")
    msys2 = PINS["dx_msys2"]["cells"]["windows_x86_64"]
    return [
        expect_equal("cell_fetch extracts each overlay over the cell after its archive, then writes the cell's files and deletes the dropped paths", rctx.calls, [
            ["download_and_extract", ["https://a.test/base.tar.zst"], "abc", "base", ""],
            ["download_and_extract", ["https://a.test/extra.pkg.tar.zst"], "def", "", "tar.zst"],
            ["file", "etc/tool.conf", "tmp = /tmp\n"],
            ["delete", "share/doc"],
            ["file", "REPO.bazel", ""],
            ["file", "BUILD.bazel", "filegroup()"],
        ]),
        expect_equal("the pinned MSYS2 bash ships diffutils for cmp and diff", [o["urls"][0].rpartition("/")[2].partition("-")[0] for o in msys2.get("overlays", [])], ["diffutils"]),
    ]

def _deb_fake():
    calls, download = _download_fake()
    present = {}

    def extract(archive, output):
        if type(archive) == "string":
            calls.append(["extract", archive, output])
            present[output + "/data.tar.zst"] = True
            return
        calls.append(["extract", archive.basename, output])
        present[output + "/lib/libdemo.so.1"] = True
        present[output + "/usr/share/doc/demo/copyright"] = True

    def path(p):
        def readdir():
            return [path(entry) for entry in present if entry.startswith(p + "/") and "/" not in entry[len(p) + 1:]]

        return struct(basename = p.rpartition("/")[2], exists = p in present, realpath = p, readdir = readdir)

    def rename(source, target):
        calls.append(["rename", source, target])

    def read(source):
        return "license of " + source.basename

    def file(target, content, executable):
        calls.append(["file", target, content, executable])

    def delete(target):
        calls.append(["delete", target])

    return struct(name = "fake", calls = calls, download = download, extract = extract, path = path, rename = rename, read = read, file = file, delete = delete)

def _deb_closure_checks():
    rctx = _deb_fake()
    package = struct(
        copyright = "usr/share/doc/demo/copyright",
        deb = "debian/20240701T000000Z/pool/main/d/demo/demo_1.0_amd64.deb",
        libraries = {"libdemo.so.1": "lib/libdemo.so.1"},
        package = "demo",
        sha256 = "abc",
    )

    def urls(package):
        return ["https://fast.test/" + package.deb, "https://slow.test/" + package.deb]

    deb_closure(rctx, urls, [package], "closure")
    return [
        expect_equal("deb_closure fetches each .deb by digest and a mirror-independent canonical id, then unpacks it", rctx.calls, [
            ["download", ["https://fast.test/" + package.deb, "https://slow.test/" + package.deb], "_debs/demo.deb", "abc", "dx-deb:demo_1.0_amd64.deb", False],
            ["wait", "_debs/demo.deb"],
            ["extract", "_debs/demo.deb", "_debs/demo"],
            ["extract", "data.tar.zst", "_debs/demo/data"],
            ["rename", "_debs/demo/data/lib/libdemo.so.1", "closure/lib/libdemo.so.1"],
            ["file", "closure/licenses/demo", "license of copyright", False],
            ["delete", "_debs"],
        ]),
    ]

def _archive_starlark_fake(roots, files):
    calls = []

    def node(path):
        def readdir():
            names = {file.removeprefix(path + "/").partition("/")[0]: True for file in files if file.startswith(path + "/")}
            return [node(path + "/" + name) for name in names]

        return struct(basename = path.rpartition("/")[2], is_dir = path not in files, name = path, readdir = readdir)

    def path(marker):
        calls.append(["path", marker.name])
        root = node(marker.repo_name)
        return struct(dirname = struct(dirname = root) if marker.package else root)

    def watch(*paths):
        calls.append(["watch", [path.name for path in paths]])

    def file(target, content, executable):
        calls.append(["file", target, content, executable])

    return struct(attr = struct(roots = roots), calls = calls, file = file, path = path, read = lambda source: "text of " + source.name, watch = watch)

def _archive_starlark_checks():
    rctx = _archive_starlark_fake(
        {
            struct(name = "@one//:BUILD.bazel", package = "", repo_name = "one"): "first",
            struct(name = "@two//rules:BUILD.bazel", package = "rules", repo_name = "two"): "second",
        },
        ["one/BUILD.bazel", "one/defs.bzl", "one/lib/types.scl", "two/README.md", "two/rules/BUILD.bazel", "two/rules/rules.bzl"],
    )
    copy_starlark(rctx)
    return [
        expect_equal("copy_starlark asks for every repository before it lists one, and for every file before it reads one", rctx.calls, [
            ["watch", ["@one//:BUILD.bazel", "@two//rules:BUILD.bazel"]],
            ["path", "@one//:BUILD.bazel"],
            ["path", "@two//rules:BUILD.bazel"],
            ["watch", ["one/defs.bzl", "one/lib/types.scl", "two/rules/rules.bzl"]],
            ["file", "first/defs.bzl", "text of one/defs.bzl", False],
            ["file", "first/lib/types.scl", "text of one/lib/types.scl", False],
            ["file", "second/rules/rules.bzl", "text of two/rules/rules.bzl", False],
        ]),
    ]

def repo_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("sha256 pins", digest_error("demo", "abc", ""), ""),
            expect_equal("integrity pins", digest_error("demo", "", "sha512-abc"), ""),
            expect_equal("no digest is rejected", digest_error("demo", "", ""), "demo: set sha256 or integrity; an archive without a digest is not pinned"),
            expect_equal("a file pin with output is rejected", output_error("demo", "file", "sub"), "demo: output is for archives only, not type file"),
            expect_equal("a jar pin with output is rejected", output_error("demo", "jar", "sub"), "demo: output is for archives only, not type jar"),
            expect_equal("an archive pin with output is accepted", output_error("demo", "zip", "sub"), ""),
            expect_equal("a file pin without output is accepted", output_error("demo", "file", ""), ""),
        ] + _gem_extract_checks() + _drop_paths_checks() + _fetch_pinned_checks() + _netrc_auth_checks() + _fetch_files_checks() + _source_file_checks() + _cell_fetch_checks() + _deb_closure_checks() + _archive_starlark_checks(),
    )
