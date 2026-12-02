"""Module extensions for tools/testing."""

load("@bazel_tools//tools/build_defs/repo:http.bzl", "http_file")
load("//python/tests:sdist_cargo_vendor.bzl", _sdist_cargo_vendor = "sdist_cargo_vendor")
load("//tools/bazelisk:release.bzl", "bazel_release")
load(":nested_repository_cache.bzl", "digest_integrity", "nested_cache_file", "nested_repository_cache_set", "parse_cache_list")

_PLATFORMS = ["darwin-arm64", "darwin-x86_64", "linux-arm64", "linux-x86_64", "windows-arm64", "windows-x86_64"]

def _suffix(platform):
    return ".exe" if platform.startswith("windows-") else ""

def _fetch_shas(mctx, release):
    shas = {}
    for platform in _PLATFORMS:
        path = "sha256_" + platform
        mctx.download(
            url = "{}-{}{}.sha256".format(release.url, platform, _suffix(platform)),
            output = path,
        )
        sha256 = mctx.read(path).strip().split(" ")[0]
        valid = len(sha256) == 64 and all([c in "0123456789abcdef" for c in sha256.elems()])
        if not valid:
            fail("bad sha256 for bazel {} {}: {}".format(release.version, platform, sha256))
        shas[platform] = sha256
    return shas

def _nested_bazel_impl(mctx):
    """Declares one pinned Bazel binary per platform."""
    pin = mctx.read(Label("//:.bazelversion")).strip()
    release = bazel_release(pin)
    shas = mctx.facts.get(pin)
    if not shas or not all([p in shas for p in _PLATFORMS]):
        shas = _fetch_shas(mctx, release)
    for platform in _PLATFORMS:
        http_file(
            name = "nested_bazel_" + platform.replace("-", "_"),
            downloaded_file_path = "bazel" + _suffix(platform),
            executable = True,
            sha256 = shas[platform],
            urls = ["{}-{}{}".format(release.url, platform, _suffix(platform))],
        )
    return mctx.extension_metadata(reproducible = True, facts = {pin: shas})

nested_bazel = module_extension(
    implementation = _nested_bazel_impl,
    doc = "Creates the pinned Bazel binaries for nested Bazel tests.",
)

def _nested_repository_cache_impl(mctx):
    """Declares one nested_cache_file per list entry and one `cache` repository per set."""
    declared = {}
    for module in mctx.modules:
        for cache_set in module.tags.set:
            entries = parse_cache_list(mctx.read(cache_set.list), str(cache_set.list))
            repos = {}
            for digest, urls in entries.items():
                repo = "nested_cache_" + digest
                repos[digest] = repo
                if digest not in declared:
                    declared[digest] = urls
                    nested_cache_file(
                        name = repo,
                        integrity = digest_integrity(digest),
                        urls = [url for url in urls if url.startswith("https://")],
                    )
            nested_repository_cache_set(
                name = cache_set.name,
                entries = json.encode(repos),
                urls = json.encode(entries),
                rule_bzl = Label(":nested_repository_cache.bzl"),
            )
    return mctx.extension_metadata(reproducible = True)

nested_repository_cache = module_extension(
    implementation = _nested_repository_cache_impl,
    doc = "Creates the repository cache sets of nested Bazel tests.",
    tag_classes = {
        "set": tag_class(
            doc = "One cache set: every file a nested consumer downloads.",
            attrs = {
                "list": attr.label(mandatory = True, doc = "The checked-in list of `<url> <hex digest>` lines."),
                "name": attr.string(mandatory = True, doc = "The repository whose `cache` target carries the set."),
            },
        ),
    },
)

sdist_cargo_vendor = _sdist_cargo_vendor
