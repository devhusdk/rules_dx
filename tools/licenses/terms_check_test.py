"""Tests for terms_check."""

import json
import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path

import pytest
import terms_check


class TermsCheckTest(unittest.TestCase):
    """Tests for terms_check."""

    def test_non_https_url_is_refused(self) -> None:
        """Check a non-https url raises before any fetch."""
        with pytest.raises(ValueError, match="refusing non-https terms url"):
            terms_check.terms_sha256("http://example.com/terms")

    def test_non_https_url_reports_without_traceback(self) -> None:
        """Check main reports a non-https entry and exits 1."""
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "pins.json"
            source.write_text(
                json.dumps(
                    {"plain": {"url": "http://example.com/terms", "terms_sha256": "0"}}
                ),
                encoding="utf-8",
            )
            out = StringIO()
            with redirect_stdout(out):
                code = terms_check.main(["terms_check.py", str(source)])
        assert code == 1
        assert out.getvalue() == (
            "plain: refusing non-https terms url 'http://example.com/terms'\n"
        )

    def test_html_terms_text_drops_markup(self) -> None:
        """Check html bodies hash their visible text only."""
        body = b"<html><style>p{}</style><p>Terms &amp;\n conditions</p></html>"
        assert terms_check.terms_text(body, "text/html") == b"Terms & conditions"


if __name__ == "__main__":
    unittest.main()
