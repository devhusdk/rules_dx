"""Loads the native modules of a packed bundle with the interpreter that runs it."""

import os
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path

IMPORT_ALL = """
import importlib
import sys

sys.path.insert(0, sys.argv[1])
for name in sys.argv[2:]:
    importlib.import_module(name)
print("cp{}{}".format(*sys.version_info), end="")
"""


def native_modules(site: Path) -> list[str]:
    """Return the dotted name of every extension module below site."""
    return sorted(
        ".".join((*path.relative_to(site).parent.parts, path.name.partition(".")[0]))
        for path in site.rglob("*")
        if path.suffix in {".so", ".pyd"}
    )


class NativeWheelsTest(unittest.TestCase):
    """Runs the pinned interpreter on the bundle of this host."""

    def test_the_wheels_and_the_asset_name_fit_the_interpreter(self) -> None:
        """Wheels or a name for another Python version fail."""
        archive = Path(os.environ["BUNDLE"])
        with tempfile.TemporaryDirectory() as tmp:
            with tarfile.open(archive) as packed:
                packed.extractall(tmp, filter="tar")
            site = Path(tmp) / "site-packages"
            modules = native_modules(site)
            assert modules
            loaded = subprocess.run(
                [
                    Path(os.environ["INTERPRETER"]).absolute(),
                    *("-I", "-B", "-c", IMPORT_ALL, site, *modules),
                ],
                capture_output=True,
                check=False,
                text=True,
            )
        assert loaded.returncode == 0, loaded.stderr
        assert loaded.stdout in archive.name.split("-")


if __name__ == "__main__":
    unittest.main()
