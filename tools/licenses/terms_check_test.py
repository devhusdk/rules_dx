"""Tests for terms_check."""

import hashlib
import json
import tempfile
import urllib.request
from contextlib import redirect_stdout
from email.message import Message
from io import BytesIO, StringIO
from pathlib import Path
from urllib.error import URLError
from urllib.response import addinfourl

import pytest
import terms_check

_TERMS = b"Terms & conditions"
_PINNED = hashlib.sha256(_TERMS).hexdigest()
_EDITED = hashlib.sha256(b"New terms").hexdigest()
_CHANGED = (
    f"terms changed: https://example.com/edited (pinned {_PINNED}, now {_EDITED})"
)
_FAILED = "fetch failed: https://example.com/gone: <urlopen error host is down>"
_USAGE_ERROR = 2


def _serve(request: urllib.request.Request, timeout: float) -> addinfourl:
    """Answer like the licence hosts, without a network."""
    assert timeout > 0
    pages = {
        "https://example.com/plain": ("text/plain", _TERMS),
        "https://example.com/page": ("text/html", b"<p>Terms &amp;\n conditions</p>"),
        "https://example.com/menu": (
            "text/html",
            b"<nav>New menu</nav><article>Terms &amp; conditions</article>",
        ),
        "https://example.com/edited": (
            "text/html",
            b"<nav>Menu</nav><article>New terms</article>",
        ),
    }
    if request.full_url not in pages:
        msg = "host is down"
        raise URLError(msg)
    content_type, body = pages[request.full_url]
    headers = Message()
    headers["Content-Type"] = content_type
    return addinfourl(BytesIO(body), headers, request.full_url)


class TestTermsCheck:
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

    @pytest.mark.parametrize(
        ("page", "covered"),
        [
            pytest.param(
                "<nav>Docs Home</nav><article>Terms</article><footer>Help</footer>",
                "Terms",
                id="menu and footer around the terms",
            ),
            pytest.param(
                "<nav>Home Docs</nav><article>Terms</article>",
                "Terms",
                id="another menu around the same terms",
            ),
            pytest.param(
                "<nav>Docs Home</nav><article>New terms</article>",
                "New terms",
                id="another wording of the terms",
            ),
            pytest.param(
                "<ARTICLE class=a>One</ARTICLE> two <article>Three</article >",
                "One two Three",
                id="everything from the first article to the last",
            ),
            pytest.param(
                "<script>'<article>'</script><nav>Docs</nav><article>Terms</article>",
                "Terms",
                id="an article only a script names",
            ),
            pytest.param(
                "<nav>Docs</nav><main>Terms</main>",
                "Docs Terms",
                id="the whole page without an article",
            ),
        ],
    )
    def test_html_terms_are_the_article(self, page: str, covered: str) -> None:
        """Check only the text around an article is left out of the hash."""
        text = terms_check.terms_text(page.encode(), "text/html; charset=utf-8")
        assert text.decode() == covered

    @pytest.mark.parametrize(
        ("report", "code"),
        [
            pytest.param(
                {"menu": "unchanged", "page": "unchanged", "plain": "unchanged"},
                0,
                id="same terms",
            ),
            pytest.param(
                {"edited": _CHANGED, "plain": "unchanged"},
                1,
                id="changed terms before unchanged ones",
            ),
            pytest.param(
                {"gone": _FAILED, "plain": "unchanged"},
                1,
                id="failed fetch before unchanged terms",
            ),
        ],
    )
    def test_main_reports_every_licence(
        self,
        report: dict[str, str],
        code: int,
        tmp_path: Path,
        monkeypatch: pytest.MonkeyPatch,
        capsys: pytest.CaptureFixture[str],
    ) -> None:
        """Check one changed or unreachable licence fails the whole run."""
        monkeypatch.setattr(urllib.request, "urlopen", _serve)
        source = tmp_path / "pins.json"
        source.write_text(
            json.dumps(
                {
                    path: {
                        "url": f"https://example.com/{path}",
                        "terms_sha256": _PINNED,
                    }
                    for path in report
                }
            ),
            encoding="utf-8",
        )
        assert terms_check.main(["terms_check.py", str(source)]) == code
        assert capsys.readouterr().out.splitlines() == [
            f"{name}: {line}" for name, line in report.items()
        ]

    def test_a_run_without_licences_is_an_error(
        self, tmp_path: Path, capsys: pytest.CaptureFixture[str]
    ) -> None:
        """Check a missing argument or an empty pin file exits 2."""
        source = tmp_path / "pins.json"
        source.write_text("{}", encoding="utf-8")
        assert terms_check.main(["terms_check.py"]) == _USAGE_ERROR
        assert terms_check.main(["terms_check.py", str(source)]) == _USAGE_ERROR
        assert capsys.readouterr().err.splitlines() == [
            "usage: terms_check.py <core/licenses/pins.json>",
            f"terms_check: no licence entries found in {source}",
        ]
