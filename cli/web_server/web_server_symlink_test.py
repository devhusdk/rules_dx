"""Tests that the staged web server keeps symlinks staged inside its root."""

from pathlib import Path

import web_server
from link_directory import link_directory


class TestWebServerSymlink:
    """Symlink handling of request resolution."""

    def test_keeps_staged_symlinks(self, tmp_path: Path) -> None:
        """Check keeps staged symlinks."""
        outside = tmp_path / "outside"
        outside.mkdir()
        (outside / "secret.txt").write_text("secret", encoding="utf-8")
        root = tmp_path / "root"
        root.mkdir()
        link_directory(root / "linked", outside)
        assert web_server.resolve(str(root), "/linked/secret.txt") is not None
