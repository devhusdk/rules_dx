"""Generated module, package identity and resolved dependency checks."""

import hashlib
import unittest
from importlib import metadata, resources
from pathlib import Path

import click
import ledger.core
from ledger.core import build_info, gen_build_info

EXPECTED_ITEM_COUNT = 3


class BuildInfoTest(unittest.TestCase):
    """Build info and packaging cases."""

    def test_generated_module_matches_packaged_data(self) -> None:
        """The generated module matches the packaged data."""
        raw = resources.files("ledger.core").joinpath("items.json").read_bytes()
        assert hashlib.sha256(raw).hexdigest() == build_info.ITEMS_SHA256
        assert build_info.ITEM_COUNT == EXPECTED_ITEM_COUNT
        assert build_info.SKUS == ("bolt-m6", "nut-m6", "washer-m6")
        assert build_info.SCHEMA_VERSION == 1

    def test_render_reflects_input_bytes(self) -> None:
        """Rendering reflects the input bytes."""
        text = gen_build_info.render(b'[{"sku": "a", "name": "A", "price_cents": 1}]')
        assert "ITEM_COUNT = 1" in text
        assert 'SKUS = (\n    "a",\n)' in text

    def test_package_identity(self) -> None:
        """The package and the generated module live in the same directory."""
        core_file = ledger.core.__file__
        assert core_file is not None
        core_dir = Path(core_file).parent
        assert core_dir.parts[-2:] == ("ledger", "core"), core_dir
        assert Path(build_info.__file__).parent == core_dir
        assert (core_dir / "items.json").exists()
        assert getattr(ledger, "__file__", None) is None

    def test_dependency_comes_from_the_locked_hub(self) -> None:
        """The click dependency comes from the locked hub."""
        assert metadata.version("click")
        assert "site-packages" in click.__file__
        assert not any(
            part in click.__file__
            for part in ("/usr/lib/python", "/usr/local/lib/python", "dist-packages")
        ), click.__file__


if __name__ == "__main__":
    unittest.main()
