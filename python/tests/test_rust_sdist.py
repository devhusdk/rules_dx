"""Builds rpds-py from its sdist offline on linux x86_64 and windows x86_64."""

import hashlib
import importlib
import os
import pathlib
import struct
import sys
import sysconfig
import tomllib
import unittest
from importlib import metadata

from rpds import HashTrieMap

PE32_PLUS_MAGIC = 0x20B
EXPECTED_MAP_SIZE = 2
EXTENSION_AND_SBOM = 2


def pe_imports(data: bytes) -> list[str]:
    """Names from the PE import directory, the list dumpbin /dependents prints."""
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    assert data[pe : pe + 4] == b"PE\0\0"
    nsections, _, _, _, opt_size = struct.unpack_from("<HIIIH", data, pe + 6)
    opt = pe + 24
    magic = struct.unpack_from("<H", data, opt)[0]
    dirs = opt + (112 if magic == PE32_PLUS_MAGIC else 96)
    rva = struct.unpack_from("<I", data, dirs + 8)[0]
    sections: list[tuple[int, int, int]] = []
    for i in range(nsections):
        _, vsize, va, rawsize, raw = struct.unpack_from(
            "<8sIIII", data, opt + opt_size + 40 * i
        )
        sections.append((va, max(vsize, rawsize), raw))

    def offset(r: int) -> int:
        for va, size, raw in sections:
            if va <= r < va + size:
                return r - va + raw
        msg = f"rva {r:#x} is in no section"
        raise AssertionError(msg)

    names = []
    entry = offset(rva)
    while True:
        name_rva = struct.unpack_from("<I", data, entry + 12)[0]
        if name_rva == 0:
            return sorted(names)
        start = offset(name_rva)
        names.append(data[start : data.index(b"\0", start)].decode().lower())
        entry += 20


class RustSdistTest(unittest.TestCase):
    """Checks on the rpds-py package built from its sdist."""

    def test_hash_trie_map(self) -> None:
        """The compiled HashTrieMap works."""
        m = HashTrieMap({"a": 1}).insert("b", 2)
        assert m["b"] == EXPECTED_MAP_SIZE
        assert len(m) == EXPECTED_MAP_SIZE

    def test_installed_from_source(self) -> None:
        """The wheel was built locally for the platform, not downloaded."""
        wheel = metadata.distribution("rpds-py").read_text("WHEEL")
        assert wheel is not None, "rpds-py has no WHEEL file"
        tags = [line for line in wheel.splitlines() if line.startswith("Tag:")]
        assert tags
        platform = sysconfig.get_platform().replace("-", "_").replace(".", "_")
        for tag in tags:
            assert tag.endswith(platform), tag
            assert "manylinux" not in tag

    def test_wheel_record(self) -> None:
        """The installed distribution has a version and a RECORD."""
        dist = metadata.distribution("rpds-py")
        assert dist.version
        record = dist.read_text("RECORD")
        assert record is not None, "rpds-py has no RECORD file"
        sys.stdout.write(
            f"wheel RECORD sha256 {hashlib.sha256(record.encode()).hexdigest()}\n"
        )
        assert "rpds/__init__.py" in record

    def test_no_execroot_paths(self) -> None:
        """The extension and the SBOMs do not record the build's execroot."""
        dist = metadata.distribution("rpds-py")
        files = [
            f
            for f in dist.files or []
            if "/sboms/" in str(f) or str(f).endswith((".so", ".pyd"))
        ]
        assert len(files) >= EXTENSION_AND_SBOM, files
        for f in files:
            assert b"execroot" not in pathlib.Path(f.locate()).read_bytes(), f

    @unittest.skipUnless(sys.platform == "win32", "PE imports only exist on Windows")
    def test_windows_extension_imports(self) -> None:
        """The Windows extension imports the Python and C runtime DLLs."""
        pyd = importlib.import_module("rpds.rpds").__file__
        assert pyd is not None, "rpds.rpds has no __file__"

        data = pathlib.Path(pyd).read_bytes()
        dlls = pe_imports(data)
        sys.stdout.write(f"pyd {pyd}\n")
        sys.stdout.write(f"pyd sha256 {hashlib.sha256(data).hexdigest()}\n")
        sys.stdout.write(f"ext suffix {sysconfig.get_config_var('EXT_SUFFIX')}\n")
        sys.stdout.write(f"imports {dlls}\n")
        assert pyd.endswith(sysconfig.get_config_var("EXT_SUFFIX"))
        assert any(d.startswith("python3") for d in dlls), dlls
        assert "vcruntime140.dll" in dlls


class CargoConfigTest(unittest.TestCase):
    """Checks on the cargo config used for the build."""

    def test_vendored_and_offline(self) -> None:
        """The cargo config replaces crates.io with vendored sources offline."""
        config = tomllib.loads(
            pathlib.Path(
                os.environ["TEST_SRCDIR"], os.environ["CARGO_CONFIG"]
            ).read_text(encoding="utf-8")
        )
        assert config["net"]["offline"] is True
        replacement = config["source"]["crates-io"]["replace-with"]
        assert "directory" in config["source"][replacement], config["source"]


if __name__ == "__main__":
    unittest.main()
