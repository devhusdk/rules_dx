"""Tests for the language pages."""

import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import languages

BLOB = languages.REPO_BLOB


class TestConsumerModule:
    """Check which consumer MODULE.bazel text a page shows."""

    def setup_method(self) -> None:
        """Write a template and one fixture with its own module under a scratch root."""
        self.root = Path(tempfile.mkdtemp())
        template = self.root / languages.CONSUMER_TEMPLATE
        template.parent.mkdir(parents=True)
        template.write_text('dep "{version}"\n', encoding="utf-8")
        own = self.root / "cc/tests/consumer/consumer.MODULE.bazel"
        own.parent.mkdir(parents=True)
        own.write_text("own\n", encoding="utf-8")
        for lang in ("go", "cc"):
            build = self.root / lang / "tests/consumer/BUILD.bazel"
            build.parent.mkdir(parents=True, exist_ok=True)
            build.write_text("", encoding="utf-8")

    def test_missing_fixture_module_is_the_template(self) -> None:
        """Show the template when the fixture has no module."""
        assert (
            languages.consumer_module(self.root, "go/tests/consumer")
            == 'dep "<release>"\n'
        )

    def test_language_without_fixture_has_no_module(self) -> None:
        """Show nothing when the language has no consumer fixture."""
        assert languages.consumer_module(self.root, "dotnet/tests/consumer") is None

    def test_fixture_module_wins(self) -> None:
        """Show the fixture module when it exists."""
        assert languages.consumer_module(self.root, "cc/tests/consumer") == "own\n"


class TestEntryPoints:
    """Check which rules a language page lists."""

    def test_rules_of_public_files_come_after_defs(self) -> None:
        """List rules and macros with their file, without providers and extensions."""
        root = Path(tempfile.mkdtemp())
        texts = {
            "defs.bzl": "go_library = _go_library\nGoInfo = _GoInfo\n",
            "bench.bzl": "def go_bench(name):\n    x = name\n\ndef _own():\n    pass\n",
            "extensions.bzl": "go = module_extension()\n",
        }
        (root / "go").mkdir()
        for name, text in texts.items():
            (root / "go" / name).write_text(text, encoding="utf-8")
        assert list(languages.entry_points(root, "go").items()) == [
            ("go_library", "go/defs.bzl"),
            ("go_bench", "go/bench.bzl"),
        ]


class TestManifestEntry:
    """Check how runfiles manifest lines split into key and target."""

    def test_plain_line_splits_at_the_first_space(self) -> None:
        """Keep the rest of a plain line as the target."""
        assert languages.manifest_entry("_main/a /x/a b\n") == ("_main/a", "/x/a b")

    def test_escaped_line_is_unescaped(self) -> None:
        """Unescape both halves of a line that starts with a space."""
        line = " _main/a\\sb C:/Users/J\\sD\\bq\\n\n"
        assert languages.manifest_entry(line) == ("_main/a b", "C:/Users/J D\\q\n")


class TestPlatformNames:
    """Check the display names of the platforms a page lists."""

    def test_every_host_has_a_display_name(self) -> None:
        """Name each CI host, so no page shows a raw platform key."""
        hosts = {
            "linux_arm64",
            "linux_x86_64",
            "macos_arm64",
            "macos_x86_64",
            "windows_arm64",
            "windows_x86_64",
        }
        assert set(languages.PLATFORM_NAMES) == hosts


class TestRebaseLinks:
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

    def test_markdown_outside_docs_becomes_blob_url(self) -> None:
        """Rewrite a markdown link outside docs to a blob URL."""
        assert (
            languages.rebase_links("[x](tests/fixtures/x/README.md)", "ocaml")
            == f"[x]({BLOB}ocaml/tests/fixtures/x/README.md)"
        )

    def test_root_readme_anchor_becomes_blob_url(self) -> None:
        """Rewrite a root README anchor to a blob URL."""
        assert (
            languages.rebase_links("[q](../README.md#quickstart)", "go")
            == f"[q]({BLOB}README.md#quickstart)"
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
