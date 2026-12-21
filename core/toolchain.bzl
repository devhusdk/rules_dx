"""Pinned-toolchain factory: one repository per cell, plus the checks every pin table shares."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/private/testing:build_text.bzl", "build_strings", "parse_build")
load("//core/private/testing:defs.bzl", "expect_equal", "expect_true")
load(":pins.bzl", "is_sha256")

visibility(["//cc/...", "//core/...", "//cuda/...", "//d/...", "//deploy/...", "//elixir/...", "//erlang/...", "//fortran/...", "//haskell/...", "//lua/...", "//msix/...", "//ocaml/...", "//powershell/...", "//python/...", "//qt/...", "//rust/...", "//scala/...", "//swift/...", "//tools/..."])

_WALK_LIMIT = 1000000

def pin_checks(cells, version, archive_attr = "archive"):
    """Returns the checks every archive pin table shares."""
    pins = cells.values()
    return [
        expect_true("digests are sha256", all([is_sha256(p.sha256) for p in pins])),
        expect_true("urls name the version and archive", all([version in p.urls[0] and p.urls[0].endswith(getattr(p, archive_attr)) for p in pins])),
        expect_equal("cells are host cells", [c for c in cells if c not in HOST_PLATFORMS], []),
    ]

def digest_problems(name, value):
    """Returns the sorted "<path>: <problem>" strings for every sha256 and urls nested in value."""
    problems = []
    stack = [(name, value)]
    for _ in range(_WALK_LIMIT):
        if not stack:
            return sorted(problems)
        path, node = stack.pop()
        if type(node) == "list":
            stack.extend([("{}[{}]".format(path, i), item) for i, item in enumerate(node)])
        elif type(node) == "dict":
            if "sha256" in node:
                digest = node["sha256"]
                if not (is_sha256(digest) or (type(digest) == "dict" and len(digest) > 0 and all([is_sha256(d) for d in digest.values()]))):
                    problems.append(path + ": sha256 is not 64 lowercase hex characters")
            if "urls" in node:
                urls = node["urls"]
                if type(urls) != "list" or len(urls) == 0 or not all([type(url) == "string" and url.startswith("https://") for url in urls]):
                    problems.append(path + ": urls is not a non-empty list of https urls")
            stack.extend([(path + "." + key, item) for key, item in node.items()])
    fail("{}: more than {} nested values".format(name, _WALK_LIMIT))

def hub_checks(hub, toolchain_type, count, forbidden = []):
    """Returns the checks every toolchain hub BUILD file shares: it parses, loads nothing, declares count toolchains, one of the type, and names no forbidden repository."""
    parsed = parse_build(hub)
    toolchains = [call for call in parsed.calls if call.kind == "toolchain"]
    strings = build_strings(hub) if not parsed.error else []
    return [
        expect_equal("hub parses", parsed.error, ""),
        expect_equal("hub loads nothing", [call.args for call in parsed.calls if call.kind == "load"], []),
        expect_true("hub declares a toolchain of the toolchain type", toolchain_type in [call.kwargs.get("toolchain_type") for call in toolchains]),
        expect_equal("hub toolchain count", len(toolchains), count),
    ] + [expect_equal("hub does not name " + repo, [value for value in strings if repo in value], []) for repo in forbidden]
