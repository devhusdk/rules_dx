"""Tests for embedding example files into docs pages."""

import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import embed_snippets

PAGE = "  <!-- snippet: ex.yml -->\n  ```yaml\n  old\n  ```\n"


class RenderTest(unittest.TestCase):
    """Check that a rendered page is stable across reruns."""

    def test_file_without_final_newline_keeps_the_fence_on_its_own_line(self) -> None:
        """Close the fence on a new line when the snippet lacks a final newline."""
        root = Path(tempfile.mkdtemp(dir=os.environ.get("TEST_TMPDIR")))
        (root / "ex.yml").write_text("a: 1\nb: 2", encoding="utf-8")
        once = embed_snippets.render(PAGE, root)
        assert once == "  <!-- snippet: ex.yml -->\n  ```yaml\n  a: 1\n  b: 2\n  ```\n"
        assert embed_snippets.render(once, root) == once


if __name__ == "__main__":
    unittest.main()
