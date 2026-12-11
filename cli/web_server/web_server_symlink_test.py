"""Tests that the staged web server keeps symlinks staged inside its root."""

import tempfile
import unittest
from pathlib import Path

import web_server


class WebServerSymlinkTest(unittest.TestCase):
    """Symlink handling of request resolution."""

    def test_keeps_staged_symlinks(self) -> None:
        """Check keeps staged symlinks."""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        secret = Path(tmp.name) / "secret.txt"
        secret.write_text("secret", encoding="utf-8")
        root = Path(tmp.name) / "root"
        root.mkdir()
        (root / "linked.txt").symlink_to(secret)
        assert web_server.resolve(str(root), "/linked.txt") is not None


if __name__ == "__main__":
    unittest.main()
