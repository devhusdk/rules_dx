# Copyright 2026 devhusdk
"""Acquisition stays independent of host hashing utilities."""

import gzip
import hashlib
import json
import pathlib
import tarfile
import zipfile
from typing import Literal

import pytest

CHUNK = 65536
TAR_READ_MODES: dict[str, Literal["r:gz", "r:xz"]] = {
    "tar.gz": "r:gz",
    "tar.xz": "r:xz",
}
Attrs = dict[str, str]
ARTIFACTS = "core/quality/artifacts"
ACQUIRE_TEST = ARTIFACTS + "/acquire_test"
FIXTURE_MODULE = "workspace/MODULE.bazel.fixture"

FORBIDDEN_CALLS = ["ctx.execute", "ctx.which", "ctx.resolve_tools"]
FORBIDDEN_TOOLS = ["sha256sum", "shasum", "chmod", "python3"]

SUCCESS_REPOS = [
    "dx_acquire_raw",
    "dx_acquire_gzip_named",
    "dx_acquire_gzip_unnamed",
    "dx_acquire_tar",
    "dx_acquire_tar_xz",
    "dx_acquire_runtime",
    "dx_acquire_zip",
]

REJECT_REPOS = [
    "dx_reject_archive_digest",
    "dx_reject_broken_archive",
    "dx_reject_tampered_member",
    "dx_reject_truncated_member",
    "dx_reject_absent_member",
]


def workspace_root() -> pathlib.Path:
    """Return the runfiles root this test reads its own tree from.

    Returns
    -------
    pathlib.Path
        The workspace root.

    """
    return pathlib.Path(__file__).resolve().parents[4]


def declarations() -> list[tuple[str, Attrs]]:
    """Return the (name, attrs) declared fixture repositories, in order.

    Returns
    -------
    list[tuple[str, Attrs]]
        The fixture repositories as declared in the fixture module.

    """
    root = workspace_root()
    text = (root / ACQUIRE_TEST / FIXTURE_MODULE).read_text(encoding="utf-8")
    repos: list[tuple[str, Attrs]] = []
    name = ""
    attrs: Attrs = {}
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("name = "):
            name = stripped.split('"')[1]
            attrs = {}
        elif stripped.endswith('",') and " = " in stripped:
            key, _, value = stripped.partition(" = ")
            attrs[key] = value.strip().strip('",')
            if key == "url":
                repos.append((name, dict(attrs)))
    return repos


def sha256_of(path: pathlib.Path) -> str:
    """Return the sha256 hex digest of one file.

    Parameters
    ----------
    path : pathlib.Path
        The file to hash.

    Returns
    -------
    str
        The hex digest.

    """
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(CHUNK), b""):
            digest.update(chunk)
    return digest.hexdigest()


def fixture_path(url: str) -> pathlib.Path:
    """Return the local fixture path one fixture URL names.

    Parameters
    ----------
    url : str
        A ``{fixtures}/`` or ``file://`` fixture URL.

    Returns
    -------
    pathlib.Path
        The local file.

    """
    if url.startswith("{fixtures}/"):
        return workspace_root() / ACQUIRE_TEST / "fixtures" / url[len("{fixtures}/") :]
    assert url.startswith("file://"), f"fixture URL is not a file URL: {url}"
    return pathlib.Path(url[len("file://") :])


def test_acquisition_names_no_host_utility() -> None:
    """Check that acquisition names no host utility.

    Returns
    -------
    None

    """
    for name in ["acquire.bzl", "extension.bzl"]:
        text = (workspace_root() / ARTIFACTS / name).read_text(encoding="utf-8")
        for call in FORBIDDEN_CALLS:
            assert call not in text, f"{name} shells out through {call}"
        for tool in FORBIDDEN_TOOLS:
            assert tool not in text, f"{name} depends on host tool {tool}"


def test_fixture_covers_every_supported_archive_kind() -> None:
    """Check that fixture covers every supported archive kind.

    Returns
    -------
    None

    """
    kinds = {attrs["archive_format"] for _, attrs in declarations()}
    assert kinds == {"none", "gzip", "tar.gz", "tar.xz", "zip"}, (
        f"fixture covers {sorted(kinds)}"
    )


def test_fixture_names_the_success_and_reject_repos() -> None:
    """Check that fixture names the success and reject repos.

    Returns
    -------
    None

    """
    names = [name for name, _ in declarations()]
    assert names == SUCCESS_REPOS + REJECT_REPOS, f"fixture declares {names}"


def test_success_fixtures_match_their_declared_digests() -> None:
    """Check that success fixtures match their declared digests.

    Returns
    -------
    None

    """
    for name, attrs in declarations():
        if name not in SUCCESS_REPOS:
            continue
        asset = fixture_path(attrs["url"])
        assert asset.name == attrs["asset"], f"{name} fetches {asset.name}"
        assert sha256_of(asset) == attrs["sha256"], f"{name} archive digest drifted"
        inner = inner_bytes(name, attrs)
        digest = hashlib.sha256(inner).hexdigest()
        assert digest == attrs["executable_sha256"], f"{name} inner digest drifted"


def inner_bytes(name: str, attrs: Attrs) -> bytes:
    """Return the executable bytes one success fixture must publish.

    Parameters
    ----------
    name : str
        The fixture repository name.
    attrs : Attrs
        The fixture's declared attributes.

    Returns
    -------
    bytes
        The executable bytes inside the archive.

    Raises
    ------
    AssertionError
        If the archive kind is not supported.

    """
    asset = fixture_path(attrs["url"])
    kind = attrs["archive_format"]
    if kind == "none":
        assert asset.name == attrs["executable"], f"{name} renames its executable"
        return asset.read_bytes()
    if kind == "gzip":
        with gzip.open(asset, "rb") as handle:
            return handle.read()
    if kind in TAR_READ_MODES:
        with tarfile.open(asset, TAR_READ_MODES[kind]) as archive:
            member = archive.extractfile(attrs["executable"])
            assert member is not None, f"{name} ships no {attrs['executable']}"
            return member.read()
    if kind == "zip":
        with zipfile.ZipFile(asset) as archive:
            return archive.read(attrs["executable"])
    msg = f"{name} uses unsupported archive kind {kind}"
    raise AssertionError(msg)


def test_reject_fixtures_fail_their_declared_digests() -> None:
    """Check that reject fixtures fail their declared digests.

    Returns
    -------
    None

    """
    by_name = dict(declarations())
    asset = fixture_path(by_name["dx_reject_archive_digest"]["url"])
    assert sha256_of(asset) != by_name["dx_reject_archive_digest"]["sha256"]
    broken = fixture_path(by_name["dx_reject_broken_archive"]["url"])
    with pytest.raises(gzip.BadGzipFile), gzip.open(broken, "rb") as broken_handle:
        broken_handle.read()
    for name in ["dx_reject_tampered_member", "dx_reject_truncated_member"]:
        attrs = by_name[name]
        with gzip.open(fixture_path(attrs["url"]), "rb") as handle:
            digest = hashlib.sha256(handle.read()).hexdigest()
        assert digest != attrs["executable_sha256"], f"{name} inner bytes verify"
    attrs = by_name["dx_reject_absent_member"]
    asset = fixture_path(attrs["url"])
    with tarfile.open(asset, "r:gz") as archive:
        assert attrs["executable"] not in archive.getnames()


def test_runtime_fixture_matches_its_declared_digests() -> None:
    """Check that runtime fixture matches its declared digests.

    Returns
    -------
    None

    """
    text = (workspace_root() / ACQUIRE_TEST / FIXTURE_MODULE).read_text(
        encoding="utf-8"
    )
    line = next(
        x for x in text.splitlines() if x.strip().startswith("runtime_files = '")
    )
    entries = json.loads(line.strip()[len("runtime_files = '") : -len("',")])
    assert [x["path"] for x in entries] == ["share/taplo-copy", "share/root.cnf"]
    archive, literal = entries
    asset = fixture_path(archive["url"])
    assert sha256_of(asset) == archive["sha256"]
    with tarfile.open(asset, "r:xz") as tar:
        member = tar.extractfile(archive["member"])
        assert member is not None
        assert hashlib.sha256(member.read()).hexdigest() == archive["member_sha256"]
    assert hashlib.sha256(literal["content"].encode()).hexdigest() == literal["sha256"]
