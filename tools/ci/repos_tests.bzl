"""Coverage of the walks behind @dx_test_tags_sources and @dx_consumer_fixtures."""

load("//core/testing:defs.bzl", "expect_equal", "expect_false", "expect_true", "load_tests")
load(":repos.bzl", "api_skipped", "build_file_labels", "consumer_fixture_paths", "dx_ignored", "e2e_generated", "ignored_patterns", "link_files", "rebased_labels", "skipped", "snapshot_paths", "walk", "with_default_modules")

visibility("private")

_REPO_BAZEL = """repo(default_visibility = [])

ignore_directories([
    "**/repo",
    "*/tests/consumer",
    ".cache/dx",
    ".claude",
    "bin*",
    "rules_dx",
])
"""

def _file(name):
    return struct(name = name, is_dir = False, is_link = False)

def _dir(name):
    return struct(name = name, is_dir = True, is_link = False)

def _link(name):
    return struct(name = name, is_dir = True, is_link = True)

_TREE = {
    "": [_dir(".cache"), _dir(".claude"), _dir(".dx"), _dir(".git"), _dir(".tmp"), _file("BUILD.bazel"), _file("MODULE.bazel"), _link("bazel-bin"), _link("bin"), _dir("cli"), _dir("rules_dx"), _dir("target"), _dir("tools")],
    ".claude": [_dir("worktrees")],
    ".claude/worktrees": [_dir("x")],
    ".claude/worktrees/x": [_file("BUILD.bazel")],
    ".cache": [_dir("dx")],
    ".dx": [_file("results.json")],
    ".cache/dx": [_dir("leases")],
    ".cache/dx/leases": [_dir("process-groups")],
    ".cache/dx/leases/process-groups": [_file("1-0.lock")],
    ".git": [_file("HEAD")],
    ".tmp": [_file("defs.bzl")],
    "bazel-bin": [_file("BUILD.bazel")],
    "bin": [_file("BUILD.bazel")],
    "cli": [_file("BUILD.bazel"), _dir("entrypoint"), _dir("target")],
    "cli/entrypoint": [_dir("consumer_sets"), _file("surface.bzl")],
    "cli/entrypoint/consumer_sets": [_file("BUILD.bazel"), _dir("repo")],
    "cli/entrypoint/consumer_sets/repo": [_file("BUILD.bazel")],
    "cli/target": [_file("defs.bzl")],
    "rules_dx": [_file("BUILD.bazel")],
    "target": [_dir("debug")],
    "target/debug": [_file("BUILD.bazel")],
    "tools": [_dir("ci"), _link("linked"), _dir("node_modules")],
    "tools/ci": [_file("BUILD.bazel"), _file("repos.bzl")],
    "tools/linked": [_file("BUILD.bazel")],
    "tools/node_modules": [_file("BUILD.bazel")],
}

_DIRECTORIES = ["", ".dx", "cli", "cli/entrypoint", "cli/entrypoint/consumer_sets", "tools", "tools/ci"]

_FILES = [
    ".dx/results.json",
    "BUILD.bazel",
    "MODULE.bazel",
    "cli/BUILD.bazel",
    "cli/entrypoint/consumer_sets/BUILD.bazel",
    "cli/entrypoint/surface.bzl",
    "tools/ci/BUILD.bazel",
    "tools/ci/repos.bzl",
]

def _with(directory, entry):
    tree = dict(_TREE)
    tree[directory] = tree[directory] + [entry]
    return tree

def _walk(tree, roots = [""]):
    listed = []

    def readdir(path):
        listed.append(path)
        return tree[path]

    result = walk(ignored_patterns(_REPO_BAZEL), readdir, roots)
    return struct(directories = result.directories, files = result.files, listed = sorted(listed))

def _unchanged(name, directory, entry):
    after = _walk(_with(directory, entry))
    return [
        expect_true(name + " is in no listed directory", directory not in after.listed),
        expect_equal(name + " leaves the listed directories unchanged", after.listed, _DIRECTORIES),
        expect_equal(name + " leaves the files unchanged", after.files, _FILES),
    ]

def _link_events(copies):
    events = []
    linked = {}

    def symlink(target, link):
        events.append("link " + link)
        linked[link] = struct(realpath = link if copies else target.realpath)

    def watch(*targets):
        events.append("watch " + " ".join([target.realpath for target in targets]))

    link_files(
        struct(path = lambda link: linked[link], symlink = symlink, watch = watch),
        {"snap/a": struct(realpath = "/src/a"), "snap/b": struct(realpath = "/src/b"), "snap/c": struct(realpath = "/src/c")},
    )
    return events

def _checks():
    ignored = ignored_patterns(_REPO_BAZEL)
    before = _walk(_TREE)
    edited = _walk(_with("tools/ci", _file("test.bzl")))
    rooted = _walk(_TREE, ["cli/entrypoint", "tools/ci"])
    return [
        expect_equal("ignored patterns", ignored, [["**", "repo"], ["*", "tests", "consumer"], [".cache", "dx"], [".claude"], ["bin*"], ["rules_dx"]]),
        expect_true("ignored path", skipped(".cache/dx", _dir("dx"), ignored)),
        expect_true("git directory", skipped(".git", _dir(".git"), ignored)),
        expect_true("output symlink", skipped("bazel-rules_dx", _link("bazel-rules_dx"), ignored)),
        expect_true("root output file name", skipped("bazel-out", _file("bazel-out"), ignored)),
        expect_false("bazel- source file below the root", skipped("docs/bazel-for-dx-users.md", _file("bazel-for-dx-users.md"), ignored)),
        expect_true("nested target", skipped("cli/target", _dir("target"), ignored)),
        expect_true("nested node_modules", skipped("tools/node_modules", _dir("node_modules"), ignored)),
        expect_true("directory symlink", skipped("tools/linked", _link("linked"), ignored)),
        expect_false("source directory", skipped("tools/ci", _dir("ci"), ignored)),
        expect_false("source file", skipped("tools/ci/repos.bzl", _file("repos.bzl"), ignored)),
        expect_false("ignored name below the root", skipped("tools/bin", _dir("bin"), ignored)),
        expect_true("ignored consumer directory", skipped("go/tests/consumer", _dir("consumer"), ignored)),
        expect_false("consumer directory two levels down", skipped("tools/go/tests/consumer", _dir("consumer"), ignored)),
        expect_false("tests directory", skipped("go/tests", _dir("tests"), ignored)),
        expect_true("ignored name at the root", skipped("repo", _dir("repo"), ignored)),
        expect_true("ignored name at any depth", skipped("go/tests/fixtures/a/repo", _dir("repo"), ignored)),
        expect_false("longer name", skipped("go/repository", _dir("repository"), ignored)),
        expect_true("ignored name start", skipped("bin2", _dir("bin2"), ignored)),
        expect_false("source file with an ignored name", skipped("go/repo", _file("repo"), ignored)),
        expect_equal(
            "consumer fixture text files by language",
            consumer_fixture_paths(["go/tests/consumer/BUILD.bazel", "go/tests/consumer/pkg/a.go", "msix/tests/consumer/BUILD.bazel", "msix/tests/consumer/logo.png"]),
            {"go": ["go/tests/consumer/BUILD.bazel", "go/tests/consumer/pkg/a.go"], "msix": ["msix/tests/consumer/BUILD.bazel"]},
        ),
        expect_equal("consumer fixture of images only", consumer_fixture_paths(["msix/tests/consumer/logo.png"]), {}),
        expect_equal(
            "default consumer module is added",
            with_default_modules("go", {"go/tests/consumer/BUILD.bazel": "b"}, "dep {version}\n", "1.2.3"),
            {"go/tests/consumer/BUILD.bazel": "b", "go/tests/consumer/consumer.MODULE.bazel": "dep 1.2.3\n"},
        ),
        expect_equal(
            "own consumer module is kept",
            with_default_modules("cc", {"cc/tests/consumer/consumer.MODULE.bazel": "own"}, "dep {version}\n", "1.2.3"),
            {"cc/tests/consumer/consumer.MODULE.bazel": "own"},
        ),
        expect_equal(
            "snapshot paths",
            snapshot_paths([".bazelrc", ".dx/.gitattributes", ".dx/bazelrc", "MODULE.bazel", "a/BUILD", "a/b.bzl", "a/x.rs", "docs/README.md", "go/README.md", "go/lang.json", "go/sub/lang.json", "rust/lang.json", "x.BUILD.bazel"]),
            struct(
                sources = ["a/BUILD", "a/b.bzl"],
                files = [".bazelrc", ".dx/.gitattributes", ".dx/bazelrc", "MODULE.bazel", "go/README.md", "go/lang.json", "rust/lang.json", "x.BUILD.bazel"],
            ),
        ),
        expect_equal(
            "BUILD file labels",
            build_file_labels(["BUILD.bazel", "a/BUILD", "a/BUILD.bazel", "a/b/BUILD", "a/b/c.BUILD.bazel", "d/x.bzl"]),
            ["//:BUILD.bazel", "//a:BUILD.bazel", "//a/b:BUILD"],
        ),
        expect_equal("linked files are not watched", _link_events(copies = False), ["link snap/a", "link snap/b", "link snap/c"]),
        expect_equal("copied files are watched in one call", _link_events(copies = True), ["link snap/a", "watch /src/a /src/b /src/c", "link snap/b", "link snap/c"]),
        expect_equal("dx ignore block", dx_ignored("a\n/b\n# dx:begin\n/ruff.toml\n/biome.json\n# dx:end\n/c\n"), {"biome.json": True, "ruff.toml": True}),
        expect_equal("no dx ignore block", dx_ignored("/target\n"), {}),
        expect_true("e2e preset", e2e_generated("e2e/.dx")),
        expect_true("e2e sub-workspace preset", e2e_generated("e2e/root_only_tag/.dx")),
        expect_true("e2e lock", e2e_generated("e2e/root_only_tag/MODULE.bazel.lock")),
        expect_true("e2e root config", e2e_generated("e2e/ruff.toml")),
        expect_true("e2e rules_dx wiring", e2e_generated("e2e/third_party/rules_dx")),
        expect_false("e2e module", e2e_generated("e2e/MODULE.bazel")),
        expect_false("e2e other third_party", e2e_generated("e2e/third_party/zlib")),
        expect_false("e2e bazelrc", e2e_generated("e2e/.bazelrc")),
        expect_false("api fixture image", api_skipped("logo.png")),
        expect_true("api fixture consumer module", api_skipped("consumer.MODULE.bazel")),
        expect_equal(
            "api fixture labels",
            rebased_labels('load("@rules_dx//go:defs.bzl", "x")\nx(deps = [":a", "//:b", "//src:c"], visibility = ["//visibility:public"])\n', "go/tests/consumer"),
            'load("@rules_dx//go:defs.bzl", "x")\nx(deps = [":a", "//go/tests/consumer:b", "//go/tests/consumer/src:c"], visibility = ["//visibility:public"])\n',
        ),
        expect_equal("listed directories", before.listed, _DIRECTORIES),
        expect_equal("returned directories", before.directories, _DIRECTORIES),
        expect_equal("files", before.files, _FILES),
        expect_equal("new source file is in a listed directory", edited.listed, _DIRECTORIES),
        expect_equal("new source file is found", edited.files, sorted(_FILES + ["tools/ci/test.bzl"])),
        expect_equal("rooted walk lists only the roots", rooted.listed, ["cli/entrypoint", "cli/entrypoint/consumer_sets", "tools/ci"]),
        expect_equal("rooted walk files", rooted.files, ["cli/entrypoint/consumer_sets/BUILD.bazel", "cli/entrypoint/surface.bzl", "tools/ci/BUILD.bazel", "tools/ci/repos.bzl"]),
    ] + _unchanged(
        "lease file",
        ".cache/dx/leases/process-groups",
        _file("2-0.lock"),
    ) + _unchanged(
        "worktree file",
        ".claude/worktrees/x",
        _file("defs.bzl"),
    ) + _unchanged(
        "target file",
        "target/debug",
        _file("defs.bzl"),
    ) + _unchanged(
        "scratch file",
        ".tmp",
        _file("BUILD.bazel"),
    ) + _unchanged(
        "output symlink file",
        "bin",
        _file("defs.bzl"),
    ) + _unchanged(
        "fixture repo file",
        "cli/entrypoint/consumer_sets/repo",
        _file("defs.bzl"),
    )

repos_tests = load_tests(_checks)
