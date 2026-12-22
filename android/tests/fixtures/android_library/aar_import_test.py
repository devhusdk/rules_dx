"""Tests that the actions importing an AAR read the same bytes for every ABI, and that each ABI gets its own native library."""

import json
import os
import zipfile
from pathlib import Path
from typing import cast


def inputs() -> dict[str, dict[str, str]]:
    """Return the paths of the inputs each ABI builds itself for the shared actions, by ABI and by name."""
    manifest = json.loads(Path(os.environ["MANIFEST"]).read_text(encoding="utf-8"))
    return cast("dict[str, dict[str, str]]", manifest["inputs"])


def native_libs() -> dict[str, str]:
    """Return the path of the native library archive of each ABI."""
    manifest = json.loads(Path(os.environ["MANIFEST"]).read_text(encoding="utf-8"))
    return cast("dict[str, str]", manifest["native_libs"])


def contents(path: str) -> dict[str, bytes]:
    """Return the bytes of the file at path, or of every file below it when it is a directory."""
    root = Path(path)
    files = [file for file in root.rglob("*") if file.is_file()]
    return {
        file.relative_to(root).as_posix(): file.read_bytes() for file in files or [root]
    }


class TestAarImport:
    """Tests for the import of one AAR for every ABI."""

    def test_shared_actions_read_the_same_bytes(self) -> None:
        """Check every input the ABIs build separately has the same name and bytes in all of them."""
        first, *others = inputs().values()
        assert first
        assert others
        for other in others:
            assert sorted(first) == sorted(other)
            differing = [
                name
                for name, path in first.items()
                if contents(path) != contents(other[name])
            ]
            assert differing == []

    def test_each_abi_gets_its_own_native_library(self) -> None:
        """Check the archive of an ABI holds the library of that ABI and no other."""
        for abi, path in native_libs().items():
            with zipfile.ZipFile(path) as archive:
                libraries = {
                    name: archive.read(name).decode() for name in archive.namelist()
                }
            assert libraries == {f"lib/{abi}/libbanner.so": abi}
