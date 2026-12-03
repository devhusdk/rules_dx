# Copyright 2026 devhusdk
"""Unit tests for the hadolint/ShellCheck pin guard in update.py (no network)."""

import json
import os
import pathlib
import struct
import sys
import tempfile
import unittest
from typing import override
from unittest import mock

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

import pytest
import update

PLATFORM_COUNT = 5
RELEASE_URL = "https://github.com/devhusdk/rules_dx/releases/download/v1.0.0/dx-tool-sha256sums.txt"
PYPI_URL = "https://files.example/a.whl"
PYPI_SPEC = {"url": PYPI_URL, "pypi": {"filename": "a.whl"}}
EXE_MODE = 0o755

CABAL = """
library
  build-depends:
      Cabal
    , ShellCheck >=0.11.0 && <0.12
    , aeson
"""


class HadolintShellcheckGuardTest(unittest.TestCase):
    """Cover hadolint shellcheck guard."""

    def test_pinned_shellcheck_inside_the_cabal_range_passes(self) -> None:
        """Check that pinned shellcheck inside the cabal range passes.

        Returns
        -------
        None

        """
        assert update.hadolint_shellcheck_error(CABAL, "2.15.1", "0.11.0") is None

    def test_shellcheck_outside_the_cabal_range_names_both_versions(self) -> None:
        """Check that shellcheck outside the cabal range names both versions.

        Returns
        -------
        None

        """
        error = update.hadolint_shellcheck_error(CABAL, "2.15.1", "0.12.0")
        assert error is not None
        assert "2.15.1" in error
        assert "0.12.0" in error
        assert ">=0.11.0 && <0.12" in error
        assert "not the ShellCheck version linked" in error
        assert update.hadolint_shellcheck_error(CABAL, "2.15.1", "0.10.0") is not None

    def test_missing_range_fails_closed(self) -> None:
        """Check that missing range fails closed.

        Returns
        -------
        None

        """
        error = update.hadolint_shellcheck_error("ShellCheck\n", "2.15.1", "0.11.0")
        assert error is not None
        assert "no `ShellCheck" in error

    def test_live_pins_agree_with_the_canned_cabal(self) -> None:
        """Check that live pins agree with the canned cabal.

        Returns
        -------
        None

        """
        assert (
            update.hadolint_shellcheck_error(
                CABAL,
                update.TOOLS["hadolint"]["upstream_version"],
                update.TOOLS["shellcheck"]["upstream_version"],
            )
            is None
        )


class KubeconformPinTest(unittest.TestCase):
    """Cover kubeconform pin."""

    def test_every_platform_uses_the_upstream_checksums_file(self) -> None:
        """Check that every platform uses the upstream checksums file.

        Returns
        -------
        None

        """
        spec = update.TOOLS["kubeconform"]
        version = spec["upstream_version"]
        assert sorted(spec["platforms"]) == [
            "linux_arm64",
            "linux_x86_64",
            "macos_arm64",
            "windows_arm64",
            "windows_x86_64",
        ]
        for platform in spec["platforms"].values():
            assert platform["checksums_url"].endswith(f"/v{version}/CHECKSUMS")
            assert f"/v{version}/" in platform["url"]


class ChecksumsFilePinTest(unittest.TestCase):
    """Cover checksums file pin."""

    def _check(self, tool: str, checksums_path: str) -> None:
        spec = update.TOOLS[tool]
        assert len(spec["platforms"]) == PLATFORM_COUNT
        for platform in spec["platforms"].values():
            assert platform["checksums_url"].endswith(checksums_path)
            assert "/v{}/".format(spec["upstream_version"]) in platform["url"]

    def test_yamlfmt(self) -> None:
        """Check that yamlfmt.

        Returns
        -------
        None

        """
        self._check("yamlfmt", "/v0.21.0/checksums.txt")

    def test_jsonnetfmt(self) -> None:
        """Check that jsonnetfmt.

        Returns
        -------
        None

        """
        self._check("jsonnetfmt", "/v0.22.0/checksums.txt")

    def test_jsonnet_lint(self) -> None:
        """Check that jsonnet lint.

        Returns
        -------
        None

        """
        self._check("jsonnet_lint", "/v0.22.0/checksums.txt")


class ReleaseBuildPinTest(unittest.TestCase):
    """Cover release build pin."""

    def test_other_origins_are_not_checked(self) -> None:
        """Check that other origins are not checked.

        Returns
        -------
        None

        """
        assert update.release_build_error({"asset": "a"}) is None

    def test_manifest_url_is_accepted(self) -> None:
        """Check that manifest url is accepted.

        Returns
        -------
        None

        """
        spec = {"asset": "a", "origin": "rules_dx", "checksums_url": RELEASE_URL}
        assert update.release_build_error(spec) is None

    def test_missing_manifest_url_is_rejected(self) -> None:
        """Check that missing manifest url is rejected.

        Returns
        -------
        None

        """
        spec = {"asset": "a", "origin": "rules_dx"}
        error = update.release_build_error(spec)
        assert error is not None
        assert "dx-tool-sha256sums.txt" in error

    def test_foreign_manifest_url_is_rejected(self) -> None:
        """Check that foreign manifest url is rejected.

        Returns
        -------
        None

        """
        spec = {
            "asset": "a",
            "origin": "rules_dx",
            "checksums_url": "https://example.com/checksums.txt",
        }
        assert update.release_build_error(spec) is not None


class HelmPinTest(unittest.TestCase):
    """Cover helm pin."""

    def test_every_platform_uses_the_per_asset_checksum_file(self) -> None:
        """Check that every platform uses the per asset checksum file.

        Returns
        -------
        None

        """
        spec = update.TOOLS["helm"]
        assert sorted(spec["platforms"]) == [
            "linux_arm64",
            "linux_x86_64",
            "macos_arm64",
            "windows_arm64",
            "windows_x86_64",
        ]
        for platform in spec["platforms"].values():
            assert platform["checksums_url"] == platform["url"] + ".sha256sum"
            assert "/helm-v{}-".format(spec["upstream_version"]) in platform["url"]


class PublishedDigestsTest(unittest.TestCase):
    """Cover published digests."""

    def test_sha256sum_lines_name_their_assets(self) -> None:
        """Check that sha256sum lines name their assets.

        Returns
        -------
        None

        """
        published = update.published_digests(
            "aa  a.tar.gz\nbb *dir/b.zip\n", "a.tar.gz"
        )
        assert published == {"a.tar.gz": "aa", "b.zip": "bb"}

    def test_bsd_lines_name_their_assets(self) -> None:
        """Check that bsd lines name their assets.

        Returns
        -------
        None

        """
        published = update.published_digests("SHA256 (a.tar.gz) = aa\n", "b.zip")
        assert published == {"a.tar.gz": "aa"}

    def test_a_lone_digest_belongs_to_the_asset(self) -> None:
        """Check that a lone digest belongs to the asset.

        Returns
        -------
        None

        """
        assert update.published_digests("AA\n", "a.tar.gz") == {"a.tar.gz": "aa"}


class CargoDenyPinTest(unittest.TestCase):
    """Cover cargo deny pin."""

    def test_every_platform_uses_the_per_asset_digest_file(self) -> None:
        """Check that every platform uses the per asset digest file.

        Returns
        -------
        None

        """
        spec = update.TOOLS["cargo_deny"]
        assert sorted(spec["platforms"]) == [
            "linux_arm64",
            "linux_x86_64",
            "macos_arm64",
            "windows_x86_64",
        ]
        for platform in spec["platforms"].values():
            assert platform["checksums_url"] == platform["url"] + ".sha256"


TRIVY_CHECKSUMS = (
    "bc0fc726e017b8927a62b2d3531d7a84ee01769daf5c99ed866dced54089fdbf"
    "  trivy_0.76.2_Linux-64bit.tar.gz\n"
    "ab9d51f86e6a5fb936f605faff6b593ac51bc378fff4d3e8b9d58358b9c367c3"
    "  trivy_0.76.2_Linux-ARM64.tar.gz\n"
    "e08bb9ea449ecf66c6bfb03cbb8697c503ff33d35fc585c9747e3eaeb7ed4c7b"
    "  trivy_0.76.2_macOS-64bit.tar.gz\n"
    "ae7ea358326960406b703c77b2ac490190797d80b306b5b50c2a27221da0a5b8"
    "  trivy_0.76.2_macOS-ARM64.tar.gz\n"
    "691f737a7e5566a673c3a74dab9160552ec32101e953b659e5c77443d16dddb6"
    "  trivy_0.76.2_windows-64bit.zip\n"
)


def _pinned_artifacts(path: pathlib.Path) -> update.Spec:
    with path.open(encoding="utf-8") as handle:
        return json.load(handle)["trivy"]


class TrivyPinTest(unittest.TestCase):
    """Cover trivy pin."""

    def test_every_platform_uses_the_upstream_checksums_file(self) -> None:
        """Check that every platform uses the upstream checksums file.

        Returns
        -------
        None

        """
        spec = update.TOOLS["trivy"]
        assert sorted(spec["platforms"]) == [
            "linux_arm64",
            "linux_x86_64",
            "macos_arm64",
            "macos_x86_64",
            "windows_x86_64",
        ]
        version = spec["upstream_version"]
        checksums_url = f"https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_checksums.txt"
        for platform in spec["platforms"].values():
            assert platform["checksums_url"] == checksums_url
            assert f"/v{version}/" in platform["url"]

    def test_pinned_sha256_matches_the_release_checksum_file(self) -> None:
        """Check that pinned sha256 matches the release checksum file.

        Returns
        -------
        None

        """
        spec = update.TOOLS["trivy"]
        published = {
            name: digest
            for digest, name in (line.split() for line in TRIVY_CHECKSUMS.splitlines())
        }
        pinned = _pinned_artifacts(
            pathlib.Path(__file__).resolve().parent / "lock.json"
        )
        assert sorted(pinned) == sorted(spec["platforms"])
        for platform, artifact in pinned.items():
            asset = spec["platforms"][platform]["asset"]
            assert artifact["url"] == spec["platforms"][platform]["url"]
            assert artifact["sha256"] == published[asset], asset


def _pe(machine: int, path: pathlib.Path) -> None:
    header = bytearray(0x40)
    header[:2] = b"MZ"
    header[0x3C:0x40] = (0x80).to_bytes(4, "little")
    data = bytes(header) + bytes(0x40) + b"PE\0\0" + machine.to_bytes(2, "little")
    path.write_bytes(data)


class PeMachineTest(unittest.TestCase):
    """Cover pe machine."""

    def _check(self, machine: int, cpu: str) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "tool.exe"
            _pe(machine, path)
            update.check_pe_machine("tool.exe", {"cpu": cpu}, path)

    def test_arm64_is_accepted_in_the_arm64_slot(self) -> None:
        """Check that arm64 is accepted in the arm64 slot.

        Returns
        -------
        None

        """
        self._check(0xAA64, "arm64")

    def test_x64_is_accepted_in_the_x86_64_slot(self) -> None:
        """Check that x64 is accepted in the x86 64 slot.

        Returns
        -------
        None

        """
        self._check(0x8664, "x86_64")

    def test_x64_in_the_arm64_slot_is_rejected(self) -> None:
        """Check that x64 in the arm64 slot is rejected.

        Returns
        -------
        None

        """
        with pytest.raises(SystemExit) as raised:
            self._check(0x8664, "arm64")
        assert "0x8664" in str(raised.value)

    def test_armnt_is_rejected(self) -> None:
        """Check that armnt is rejected.

        Returns
        -------
        None

        """
        with pytest.raises(SystemExit):
            self._check(0x01C4, "arm64")

    def test_non_pe_is_rejected(self) -> None:
        """Check that non pe is rejected.

        Returns
        -------
        None

        """
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp) / "tool.exe"
            path.write_bytes(b"\x7fELF" + bytes(100))
            with pytest.raises(SystemExit):
                update.check_pe_machine("tool.exe", {"cpu": "x86_64"}, path)


class PypiDigestTest(unittest.TestCase):
    """Cover pypi digest."""

    def _meta(self, url: str = PYPI_URL, sha: str = "abc") -> update.Spec:
        return {"urls": [{"filename": "a.whl", "url": url, "digests": {"sha256": sha}}]}

    def test_match(self) -> None:
        """Check that match.

        Returns
        -------
        None

        """
        assert update.pypi_digest_error(self._meta(), PYPI_SPEC, "abc") is None

    def test_digest_mismatch(self) -> None:
        """Check that digest mismatch.

        Returns
        -------
        None

        """
        error = update.pypi_digest_error(self._meta(), PYPI_SPEC, "def")
        assert error is not None
        assert "does not match PyPI" in error

    def test_url_mismatch(self) -> None:
        """Check that url mismatch.

        Returns
        -------
        None

        """
        error = update.pypi_digest_error(
            self._meta(url="https://evil.example/a.whl"), PYPI_SPEC, "abc"
        )
        assert error is not None
        assert "url" in error

    def test_missing_file(self) -> None:
        """Check that missing file.

        Returns
        -------
        None

        """
        error = update.pypi_digest_error({"urls": []}, PYPI_SPEC, "abc")
        assert error is not None
        assert "not published" in error


class ArgsTest(unittest.TestCase):
    """Cover args."""

    def test_parse(self) -> None:
        """Check that parse.

        Returns
        -------
        None

        """
        assert update.parse_args([]) == (None, False)
        assert update.parse_args(["--tool", "ruff"]) == ("ruff", False)
        assert update.parse_args(["--verify-only", "--tool", "ruff"]) == ("ruff", True)

    def test_bad(self) -> None:
        """Check that bad.

        Returns
        -------
        None

        """
        with pytest.raises(SystemExit):
            update.parse_args(["--tool"])
        with pytest.raises(SystemExit):
            update.parse_args(["--tool", "nope"])


class RequireToolTest(unittest.TestCase):
    """Cover require tool."""

    @override
    def setUp(self) -> None:
        """Provide setUp.

        Returns
        -------
        None

        """
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        env = mock.patch.dict(os.environ, {"PATH": self.tmp.name, "PATHEXT": ".EXE"})
        env.start()
        self.addCleanup(env.stop)

    def make_tool(self, filename: str) -> str:
        """Create an empty executable on the isolated PATH.

        Parameters
        ----------
        filename : str
            The executable's file name.

        Returns
        -------
        str
            The created path.

        """
        path = pathlib.Path(self.tmp.name) / filename
        path.write_text("", encoding="utf-8")
        path.chmod(EXE_MODE)
        return str(path)

    def test_finds_executable_on_path(self) -> None:
        """Check that finds executable on path.

        Returns
        -------
        None

        """
        path = self.make_tool("tool")
        assert update.require_tool("tool") == path

    @unittest.skipUnless(sys.platform == "win32", "PATHEXT applies only on Windows")
    def test_finds_windows_executable_through_pathext(self) -> None:
        """Check that finds windows executable through pathext.

        Returns
        -------
        None

        """
        path = self.make_tool("tool.exe")
        assert pathlib.Path(update.require_tool("tool")).samefile(path)

    def test_missing_tool_exits_with_the_same_message(self) -> None:
        """Check that missing tool exits with the same message.

        Returns
        -------
        None

        """
        with pytest.raises(SystemExit) as caught:
            update.require_tool("missing-tool")
        assert (
            caught.value.code
            == "update: required maintainer tool 'missing-tool' not found on PATH"
        )


class VerifyOnlyPathTest(unittest.TestCase):
    """Cover verify only path."""

    def test_verify_only_does_not_need_the_file_tool_on_path(self) -> None:
        """Check that verify only does not need the file tool on path.

        Returns
        -------
        None

        """
        with (
            tempfile.TemporaryDirectory() as empty,
            mock.patch.dict(os.environ, {"PATH": empty}),
            mock.patch.object(update, "TOOLS", {}),
            mock.patch.object(update, "source_dir", return_value=pathlib.Path(empty)),
            mock.patch.object(update, "check_hadolint_shellcheck"),
        ):
            (pathlib.Path(empty) / "lock.json").write_text("{}\n", encoding="utf-8")
            assert update.main(["--verify-only"]) is None


class PinsTest(unittest.TestCase):
    """Cover pins."""

    def test_version_expands_in_every_string(self) -> None:
        """Check that version expands in every string.

        Returns
        -------
        None

        """
        assert update.expand(
            {"url": "https://x/v{version}/a-{version}.tgz", "n": 3, "l": ["{version}"]},
            "1.2.3",
        ) == {"url": "https://x/v1.2.3/a-1.2.3.tgz", "n": 3, "l": ["1.2.3"]}

    def test_load_tools_maps_pins_to_specs(self) -> None:
        """Check that load tools maps pins to specs.

        Returns
        -------
        None

        """
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory) / "pins.json"
            with path.open("w", encoding="utf-8") as handle:
                json.dump(
                    {
                        "tools": {
                            "demo": {
                                "version": "4.5.6",
                                "release_page": "https://x/tag/v{version}",
                                "cells": {
                                    "linux_x86_64": {"url": "https://x/{version}/d"}
                                },
                            }
                        }
                    },
                    handle,
                )
            assert update.load_tools(path) == {
                "demo": {
                    "upstream_version": "4.5.6",
                    "release_page": "https://x/tag/v4.5.6",
                    "platforms": {"linux_x86_64": {"url": "https://x/4.5.6/d"}},
                }
            }


class LockTest(unittest.TestCase):
    """Cover lock."""

    def test_lock_is_sorted_json_keyed_by_tool_and_platform(self) -> None:
        """Check that lock is sorted json keyed by tool and platform.

        Returns
        -------
        None

        """
        content = update.lock_content(
            {
                "demo": {
                    "windows_x86_64": {"tool": "demo", "size": 2},
                    "linux_x86_64": {"size": 1},
                }
            }
        )
        assert (
            content
            == json.dumps(
                {
                    "demo": {
                        "linux_x86_64": {"size": 1},
                        "windows_x86_64": {"size": 2, "tool": "demo"},
                    }
                },
                indent=1,
            )
            + "\n"
        )


def _elf(path: pathlib.Path, *, dynamic: bool) -> None:
    """Write a minimal ELF64 file with a loader, needs and an ABI tag if dynamic.

    Parameters
    ----------
    path : pathlib.Path
        The file to write.
    dynamic : bool
        Also carry an interpreter, DT_NEEDED, a GLIBC need and an ABI tag.

    Returns
    -------
    None

    """
    interp = b"/lib64/ld-linux-x86-64.so.2\0"
    strtab = b"\0libc.so.6\0GLIBC_2.17\0GLIBC_2.34\0GLIBCXX_3.4.29\0"
    note = struct.pack("<III", 4, 16, 1) + b"GNU\0" + struct.pack("<IIII", 0, 3, 2, 0)
    phnum = 5 if dynamic else 1
    pos = 64 + 56 * phnum
    interp_at, pos = pos, pos + len(interp)
    str_at, pos = pos, pos + len(strtab)
    note_at, pos = pos, pos + len(note)
    verneed_at = pos
    verneed = struct.pack("<HHIII", 1, 3, 1, 16, 0)
    for name, last in ((11, 0), (22, 0), (33, 1)):
        verneed += struct.pack("<IHHII", 0, 0, 0, name, 0 if last else 16)
    pos += len(verneed)
    dyn_at = pos
    entries = [(1, 1), (5, str_at), (0x6FFFFFFE, verneed_at), (0x6FFFFFFF, 1), (0, 0)]
    dyn = b"".join(struct.pack("<QQ", tag, value) for tag, value in entries)
    size = pos + len(dyn)

    def phdr(kind: int, offset: int, filesz: int) -> bytes:
        return struct.pack(
            "<IIQQQQQQ", kind, 4, offset, offset, offset, filesz, filesz, 1
        )

    headers = phdr(1, 0, size)
    if dynamic:
        headers += (
            phdr(3, interp_at, len(interp))
            + phdr(2, dyn_at, len(dyn))
            + phdr(4, note_at, len(note))
            + phdr(1, 0, size)
        )
    ident = b"\x7fELF\x02\x01\x01" + bytes(9)
    ehdr = ident + struct.pack(
        "<HHIQQQIHHHHHH", 2, 62, 1, 0, 64, 0, 0, 64, 56, phnum, 0, 0, 0
    )
    body = interp + strtab + note + verneed + dyn
    path.write_bytes(ehdr + headers + (body if dynamic else b""))


class ElfTest(unittest.TestCase):
    """Cover elf."""

    @override
    def setUp(self) -> None:
        """Provide setUp.

        Returns
        -------
        None

        """
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path = pathlib.Path(self.tmp.name) / "tool"
        old_path = os.environ.get("PATH")
        os.environ["PATH"] = ""
        self.addCleanup(os.environ.__setitem__, "PATH", old_path or "")

    def test_static_executable(self) -> None:
        """Check that static executable.

        Returns
        -------
        None

        """
        _elf(self.path, dynamic=False)
        assert update.elf_linkage(self.path) == ("static", None, [])
        assert update.abi_floor(self.path) == {
            "kernel": None,
            "libc": None,
            "libstdcxx": None,
        }

    def test_dynamic_executable(self) -> None:
        """Check that dynamic executable.

        Returns
        -------
        None

        """
        _elf(self.path, dynamic=True)
        assert update.elf_linkage(self.path) == (
            "dynamic",
            "/lib64/ld-linux-x86-64.so.2",
            ["libc.so.6"],
        )
        assert update.abi_floor(self.path) == {
            "kernel": "3.2.0",
            "libc": "2.34",
            "libstdcxx": "3.4.29",
        }

    def test_not_an_elf_file_exits(self) -> None:
        """Check that not an elf file exits.

        Returns
        -------
        None

        """
        self.path.write_bytes(b"MZ")
        with pytest.raises(SystemExit):
            update.elf_linkage(self.path)


if __name__ == "__main__":
    unittest.main()
