# Copyright 2026 devhusdk
"""Tests for rebasing language README links."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import languages

BLOB = languages.REPO_BLOB


class RebaseLinksTest(unittest.TestCase):
    """Check how rebase_links rewrites relative links."""

    def test_consumer_directory_becomes_blob_url(self) -> None:
        """Rewrite a consumer directory link to a blob URL."""
        assert (
            languages.rebase_links(
                "[`tests/consumer`](tests/consumer) is minimal.", "flutter"
            )
            == f"[`tests/consumer`]({BLOB}flutter/tests/consumer) is minimal."
        )

    def test_fixture_file_becomes_blob_url(self) -> None:
        """Rewrite a fixture file link to a blob URL."""
        assert (
            languages.rebase_links(
                "[bench](tests/fixtures/bench/BUILD.bazel)", "haskell"
            )
            == f"[bench]({BLOB}haskell/tests/fixtures/bench/BUILD.bazel)"
        )

    def test_markdown_outside_docs_stays_relative(self) -> None:
        """Keep markdown links relative."""
        assert (
            languages.rebase_links("[x](tests/fixtures/x/README.md)", "ocaml")
            == "[x](../../ocaml/tests/fixtures/x/README.md)"
        )

    def test_root_readme_anchor_stays_relative(self) -> None:
        """Keep root README anchors relative."""
        assert (
            languages.rebase_links("[q](../README.md#quickstart)", "go")
            == "[q](../../README.md#quickstart)"
        )

    def test_docs_link_stays_relative(self) -> None:
        """Keep links into docs relative."""
        assert (
            languages.rebase_links("[g](../docs/guides/x.md)", "go")
            == "[g](../guides/x.md)"
        )

    def test_absolute_and_fenced_links_unchanged(self) -> None:
        """Leave absolute and fenced links unchanged."""
        text = "[a](https://example.com/x)\n```\n[b](tests/consumer)\n```"
        assert languages.rebase_links(text, "flutter") == text


if __name__ == "__main__":
    unittest.main()
