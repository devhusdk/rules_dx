"""The updater rejects hostile archive members and extracts nothing else."""

import base64
import contextlib
import dataclasses
import hashlib
import io
import json
import pathlib
import stat
import tarfile
import tempfile
import urllib.request
import warnings
import zipfile
from collections.abc import Callable, Iterator
from typing import Literal, Self
from unittest import mock

import pytest
import update

PAYLOAD = b"#!/bin/sh\necho hi\n"
EXE_MODE = 0o755
DOC_MODE = 0o644
README_SIZE = 3
SHORT_BODY = 4
EXPECTED_ATTEMPTS = 2
UPSTREAM_TEST_SECONDS = 300
ASSET = b"asset"
ASSET_SHA256 = f"sha256:{hashlib.sha256(ASSET).hexdigest()}"
ASSET_SHA512 = f"sha512-{base64.b64encode(hashlib.sha512(ASSET).digest()).decode()}"
GITHUB_URL = "https://github.com/acme/demo/releases/download/v1.0/demo"
GITHUB_API = "https://api.github.com/repos/acme/demo/releases/tags/v1.0"
NPM_URL = "https://registry.npmjs.org/@acme/demo/-/demo-1.0.tgz"
NPM_API = "https://registry.npmjs.org/@acme/demo/1.0"
Build = Callable[[tarfile.TarFile], None]
Dirs = tuple[pathlib.Path, pathlib.Path]


def make_dirs(tmp_path: pathlib.Path) -> Dirs:
    """Create the work and outside directories.

    Parameters
    ----------
    tmp_path : pathlib.Path
        The per-test temporary directory.

    Returns
    -------
    Dirs
        The work and outside directories.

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


class TestUpdateArchive:
    """The updater rejects hostile archive members and extracts nothing else."""

    @pytest.fixture(autouse=True)
    def _isolate(self, tmp_path: pathlib.Path) -> Iterator[None]:
        """Escalate warnings and create the per-test directories.

        Yields
        ------
        None
            Control to the test.

        """
        with contextlib.ExitStack() as stack:
            self.stack = stack
            stack.enter_context(warnings.catch_warnings())
            warnings.simplefilter("error")
            self.tmp_path = tmp_path
            self.work, self.outside = make_dirs(self.tmp_path)
            yield

    def fresh_dirs(self) -> Dirs:
        """Create another empty work and outside directory pair.

        Returns
        -------
        Dirs
            The work and outside directories.

        """
        tmp = tempfile.TemporaryDirectory()
        self.stack.callback(tmp.cleanup)
        return make_dirs(pathlib.Path(tmp.name))

    def fetch(self, *results: FakeResponse | Exception) -> list[str]:
        """Script urlopen results and return the requested URLs.

        Parameters
        ----------
        *results : FakeResponse | Exception
            The scripted urlopen results, in order.

        Returns
        -------
        list[str]
            The URLs requested so far.

        """
        calls: list[str] = []
        queue = list(results)

        def urlopen(
            request: urllib.request.Request, **_options: float | None
        ) -> FakeResponse:
            calls.append(request.full_url)
            result = queue.pop(0)
            if isinstance(result, Exception):
                raise result
            return result

        self.stack.enter_context(mock.patch.object(update.time, "sleep"))
        self.stack.enter_context(
            mock.patch.object(update.urllib.request, "urlopen", urlopen)
        )
        return calls

    @pytest.mark.parametrize("kind", TAR_KINDS)
    @pytest.mark.parametrize(
        "build", tar_reject_cases().values(), ids=list(tar_reject_cases())
    )
    def test_tar_rejects(self, kind: str, build: Build) -> None:
        """Check that tar rejects.

        Parameters
        ----------
        kind : str
            The tar compression kind.
        build : Build
            Writes the hostile archive members.

        """
        work, outside = self.fresh_dirs()
        name = "a." + kind
        asset = work / name
        make_tar(asset, build, kind)
        with pytest.raises(SystemExit):
            update.tar_members(asset, work, "bin/tool", kind)
        assert list(outside.iterdir()) == []
        assert [p.name for p in work.iterdir()] == [name]

    @pytest.mark.parametrize(
        "entries", ZIP_REJECT_CASES.values(), ids=list(ZIP_REJECT_CASES)
    )
    def test_zip_rejects(self, entries: list[tuple[str, bytes, int]]) -> None:
        """Check that zip rejects.

        Parameters
        ----------
        entries : list[tuple[str, bytes, int]]
            The hostile zip entries.

        """
        work, outside = self.fresh_dirs()
        asset = work / "a.zip"
        make_zip(asset, entries)
        with pytest.raises(SystemExit):
            update.zip_members(asset, work, "bin/tool")
        assert list(outside.iterdir()) == []
        assert [p.name for p in work.iterdir()] == ["a.zip"]

    def test_tar_accepts(self) -> None:
        """Check that tar accepts.

        Returns
        -------
        None

        """
        for kind in TAR_KINDS:
            work, outside = self.fresh_dirs()
            asset = work / ("a." + kind)

            def build(tar: tarfile.TarFile) -> None:
                add_special(tar, "./bin/", tarfile.DIRTYPE)
                add_file(tar, "./bin/tool")
                add_file(tar, "README", b"doc", 0o644)

            make_tar(asset, build, kind)
            members, exe_path, digest = update.tar_members(
                asset, work, "bin/tool", kind
            )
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

    def test_zip_accepts(self) -> None:
        """Check that zip accepts.

        Returns
        -------
        None

        """
        work, outside = self.work, self.outside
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

    def test_download_writes_full_body(self) -> None:
        """Check that download writes full body.

        Returns
        -------
        None

        """
        self.fetch(fake_response(b"abcd", SHORT_BODY))
        out = self.tmp_path / "a"
        update.download("https://example.com/a", out)
        assert out.read_bytes() == b"abcd"

    def test_download_short_body_fails_the_run(self) -> None:
        """Check that download short body fails the run.

        Returns
        -------
        None

        """
        calls = self.fetch(
            *[fake_response(b"ab", SHORT_BODY) for _ in range(update.FETCH_RETRIES)]
        )
        with pytest.raises(SystemExit, match="short body"):
            update.download("https://example.com/a", self.tmp_path / "a")
        assert len(calls) == update.FETCH_RETRIES

    def test_download_retries_after_failure(self) -> None:
        """Check that download retries after failure.

        Returns
        -------
        None

        """
        calls = self.fetch(OSError("reset"), fake_response(b"abcd", SHORT_BODY))
        out = self.tmp_path / "a"
        update.download("https://example.com/a", out)
        assert out.read_bytes() == b"abcd"
        assert len(calls) == EXPECTED_ATTEMPTS

    def test_download_reports_a_failed_attempt_before_it_waits(self) -> None:
        """Check that a run killed between attempts still shows what failed.

        Returns
        -------
        None

        """
        self.fetch(OSError("reset"), fake_response(b"abcd", SHORT_BODY))
        stderr = self.stack.enter_context(contextlib.redirect_stderr(io.StringIO()))
        shown: list[str] = []
        self.stack.enter_context(
            mock.patch.object(
                update.time,
                "sleep",
                side_effect=lambda _seconds: shown.append(stderr.getvalue()),
            )
        )
        update.download("https://example.com/a", self.tmp_path / "a")
        assert shown == [
            (
                "update: attempt 1 of 3 failed for 'https://example.com/a': "
                "OSError('reset')\n"
            )
        ]
        assert stderr.getvalue() == shown[0]

    def test_download_fails_when_every_attempt_fails(self) -> None:
        """Check that download fails when every attempt fails.

        Returns
        -------
        None

        """
        calls = self.fetch(*[OSError("reset") for _ in range(update.FETCH_RETRIES)])
        with pytest.raises(SystemExit, match="download failed after"):
            update.download("https://example.com/a", self.tmp_path / "a")
        assert len(calls) == update.FETCH_RETRIES

    def test_download_gives_up_on_stalls_before_the_upstream_test_times_out(
        self,
    ) -> None:
        """Check that stalled connections leave time for every attempt.

        Returns
        -------
        None

        """
        waits: list[float] = []

        def stall(_request: urllib.request.Request, *, timeout: float) -> None:
            waits.append(timeout)
            msg = "timed out"
            raise TimeoutError(msg)

        self.stack.enter_context(
            mock.patch.object(urllib.request, "urlopen", side_effect=stall)
        )
        self.stack.enter_context(
            mock.patch.object(update.time, "sleep", side_effect=waits.append)
        )
        with pytest.raises(SystemExit, match="timed out"):
            update.download("https://example.com/a", self.tmp_path / "a")
        assert sum(waits) < UPSTREAM_TEST_SECONDS

    def test_collect_rejects_digest_not_in_published_checksums(self) -> None:
        """Check that collect rejects digest not in published checksums.

        Returns
        -------
        None

        """
        self.stack.enter_context(
            mock.patch.object(
                update,
                "download",
                lambda url, path: path.write_bytes(
                    ("0" * 64 + "  tool.tgz\n").encode()
                    if url.endswith("sums")
                    else b"asset"
                ),
            )
        )
        spec = {
            "asset": "tool.tgz",
            "url": "https://example.com/tool.tgz",
            "checksums_url": "https://example.com/sums",
        }
        with pytest.raises(SystemExit, match="does not match published"):
            update.collect("demo", spec, self.tmp_path)

    def write_lock(
        self, url: str, served: dict[str, update.Json], *argv: str
    ) -> tuple[list[str | None], list[str]]:
        """Run the updater for one tool on two platforms.

        Parameters
        ----------
        url : str
            The URL both platforms download.
        served : dict[str, update.Json]
            The JSON document each API URL answers with.
        *argv : str
            Extra command-line arguments.

        Returns
        -------
        tuple[list[str | None], list[str]]
            The ``checksum_source`` of each platform and the API URLs read.

        """
        asked: list[str] = []

        def download(asked_url: str, path: pathlib.Path) -> None:
            if asked_url == url:
                path.write_bytes(ASSET)
                return
            asked.append(asked_url)
            path.write_text(json.dumps(served[asked_url]), encoding="utf-8")

        cell = {
            "asset": url.rsplit("/", 1)[1],
            "url": url,
            "kind": "raw",
            "os": "macos",
            "cpu": "arm64",
            "executable": "demo",
        }
        tool = {
            "upstream_version": "1.0",
            "licenses": [],
            "platforms": {"a": cell, "b": cell},
        }
        with (
            mock.patch.object(update, "TOOLS", {"demo": tool}),
            mock.patch.object(update, "source_dir", return_value=self.work),
            mock.patch.object(update, "download", download),
        ):
            update.main(["--tool", "demo", *argv])
        lock = json.loads((self.work / "tools.lock.json").read_text(encoding="utf-8"))
        return [entry["checksum_source"] for entry in lock["demo"].values()], asked

    @pytest.mark.parametrize(
        ("url", "api", "served", "source"),
        [
            (
                GITHUB_URL,
                GITHUB_API,
                {"assets": [{"name": "demo", "digest": ASSET_SHA256}]},
                "GitHub release asset digest (sha256)",
            ),
            (
                GITHUB_URL,
                GITHUB_API,
                {"assets": [{"name": "demo", "digest": None}]},
                None,
            ),
            (GITHUB_URL, GITHUB_API, {"assets": [{"name": "demo"}]}, None),
            (GITHUB_URL, GITHUB_API, {"assets": []}, None),
            (
                NPM_URL,
                NPM_API,
                {"dist": {"integrity": ASSET_SHA512}},
                "npm registry integrity (sha512)",
            ),
            (NPM_URL, NPM_API, {"dist": {}}, None),
        ],
    )
    def test_the_lock_names_the_digest_a_download_was_compared_with(
        self, url: str, api: str, served: update.Json, source: str | None
    ) -> None:
        """Check that a download nothing was compared with has no source.

        Parameters
        ----------
        url : str
            The URL the tool is downloaded from.
        api : str
            The URL that publishes the digest.
        served : update.Json
            The document ``api`` answers with.
        source : str | None
            The expected ``checksum_source``.

        """
        sources, asked = self.write_lock(url, {api: served})
        assert sources == [source, source]
        assert set(asked) == {api}
        assert self.write_lock(url, {NPM_API: served}, "--verify-only")[0] == sources

    @pytest.mark.parametrize(
        ("url", "api", "listed", "unlisted"),
        [
            (
                GITHUB_URL,
                GITHUB_API,
                {"assets": [{"name": "demo", "digest": ASSET_SHA256}]},
                {"assets": [{"name": "demo", "digest": None}]},
            ),
            (NPM_URL, NPM_API, {"dist": {"integrity": ASSET_SHA512}}, {"dist": {}}),
        ],
    )
    def test_a_download_that_lost_its_checksum_is_not_locked(
        self, url: str, api: str, listed: update.Json, unlisted: update.Json
    ) -> None:
        """Check that a checksum that disappears stops the run and keeps the lock.

        Parameters
        ----------
        url : str
            The URL the tool is downloaded from.
        api : str
            The URL that publishes the digest.
        listed : update.Json
            The document with the digest.
        unlisted : update.Json
            The document without the digest.

        """
        assert self.write_lock(url, {api: unlisted})[0] == [None, None]
        compared = self.write_lock(url, {api: listed})[0]
        assert None not in compared
        before = (self.work / "tools.lock.json").read_bytes()
        with pytest.raises(SystemExit, match="no checksum is published for demo on a"):
            self.write_lock(url, {api: unlisted})
        assert (self.work / "tools.lock.json").read_bytes() == before

    @pytest.mark.parametrize(
        ("url", "api", "served"),
        [
            (
                GITHUB_URL,
                GITHUB_API,
                {"assets": [{"name": "demo", "digest": "sha256:0"}]},
            ),
            (NPM_URL, NPM_API, {"dist": {"integrity": "sha512-AA=="}}),
        ],
    )
    def test_a_download_with_another_digest_is_not_locked(
        self, url: str, api: str, served: update.Json
    ) -> None:
        """Check that a digest mismatch stops the run before the lock is written.

        Parameters
        ----------
        url : str
            The URL the tool is downloaded from.
        api : str
            The URL that publishes the digest.
        served : update.Json
            The document ``api`` answers with.

        """
        with pytest.raises(SystemExit, match="does not match"):
            self.write_lock(url, {api: served})
        assert not (self.work / "tools.lock.json").exists()

    def test_verify_only_compares_the_lock_as_data(self) -> None:
        """Check that verify only takes any layout of the lock but no other digest."""
        served: dict[str, update.Json] = {
            GITHUB_API: {"assets": [{"name": "demo", "digest": ASSET_SHA256}]}
        }
        locked = self.write_lock(GITHUB_URL, served)[0]
        lock = self.work / "tools.lock.json"
        compact = json.dumps(json.loads(lock.read_text(encoding="utf-8")))
        lock.write_text(compact, encoding="utf-8")
        assert self.write_lock(GITHUB_URL, {}, "--verify-only")[0] == locked
        digest = ASSET_SHA256.removeprefix("sha256:")
        assert digest in compact
        lock.write_text(compact.replace(digest, "0" * 64), encoding="utf-8")
        with pytest.raises(SystemExit, match="stale or upstream bytes changed"):
            self.write_lock(GITHUB_URL, {}, "--verify-only")

    def test_a_run_killed_while_it_writes_does_not_block_the_next_run(self) -> None:
        """Check that a half-written lock never takes the place of a whole one."""
        served: dict[str, update.Json] = {
            GITHUB_API: {"assets": [{"name": "demo", "digest": ASSET_SHA256}]}
        }
        locked = self.write_lock(GITHUB_URL, served)
        lock = self.work / "tools.lock.json"
        before = lock.read_text(encoding="utf-8")
        write_text = pathlib.Path.write_text

        def die(path: pathlib.Path, data: str, encoding: str) -> int:
            if path.parent != self.work:
                return write_text(path, data, encoding=encoding)
            write_text(path, data[: len(data) // 2], encoding=encoding)
            raise KeyboardInterrupt

        with (
            mock.patch.object(pathlib.Path, "write_text", die),
            pytest.raises(KeyboardInterrupt),
        ):
            self.write_lock(GITHUB_URL, served)
        assert lock.read_text(encoding="utf-8") == before
        assert self.write_lock(GITHUB_URL, served) == locked
        assert [path.name for path in self.work.iterdir()] == ["tools.lock.json"]

    @pytest.mark.parametrize(
        ("url", "sent"),
        [
            ("https://api.github.com/repos/acme/demo", "Bearer t"),
            ("https://github.com/acme/demo", None),
            ("https://api.github.com.example/", None),
        ],
    )
    def test_only_the_github_api_gets_the_token(
        self, url: str, sent: str | None
    ) -> None:
        """Check which hosts the GitHub token is sent to.

        Parameters
        ----------
        url : str
            The URL that is fetched.
        sent : str | None
            The expected ``Authorization`` header.

        """
        headers: list[str | None] = []

        def urlopen(
            request: urllib.request.Request, **_options: float | None
        ) -> FakeResponse:
            headers.append(request.get_header("Authorization"))
            return fake_response(b"", 0)

        self.stack.enter_context(
            mock.patch.object(update.urllib.request, "urlopen", urlopen)
        )
        self.stack.enter_context(mock.patch.dict("os.environ", {"GH_TOKEN": "t"}))
        update.download(url, self.tmp_path / "a")
        assert headers == [sent]

    def test_tar_skips_links_when_asked(self) -> None:
        """Check that tar skips links when asked.

        Returns
        -------
        None

        """
        work = self.work
        asset = work / "a.tar.xz"

        def build(tar: tarfile.TarFile) -> None:
            add_file(tar, "bin/tool")
            add_special(tar, "bin/chkweb", tarfile.SYMTYPE, "../../x")

        make_tar(asset, build, "tar.xz")
        members, _, _ = update.tar_members(asset, work, "bin/tool", "tar.xz", "skip")
        assert [m["name"] for m in members] == ["bin/tool"]

    def test_runtime_files_pin_archive_members_and_literals(self) -> None:
        """Check that runtime files pin archive members and literals.

        Returns
        -------
        None

        """
        tmp_path = self.tmp_path
        asset = tmp_path / "runtime-rc.tar.xz"
        make_tar(asset, lambda tar: add_file(tar, "etc/rc", b"rules"), "tar.xz")
        self.stack.enter_context(mock.patch.object(update, "check_tlpdb"))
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

    def test_runtime_files_reject_missing_member(self) -> None:
        """Check that runtime files reject missing member.

        Returns
        -------
        None

        """
        tmp_path = self.tmp_path
        make_tar(
            tmp_path / "runtime-rc.tar.xz", lambda tar: add_file(tar, "x"), "tar.xz"
        )
        self.stack.enter_context(mock.patch.object(update, "check_tlpdb"))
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

    def test_check_tlpdb_rejects_a_different_sha512(self) -> None:
        """Check that check tlpdb rejects a different sha512.

        Returns
        -------
        None

        """
        tmp_path = self.tmp_path
        path = tmp_path / "a.tar.xz"
        path.write_bytes(b"asset")
        with (
            mock.patch.object(update, "tlpdb_checksum", return_value="0" * 128),
            pytest.raises(SystemExit, match=r"does not match texlive\.tlpdb"),
        ):
            update.check_tlpdb("a.tar.xz", "pkg", path, tmp_path)
        good = hashlib.sha512(b"asset").hexdigest()
        with mock.patch.object(update, "tlpdb_checksum", return_value=good):
            update.check_tlpdb("a.tar.xz", "pkg", path, tmp_path)

    def test_starlark_escapes_newlines(self) -> None:
        """Check that starlark escapes newlines.

        Returns
        -------
        None

        """
        assert update.starlark("a\nb") == '"a\\nb"'
