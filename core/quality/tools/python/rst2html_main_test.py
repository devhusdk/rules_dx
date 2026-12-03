# Copyright 2026 devhusdk
"""Tests for the rst2html entry point."""

import io
import sys
import unittest
from unittest import mock

import rst2html_main

VALE_ARGV = [
    "rst2html",
    "--quiet",
    "--halt=5",
    "--report=5",
    "--link-stylesheet",
    "--no-file-insertion",
    "--no-toc-backlinks",
    "--no-footnote-backlinks",
    "--no-section-numbering",
]


class Rst2HtmlTest(unittest.TestCase):
    """Feeds Vale's exact argv and checks the HTML."""

    def run_main(self, body: bytes) -> str:
        """Convert one body through stdin in this process and return stdout."""
        stdout = io.BytesIO()
        stdin = io.TextIOWrapper(io.BytesIO(body), encoding="utf-8")
        out = io.TextIOWrapper(stdout, encoding="utf-8")
        with (
            mock.patch.object(sys, "argv", VALE_ARGV),
            mock.patch.object(sys, "stdin", stdin),
            mock.patch.object(sys, "stdout", out),
        ):
            rst2html_main.main()
            out.flush()
        return stdout.getvalue().decode("utf-8")

    def test_converts_non_ascii_stdin_to_html(self) -> None:
        """A heading and non-ASCII text land in the HTML."""
        html = self.run_main("Titel\n=====\n\nBlåbærgrød med *fed*.\n".encode())
        assert "<h1" in html
        assert "Blåbærgrød" in html
        assert "<em>fed</em>" in html


if __name__ == "__main__":
    unittest.main()
