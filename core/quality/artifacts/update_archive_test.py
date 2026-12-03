# Copyright 2026 devhusdk
"""The updater rejects hostile archive members and extracts nothing else."""

import dataclasses
import hashlib
import io
import pathlib
import stat
import tarfile
import urllib.request
import zipfile
from collections.abc import Callable
from typing import Literal, Self

import pytest
import update

pytestmark = pytest.mark.filterwarnings("error")

PAYLOAD = b"#!/bin/sh\necho hi\n"
EXE_MODE = 0o755
DOC_MODE = 0o644
README_SIZE = 3
SHORT_BODY = 4
EXPECTED_ATTEMPTS = 2
Build = Callable[[tarfile.TarFile], None]
Dirs = tuple[pathlib.Path, pathlib.Path]


@pytest.fixture
def dirs(tmp_path: pathlib.Path) -> Dirs:
    """Provide dirs.

    Parameters
    ----------
    tmp_path : pathlib.Path
        The per-test temporary directory.

    Returns
    -------
    Dirs
        The result.

    """
    work = tmp_path / "work"
    outside = tmp_path / "outside"
    work.mkdir()
    outside.mkdir()
    return work, outside


def add_file(
    tar: tarfile.TarFile, name: str, data: bytes = PAYLOAD, mode: int = EXE_MODE
) -> None:
    """Provide add file.

    Parameters
    ----------
    tar : tarfile.TarFile
        The archive being built.
    name : str
        The member name.
    data : bytes, default=PAYLOAD
        The member bytes.
    mode : int, default=EXE_MODE
        The member mode.

    Returns
    -------
    None

    """
    info = tarfile.TarInfo(name)
    info.size = len(data)
    info.mode = mode
    tar.addfile(info, io.BytesIO(data))


def add_special(
    tar: tarfile.TarFile, name: str, kind: bytes, linkname: str = ""
) -> None:
    """Provide add special.

    Parameters
    ----------
    tar : tarfile.TarFile
        The archive being built.
    name : str
        The member name.
    kind : bytes
        The archive kind.
    linkname : str, default=''
        The link target.

    Returns
    -------
    None

    """
    info = tarfile.TarInfo(name)
    info.type = kind
    info.linkname = linkname
    info.mode = 0o777
    tar.addfile(info)


TAR_KINDS = ["tar.gz", "tar.xz"]


def make_tar(path: pathlib.Path, build: Build, kind: str = "tar.gz") -> None:
    """Provide make tar.

    Parameters
    ----------
    path : pathlib.Path
        The file to write.
    build : Build
        Callback that fills the archive.
    kind : str, default='tar.gz'
        The archive kind.

    Returns
    -------
    None

    """
    mode: Literal["w:gz", "w:xz"] = "w:gz" if kind == "tar.gz" else "w:xz"
    with tarfile.open(path, mode) as tar:
        build(tar)


def make_zip(path: pathlib.Path, entries: list[tuple[str, bytes, int]]) -> None:
    """Provide make zip.

    Parameters
    ----------
    path : pathlib.Path
        The file to write.
    entries : list[tuple[str, bytes, int]]
        The (name, data, attribute) members.

    Returns
    -------
    None

    """
    with zipfile.ZipFile(path, "w") as archive:
        for name, data, attr in entries:
            info = zipfile.ZipInfo(name)
            info.create_system = 3
            info.external_attr = attr << 16
            archive.writestr(info, data)


def tar_reject_cases() -> dict[str, Build]:
    """Provide tar reject cases.

    Returns
    -------
    dict[str, Build]
        The result.

    """

    def traversal(tar: tarfile.TarFile) -> None:
        add_file(tar, "../escape")
        add_file(tar, "bin/tool")

    def absolute(tar: tarfile.TarFile) -> None:
        add_file(tar, "/abs")
        add_file(tar, "bin/tool")

    def symlink_then_file(tar: tarfile.TarFile) -> None:
        add_special(tar, "link", tarfile.SYMTYPE, "../outside")
        add_file(tar, "link/file")
        add_file(tar, "bin/tool")

    def hardlink(tar: tarfile.TarFile) -> None:
        add_file(tar, "bin/tool")
        add_special(tar, "hard", tarfile.LNKTYPE, "bin/tool")

    def fifo(tar: tarfile.TarFile) -> None:
        add_file(tar, "bin/tool")
        add_special(tar, "pipe", tarfile.FIFOTYPE)

    def chardev(tar: tarfile.TarFile) -> None:
        add_file(tar, "bin/tool")
        add_special(tar, "dev", tarfile.CHRTYPE)

    def duplicate(tar: tarfile.TarFile) -> None:
        add_file(tar, "bin/tool")
        add_file(tar, "bin/tool", b"other")

    def missing(tar: tarfile.TarFile) -> None:
        add_file(tar, "bin/other")

    def directory(tar: tarfile.TarFile) -> None:
        add_special(tar, "bin/tool", tarfile.DIRTYPE)

    return {
        "traversal": traversal,
        "absolute": absolute,
        "symlink_then_file": symlink_then_file,
        "hardlink": hardlink,
        "fifo": fifo,
        "chardev": chardev,
        "duplicate": duplicate,
        "missing": missing,
        "directory": directory,
    }


ZIP_REJECT_CASES = {
    "traversal": [("../escape", b"x", 0o644), ("bin/tool", PAYLOAD, 0o755)],
    "absolute": [("/abs", b"x", 0o644), ("bin/tool", PAYLOAD, 0o755)],
    "drive": [("C:\\x", b"x", 0o644), ("bin/tool", PAYLOAD, 0o755)],
    "backslash": [("a\\..\\b", b"x", 0o644), ("bin/tool", PAYLOAD, 0o755)],
    "symlink": [
        ("link", b"../outside", stat.S_IFLNK | 0o777),
        ("bin/tool", PAYLOAD, 0o755),
    ],
    "missing": [("bin/other", PAYLOAD, 0o755)],
}


@pytest.mark.parametrize("kind", TAR_KINDS)
@pytest.mark.parametrize("case", sorted(tar_reject_cases()))
def test_tar_rejects(dirs: Dirs, case: str, kind: str) -> None:
    """Check that tar rejects.

    Parameters
    ----------
    dirs : Dirs
        The work and outside directories.
    case : str
        The scenario name.
    kind : str
        The archive kind.

    Returns
    -------
    None

    """
    work, outside = dirs
    name = "a." + kind
    asset = work / name
    make_tar(asset, tar_reject_cases()[case], kind)
    with pytest.raises(SystemExit):
        update.tar_members(asset, work, "bin/tool", kind)
    assert list(outside.iterdir()) == []
    assert [p.name for p in work.iterdir()] == [name]


@pytest.mark.parametrize("case", sorted(ZIP_REJECT_CASES))
def test_zip_rejects(dirs: Dirs, case: str) -> None:
    """Check that zip rejects.

    Parameters
    ----------
    dirs : Dirs
        The work and outside directories.
    case : str
        The scenario name.

    Returns
    -------
    None

    """
    work, outside = dirs
    asset = work / "a.zip"
    make_zip(asset, ZIP_REJECT_CASES[case])
    with pytest.raises(SystemExit):
        update.zip_members(asset, work, "bin/tool")
    assert list(outside.iterdir()) == []
    assert [p.name for p in work.iterdir()] == ["a.zip"]


@pytest.mark.parametrize("kind", TAR_KINDS)
def test_tar_accepts(dirs: Dirs, kind: str) -> None:
    """Check that tar accepts.

    Parameters
    ----------
    dirs : Dirs
        The work and outside directories.
    kind : str
        The archive kind.

    Returns
    -------
    None

    """
    work, outside = dirs
    name = "a." + kind
    asset = work / name

    def build(tar: tarfile.TarFile) -> None:
        add_special(tar, "./bin/", tarfile.DIRTYPE)
        add_file(tar, "./bin/tool")
        add_file(tar, "README", b"doc", 0o644)

    make_tar(asset, build, kind)
    members, exe_path, digest = update.tar_members(asset, work, "bin/tool", kind)
    assert members == [
        {"name": "./bin", "size": 0, "mode": "0o777", "is_executable": False},
        {
            "name": "./bin/tool",
            "size": len(PAYLOAD),
            "mode": "0o755",
            "is_executable": True,
        },
        {
            "name": "README",
            "size": README_SIZE,
            "mode": "0o644",
            "is_executable": False,
        },
    ]
    assert exe_path.read_bytes() == PAYLOAD
    assert digest == hashlib.sha256(PAYLOAD).hexdigest()
    assert not (work / "README").exists()
    assert list(outside.iterdir()) == []


def test_zip_accepts(dirs: Dirs) -> None:
    """Check that zip accepts.

    Parameters
    ----------
    dirs : Dirs
        The work and outside directories.

    Returns
    -------
    None

    """
    work, outside = dirs
    asset = work / "a.zip"
    make_zip(
        asset,
        [
            ("bin/", b"", stat.S_IFDIR | 0o755),
            ("bin/tool", PAYLOAD, 0o755),
            ("README", b"doc", 0o644),
        ],
    )
    members, exe_path, digest = update.zip_members(asset, work, "bin/tool")
    assert members == [
        {"name": "bin/", "size": 0, "mode": "0o755", "is_executable": False},
        {
            "name": "bin/tool",
            "size": len(PAYLOAD),
            "mode": "0o755",
            "is_executable": True,
        },
        {
            "name": "README",
            "size": README_SIZE,
            "mode": "0o644",
            "is_executable": False,
        },
    ]
    assert exe_path.read_bytes() == PAYLOAD
    assert digest == hashlib.sha256(PAYLOAD).hexdigest()
    assert not (work / "README").exists()
    assert list(outside.iterdir()) == []


@dataclasses.dataclass
class FakeResponse:
    """Canned urlopen response.

    Attributes
    ----------
    body : io.BytesIO
        The response body.
    headers : dict[str, str]
        The response headers.

    """

    body: io.BytesIO
    headers: dict[str, str]

    def __enter__(self) -> Self:
        """Enter the response context.

        Returns
        -------
        Self
            The result.

        """
        return self

    def __exit__(self, *exc: object) -> bool:
        """Leave the response context.

        Parameters
        ----------
        *exc : object
            The exception details.

        Returns
        -------
        bool
            Whether the exception is suppressed.

        """
        return False

    def read(self, size: int) -> bytes:
        """Read from the canned body.

        Parameters
        ----------
        size : int
            The number of bytes to read.

        Returns
        -------
        bytes
            The bytes.

        """
        return self.body.read(size)


def fake_response(body: bytes, length: int | None = None) -> FakeResponse:
    """Build a canned response.

    Parameters
    ----------
    body : bytes
        The response body.
    length : int | None, default=None
        The advertised Content-Length.

    Returns
    -------
    FakeResponse
        The response.

    """
    headers = {} if length is None else {"Content-Length": str(length)}
    return FakeResponse(io.BytesIO(body), headers)


@pytest.fixture
def fetch(
    monkeypatch: pytest.MonkeyPatch,
) -> Callable[..., list[str]]:
    """Provide fetch.

    Parameters
    ----------
    monkeypatch : pytest.MonkeyPatch
        The pytest attribute patcher.

    Returns
    -------
    Callable[..., list[str]]
        The result.

    """
    calls: list[str] = []
    monkeypatch.setattr(update.time, "sleep", lambda _seconds: None)

    def install(*results: FakeResponse | Exception) -> list[str]:
        queue = list(results)

        def urlopen(
            request: urllib.request.Request, timeout: float | None = None
        ) -> FakeResponse:
            calls.append(request.full_url)
            result = queue.pop(0)
            if isinstance(result, Exception):
                raise result
            return result

        monkeypatch.setattr(update.urllib.request, "urlopen", urlopen)
        return calls

    return install


def test_download_writes_full_body(
    tmp_path: pathlib.Path, fetch: Callable[..., list[str]]
) -> None:
    """Check that download writes full body.

    Parameters
    ----------
    tmp_path : pathlib.Path
        The per-test temporary directory.
    fetch : Callable[..., list[str]]
        Installer for scripted urlopen results.

    Returns
    -------
    None

    """
    fetch(fake_response(b"abcd", SHORT_BODY))
    out = tmp_path / "a"
    update.download("https://example.com/a", out)
    assert out.read_bytes() == b"abcd"


def test_download_short_body_fails_the_run(
    tmp_path: pathlib.Path, fetch: Callable[..., list[str]]
) -> None:
    """Check that download short body fails the run.

    Parameters
    ----------
    tmp_path : pathlib.Path
        The per-test temporary directory.
    fetch : Callable[..., list[str]]
        Installer for scripted urlopen results.

    Returns
    -------
    None

    """
    calls = fetch(
        *[fake_response(b"ab", SHORT_BODY) for _ in range(update.FETCH_RETRIES)]
    )
    with pytest.raises(SystemExit, match="short body"):
        update.download("https://example.com/a", tmp_path / "a")
    assert len(calls) == update.FETCH_RETRIES


def test_download_retries_after_failure(
    tmp_path: pathlib.Path, fetch: Callable[..., list[str]]
) -> None:
    """Check that download retries after failure.

    Parameters
    ----------
    tmp_path : pathlib.Path
        The per-test temporary directory.
    fetch : Callable[..., list[str]]
        Installer for scripted urlopen results.

    Returns
    -------
    None

    """
    calls = fetch(OSError("reset"), fake_response(b"abcd", SHORT_BODY))
    out = tmp_path / "a"
    update.download("https://example.com/a", out)
    assert out.read_bytes() == b"abcd"
    assert len(calls) == EXPECTED_ATTEMPTS


def test_download_fails_when_every_attempt_fails(
    tmp_path: pathlib.Path, fetch: Callable[..., list[str]]
) -> None:
    """Check that download fails when every attempt fails.

    Parameters
    ----------
    tmp_path : pathlib.Path
        The per-test temporary directory.
    fetch : Callable[..., list[str]]
        Installer for scripted urlopen results.

    Returns
    -------
    None

    """
    calls = fetch(*[OSError("reset") for _ in range(update.FETCH_RETRIES)])
    with pytest.raises(SystemExit, match="download failed after"):
        update.download("https://example.com/a", tmp_path / "a")
    assert len(calls) == update.FETCH_RETRIES


def test_collect_rejects_digest_not_in_published_checksums(
    tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Check that collect rejects digest not in published checksums.

    Parameters
    ----------
    tmp_path : pathlib.Path
        The per-test temporary directory.
    monkeypatch : pytest.MonkeyPatch
        The pytest attribute patcher.

    Returns
    -------
    None

    """
    monkeypatch.setattr(
        update,
        "download",
        lambda url, path: path.write_bytes(
            ("0" * 64 + "  tool.tgz\n").encode() if url.endswith("sums") else b"asset"
        ),
    )
    spec = {
        "asset": "tool.tgz",
        "url": "https://example.com/tool.tgz",
        "checksums_url": "https://example.com/sums",
    }
    with pytest.raises(SystemExit, match="does not match published"):
        update.collect("demo", spec, tmp_path)


def test_tar_skips_links_when_asked(dirs: Dirs) -> None:
    """Check that tar skips links when asked.

    Parameters
    ----------
    dirs : Dirs
        The work and outside directories.

    Returns
    -------
    None

    """
    work, _ = dirs
    asset = work / "a.tar.xz"

    def build(tar: tarfile.TarFile) -> None:
        add_file(tar, "bin/tool")
        add_special(tar, "bin/chkweb", tarfile.SYMTYPE, "../../x")

    make_tar(asset, build, "tar.xz")
    members, _, _ = update.tar_members(asset, work, "bin/tool", "tar.xz", "skip")
    assert [m["name"] for m in members] == ["bin/tool"]


def test_runtime_files_pin_archive_members_and_literals(
    tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Check that runtime files pin archive members and literals.

    Parameters
    ----------
    tmp_path : pathlib.Path
        The per-test temporary directory.
    monkeypatch : pytest.MonkeyPatch
        The pytest attribute patcher.

    Returns
    -------
    None

    """
    asset = tmp_path / "runtime-rc.tar.xz"
    make_tar(asset, lambda tar: add_file(tar, "etc/rc", b"rules"), "tar.xz")
    monkeypatch.setattr(update, "check_tlpdb", lambda *args: None)
    spec = {
        "runtime": [
            {
                "path": "etc/rc",
                "asset": "rc.tar.xz",
                "url": "https://example.com/rc.tar.xz",
                "tlpdb": "rc",
                "kind": "tar.xz",
                "member": "etc/rc",
            },
            {"path": "etc/cnf", "content": "a = b\n"},
        ]
    }
    files = update.runtime_files(spec, tmp_path)
    assert files[0]["member_sha256"] == hashlib.sha256(b"rules").hexdigest()
    assert files[0]["sha256"] == hashlib.sha256(asset.read_bytes()).hexdigest()
    assert files[1] == {
        "path": "etc/cnf",
        "content": "a = b\n",
        "sha256": hashlib.sha256(b"a = b\n").hexdigest(),
    }


def test_runtime_files_reject_missing_member(
    tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Check that runtime files reject missing member.

    Parameters
    ----------
    tmp_path : pathlib.Path
        The per-test temporary directory.
    monkeypatch : pytest.MonkeyPatch
        The pytest attribute patcher.

    Returns
    -------
    None

    """
    make_tar(tmp_path / "runtime-rc.tar.xz", lambda tar: add_file(tar, "x"), "tar.xz")
    monkeypatch.setattr(update, "check_tlpdb", lambda *args: None)
    spec = {
        "runtime": [
            {
                "path": "p",
                "asset": "rc.tar.xz",
                "url": "u",
                "tlpdb": "rc",
                "kind": "tar.xz",
                "member": "etc/rc",
            }
        ]
    }
    with pytest.raises(SystemExit, match="missing"):
        update.runtime_files(spec, tmp_path)


def test_check_tlpdb_rejects_a_different_sha512(
    tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Check that check tlpdb rejects a different sha512.

    Parameters
    ----------
    tmp_path : pathlib.Path
        The per-test temporary directory.
    monkeypatch : pytest.MonkeyPatch
        The pytest attribute patcher.

    Returns
    -------
    None

    """
    path = tmp_path / "a.tar.xz"
    path.write_bytes(b"asset")
    monkeypatch.setattr(update, "tlpdb_checksum", lambda package, workdir: "0" * 128)
    with pytest.raises(SystemExit, match=r"does not match texlive\.tlpdb"):
        update.check_tlpdb("a.tar.xz", "pkg", path, tmp_path)
    good = hashlib.sha512(b"asset").hexdigest()
    monkeypatch.setattr(update, "tlpdb_checksum", lambda package, workdir: good)
    update.check_tlpdb("a.tar.xz", "pkg", path, tmp_path)


def test_starlark_escapes_newlines() -> None:
    """Check that starlark escapes newlines.

    Returns
    -------
    None

    """
    assert update.starlark("a\nb") == '"a\\nb"'
