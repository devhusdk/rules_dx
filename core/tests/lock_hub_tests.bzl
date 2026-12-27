"""The checks on the shared lock hub."""

load("//core:lock_repo.bzl", "delete_build_files")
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

def _left_after_delete(folders = [], files = []):
    """Returns the entries of `pkg` that stay on a disk that ignores case."""
    entries = {"pkg/" + name: True for name in folders} | {"pkg/" + name: False for name in files}

    def path(name):
        found = [entry for entry in entries if entry.lower() == name.lower()]
        return struct(entries = found, exists = bool(found), is_dir = bool(found) and entries[found[0]])

    def delete(path):
        for entry in path.entries:
            entries.pop(entry)

    delete_build_files(struct(delete = delete, path = path), "pkg")
    return list(entries)

def _metadata(direct = [], dev = []):
    return {"reproducible": True, "root_module_direct_deps": direct, "root_module_direct_dev_deps": dev}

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
        expect_equal("the BUILD files of an archive go", _left_after_delete(files = ["BUILD", "BUILD.bazel", "a.php"]), ["pkg/a.php"]),
        expect_equal("a build folder stays on a disk that ignores case", _left_after_delete(folders = ["build"], files = ["BUILD.bazel", "a.php"]), ["pkg/build", "pkg/a.php"]),
        expect_equal("the default hub keeps its name", hub_name("composer", ""), "composer"),
        expect_equal("another set is <hub>_<dir>", hub_name("composer", "tools/web"), "composer_tools.web"),
    ]

lock_hub_tests = load_tests(_checks)
