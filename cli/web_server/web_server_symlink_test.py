"""Tests that the staged web server keeps symlinks staged inside its root."""

from pathlib import Path

import web_server


class TestWebServerSymlink:
    """Symlink handling of request resolution."""

    def test_keeps_staged_symlinks(self, tmp_path: Path) -> None:
        """Check keeps staged symlinks."""
        secret = tmp_path / "secret.txt"
        secret.write_text("secret", encoding="utf-8")
        root = tmp_path / "root"
        root.mkdir()
        (root / "linked.txt").symlink_to(secret)
        assert web_server.resolve(str(root), "/linked.txt") is not None
