"""Unit tests for the ghcr.io download helpers."""

load("//core:ghcr.bzl", "fetch_cell", "ghcr_headers")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

visibility("private")

def _fake_rctx(token_json):
    calls = []
    files = {}

    def download(url, output):
        calls.append(["download", url, output])
        files[output] = token_json

    def read(p):
        return files[p]

    def delete(p):
        calls.append(["delete", p])
        files.pop(p, None)

    return struct(name = "fake", calls = calls, download = download, read = read, delete = delete)

def _headers_checks():
    rctx = _fake_rctx('{"token": "t0k"}')
    headers = ghcr_headers(rctx, "repository:homebrew/core/swift-format:pull")
    return [
        expect_equal("token goes into a bearer header", headers, {"Authorization": ["Bearer t0k"]}),
        expect_equal("token file is fetched anonymously and removed", rctx.calls, [
            ["download", "https://ghcr.io/token?service=ghcr.io&scope=repository:homebrew/core/swift-format:pull", "_ghcr_token.json"],
            ["delete", "_ghcr_token.json"],
        ]),
    ]

_SCOPE = "repository:homebrew/core/patchelf:pull"

def _fetch(scope, anonymous_works):
    extracts = []

    def download(url, output):
        pass

    def read(p):
        return '{"token": "t0k"}'

    def delete(p):
        pass

    def download_and_extract(url, output, sha256, integrity, canonical_id, stripPrefix, type, headers, auth, allow_fail):
        extracts.append([url, output, stripPrefix, type, headers, allow_fail])
        return struct(success = bool(headers) or anonymous_works)

    pin = {"sha256": "abc", "strip_prefix": "patchelf/1", "type": "tar.gz", "urls": ["https://ghcr.test/blob"]}
    fetch_cell(
        struct(name = "fake", delete = delete, download = download, download_and_extract = download_and_extract, read = read),
        pin | ({"ghcr_scope": scope} if scope else {}),
        output = "_tool",
    )
    return extracts

def _fetch_checks():
    def extract(headers, allow_fail):
        return [["https://ghcr.test/blob"], "_tool", "patchelf/1", "tar.gz", headers, allow_fail]

    token = {"Authorization": ["Bearer t0k"]}
    return [
        expect_equal("a pin without a scope is fetched once and must succeed", _fetch("", False), [extract({}, False)]),
        expect_equal("an anonymous download that works needs no token", _fetch(_SCOPE, True), [extract({}, True)]),
        expect_equal("a refused anonymous download is repeated with a token", _fetch(_SCOPE, False), [extract({}, True), extract(token, False)]),
    ]

def ghcr_unit_tests(name, size):
    starlark_test(
        name = name,
        size = size,
        mode = "unit",
        checks = _headers_checks() + _fetch_checks(),
    )
