"""python_test points tempfile at TEST_TMPDIR in a plain script, which passes without a test function."""

import os
import tempfile
from pathlib import Path


def main() -> None:
    """Create a temp file and check it lives under TEST_TMPDIR."""
    with tempfile.NamedTemporaryFile() as handle:
        created = Path(handle.name).resolve()
    assert created.is_relative_to(Path(os.environ["TEST_TMPDIR"]).resolve()), created


if __name__ == "__main__":
    main()
