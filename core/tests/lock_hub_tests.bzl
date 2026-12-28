"""The checks on the shared lock hub."""

load("//core:lock_repo.bzl", "write_build_files")
load("//core:package_metadata.bzl", "locked_metadata_build", "pinned_purl", "with_package_metadata")
load("//core:pins.bzl", "create_hubs", "hub_name", "lock_problems", "read_lock")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")

visibility("private")

_DIGEST = "a" * 64

_PINNED = {"sha256": _DIGEST, "urls": ["https://registry.example/alpha.pkg"]}

_BAD_DIGESTS = {
    "an empty digest": {"sha256": ""},
    "a list digest": {"sha256": ["a"] * 64},
    "a missing digest": {},
    "a non hex digest": {"sha256": "z" * 64},
    "a number digest": {"sha256": 64},
    "a short digest": {"sha256": "abc"},
    "an upper case digest": {"sha256": "A" * 64},
}

def _package(name, deps = [], archive = _PINNED):
    return {"archives": [archive], "deps": deps, "name": name, "version": "1.0.0"}

def _lock(archive, *packages):
    return {
        "ecosystem": "fixture",
        "inputs": {"fixture.json": _DIGEST},
        "packages": [_package("alpha", archive = archive)] + list(packages),
        "schema": 1,
    }

def _module(name, *tags, is_root = False):
    return struct(name = name, is_root = is_root, tags = struct(lock = list(tags)))

def _tag(name, dev = False):
    return struct(name = name, dev = dev)

def _hubs(*modules):
    created = []

    def create(tag):
        created.append(tag.name)
        return [tag.name]

    metadata = create_hubs(
        struct(
            extension_metadata = lambda **kwargs: kwargs,
            is_dev_dependency = lambda tag: tag.dev,
            modules = modules,
        ),
        "fixture",
        create,
    )
    return created, metadata

def _duplicate_hub_impl(_ctx):
    _hubs(_module("app", _tag("packages"), is_root = True), _module("dep", _tag("packages")))

duplicate_hub = rule(
    doc = "Declares one hub name in two modules, which must fail.",
    implementation = _duplicate_hub_impl,
)

def _repeated_hub_impl(_ctx):
    _hubs(_module("app", _tag("packages"), _tag("packages", dev = True), is_root = True))

repeated_hub = rule(
    doc = "Declares one hub name twice in the root module, which must fail.",
    implementation = _repeated_hub_impl,
)

def _damaged_lock_impl(_ctx):
    read_lock(struct(read = lambda _: "<<<<<<< HEAD\n{"), struct(lock = "//:gems.lock.json"))

damaged_lock = rule(
    doc = "Reads a lock with merge conflict markers, which must fail.",
    implementation = _damaged_lock_impl,
)

def _package_files(files, files_root):
    """Returns the files of `pkg` after its BUILD files are written, with their text."""
    entries = {"/".join([part for part in ["pkg", files_root, name] if part]): "of the archive" for name in files}

    def below(folder):
        return [entry for entry in entries if entry.startswith(folder + "/")]

    def file(path, content):
        if below(path):
            fail("%s is a folder" % path)
        entries[path] = "of the hub" if content else ""

    def path(folder):
        names = {entry[len(folder) + 1:].split("/")[0]: True for entry in below(folder)}
        return struct(
            exists = bool(names),
            readdir = lambda: [struct(basename = name, path = folder + "/" + name) for name in names],
        )

    def delete(entry):
        for gone in below(entry.path) + [entry.path]:
            entries.pop(gone, None)

    write_build_files(struct(delete = delete, file = file, path = path), "pkg", "build text", files_root)
    return entries

def _metadata(direct = [], dev = []):
    return {"reproducible": True, "root_module_direct_deps": direct, "root_module_direct_dev_deps": dev}

def _locked_purls(ecosystem, *packages):
    text = locked_metadata_build(ecosystem, list(packages))
    return [line.removeprefix("    purl = ").removesuffix(",").strip("\"") for line in text.split("\n") if line.startswith("    purl = ")]

def _checks():
    pinned = _PINNED
    lock = _lock(pinned)
    return [
        expect_equal("a pinned lock has no problem", lock_problems(_lock(pinned)), []),
        expect_equal(
            "each malformed digest is the one problem, naming the package",
            {case: lock_problems(_lock(dict(archive, urls = pinned["urls"]))) for case, archive in _BAD_DIGESTS.items()},
            {case: ["package alpha has an archive without a 64 hex character sha256"] for case in _BAD_DIGESTS},
        ),
        expect_equal("a plain http url fails", lock_problems(_lock({"sha256": _DIGEST, "urls": ["http://registry.example/a"]})), ["package alpha has an archive without https urls"]),
        expect_equal("another schema fails", lock_problems(dict(_lock(pinned), schema = 2)), ["has schema 2, not 1"]),
        expect_equal("a dep inside the lock resolves", lock_problems(_lock(pinned, _package("beta", deps = ["alpha"]))), []),
        expect_equal("a duplicate name fails", lock_problems(_lock(pinned, _package("alpha"))), ["package alpha appears 2 times"]),
        expect_equal("a dangling dep fails", lock_problems(_lock(pinned, _package("beta", deps = ["gamma"]))), ["package beta depends on gamma, which is not in the lock"]),
        expect_equal("a package that is not an object fails", lock_problems(_lock(pinned, "beta")), ["has a package that is not a JSON object"]),
        expect_equal("a strip_prefix that is not a string fails", lock_problems(_lock(dict(pinned, strip_prefix = 1))), ["package alpha has an archive whose strip_prefix is not a string"]),
        expect_equal("a sound lock is read", read_lock(struct(read = json.encode), struct(lock = lock)), lock),
        expect_equal("no lock tag creates nothing", _hubs(_module("app", is_root = True)), ([], _metadata())),
        expect_equal(
            "every tag creates a hub and only the tags of the root module are its direct deps",
            _hubs(_module("app", _tag("prod"), _tag("test", dev = True), is_root = True), _module("dep", _tag("other"))),
            (["prod", "test", "other"], _metadata(direct = ["prod"], dev = ["test"])),
        ),
        expect_equal(
            "a file named build or BUILD stays, and the hub's BUILD.bazel replaces that of the archive",
            [_package_files([name, "BUILD.bazel", "a.php"], "files") for name in ["build", "BUILD"]],
            [
                {
                    "pkg/BUILD.bazel": "of the hub",
                    "pkg/files/" + name: "of the archive",
                    "pkg/files/BUILD.bazel": "of the hub",
                    "pkg/files/a.php": "of the archive",
                }
                for name in ["build", "BUILD"]
            ],
        ),
        expect_equal(
            "a file or folder of the archive named BUILD.bazel in any case makes way for that of the hub",
            [
                _package_files([name, "a.php", "src/build.bazel"], files_root)
                for name in ["build.bazel", "Build.Bazel", "BUILD.bazel/x.php", "build.bazel/x.php"]
                for files_root in ["files", ""]
            ],
            [
                {
                    "pkg/BUILD.bazel": "of the hub",
                    "pkg/files/BUILD.bazel": "of the hub",
                    "pkg/files/a.php": "of the archive",
                    "pkg/files/src/build.bazel": "of the archive",
                },
                {
                    "pkg/BUILD.bazel": "of the hub",
                    "pkg/a.php": "of the archive",
                    "pkg/src/build.bazel": "of the archive",
                },
            ] * 4,
        ),
        expect_equal("a hub without a files folder writes one BUILD file", _package_files([], ""), {"pkg/BUILD.bazel": "of the hub"}),
        expect_equal(
            "a locked package is named in the purl type of its ecosystem, with the digest of its one archive",
            [
                _locked_purls("cpan", _package("Text-CSV", archive = {"sha256": _DIGEST, "urls": ["https://cpan.example/authors/id/I/IS/ISHIGAKI/Text-CSV-1.0.0.tar.gz"]})),
                _locked_purls("composer", _package("composer/semver")),
                _locked_purls("swiftpm", _package("swift-log", archive = {"sha256": _DIGEST, "urls": ["https://github.com/apple/swift-log/archive/1.0.0.tar.gz"]})),
                _locked_purls("fixture", {"name": "alpha", "version": "1.0.0"}),
            ],
            [
                ["pkg:cpan/ISHIGAKI/Text-CSV@1.0.0?checksum=sha256:" + _DIGEST],
                ["pkg:composer/composer/semver@1.0.0?checksum=sha256:" + _DIGEST],
                ["pkg:swift/github.com/apple/swift-log@1.0.0?checksum=sha256:" + _DIGEST],
                ["pkg:generic/alpha@1.0.0"],
            ],
        ),
        expect_equal(
            "a pinned download is named in the purl type of the registry its URL points into",
            [
                pinned_purl("dx_adler2", "2.0.1", "", ["https://static.crates.io/crates/adler2/adler2-2.0.1.crate"]),
                pinned_purl("dx_jmh_core", "1.37", "", ["https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-core/1.37/jmh-core-1.37.jar"]),
                pinned_purl("dx_cjson", "1.7.19", "", ["https://github.com/DaveGamble/cJSON/archive/refs/tags/v1.7.19.tar.gz"]),
                pinned_purl("dx_other", "1.0.0", _DIGEST, ["https://example.com/other-1.0.0.tar.gz"]),
            ],
            [
                "pkg:cargo/adler2@2.0.1",
                "pkg:maven/org.openjdk.jmh/jmh-core@1.37",
                "pkg:github/davegamble/cjson@1.7.19",
                "pkg:generic/dx_other@1.0.0?checksum=sha256:" + _DIGEST,
            ],
        ),
        expect_equal(
            "the metadata of a package joins the package call of its BUILD file or adds one",
            [with_package_metadata(text, ["a"]) for text in ["filegroup()", 'load("x", "y")\n\npackage(default_visibility = [])']],
            [
                'package(default_package_metadata = ["//_dx_package_metadata:a"])\nfilegroup()',
                'load("x", "y")\n\npackage(default_package_metadata = ["//_dx_package_metadata:a"], default_visibility = [])',
            ],
        ),
        expect_equal("the default hub keeps its name", hub_name("composer", ""), "composer"),
        expect_equal("another set is <hub>_<dir>", hub_name("composer", "tools/web"), "composer_tools.web"),
    ]

lock_hub_tests = load_tests(_checks)
