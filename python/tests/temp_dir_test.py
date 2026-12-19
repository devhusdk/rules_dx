"""python_test points tempfile at TEST_TMPDIR under both runners."""

import os
import tempfile
from pathlib import Path


def test_temp_files_land_in_test_tmpdir() -> None:
    """Create a temp file and check it lives under TEST_TMPDIR."""
    with tempfile.NamedTemporaryFile() as handle:
        created = Path(handle.name).resolve()
    assert created.is_relative_to(Path(os.environ["TEST_TMPDIR"]).resolve()), created


if __name__ == "__main__":
    test_temp_files_land_in_test_tmpdir()
