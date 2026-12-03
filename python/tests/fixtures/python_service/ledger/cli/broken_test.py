# Copyright 2026 devhusdk
"""A binary missing a declared dependency fails instead of resolving one."""

import os
import subprocess
from pathlib import Path


def test_undeclared_dependency_is_not_resolved(tmp_path: Path) -> None:
    """The binary fails on the missing import and nothing is resolved for it."""
    binary = Path(os.environ["BROKEN_BIN"]).resolve()
    result = subprocess.run(
        [binary], cwd=tmp_path, capture_output=True, text=True, timeout=60, check=False
    )
    assert result.returncode != 0
    assert "No module named 'click'" in result.stderr
    assert "unreachable" not in result.stdout
