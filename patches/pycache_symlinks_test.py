"""Tests for the batched pycache directories of rules_python's python_repository."""

import os
from pathlib import Path


def patch_lines() -> list[str]:
    """Return the lines of install_name_tool.patch."""
    return Path(os.environ["PATCH"]).read_text(encoding="utf-8").splitlines()


class TestPycacheSymlinks:
    """Tests for the batched pycache directories."""

    def test_directories_are_not_made_one_process_at_a_time(self) -> None:
        """Check the per-directory mkdir is removed."""
        assert "-                repo_utils.mkdir(rctx, target_dir)" in patch_lines()

    def test_directories_are_made_in_batches(self) -> None:
        """Check the directories are made by batched mkdir processes."""
        added = [line for line in patch_lines() if line.startswith("+")]
        assert any("range(0, len(links), 50)" in line for line in added)
        assert any('[mkdir_bin, "-p"] + [' in line for line in added)
