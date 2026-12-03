# Copyright 2026 devhusdk
"""Fetch the terms of each licence in core/licenses/pins.json and check its sha256.

Run by the scheduled terms-check workflow, never in presubmit: vendor pages change on
their own schedule, and a change is a reason to ask users to re-accept, not a red PR.

The hash covers the terms text, not the raw page: for HTML the script, style and
markup are dropped and whitespace is collapsed, because pages such as
developer.android.com embed a fresh nonce and shuffled feature flags in every
response. Other content types (PDF, RTF) are hashed as served.

Usage: python3 -I terms_check.py <path to core/licenses/pins.json>
Prints one line per licence and exits 1 when any hash differs or a fetch fails.
"""

import hashlib
import html
import json
import re
import sys
import urllib.request
from collections.abc import Sequence
from pathlib import Path

_DROP = re.compile(r"<(script|style|noscript)\b.*?</\1\s*>", re.DOTALL | re.IGNORECASE)
_TAG = re.compile(r"<[^>]*>")
_SPACE = re.compile(r"\s+")
_EXPECTED_ARGC = 2
_TIMEOUT_SECONDS = 60


def terms_text(body: bytes, content_type: str) -> bytes:
    """Return the bytes the pinned hash covers."""
    if "html" not in content_type.lower():
        return body
    text = body.decode("utf-8", errors="replace")
    text = _TAG.sub(" ", _DROP.sub(" ", text))
    return _SPACE.sub(" ", html.unescape(text)).strip().encode("utf-8")


def terms_sha256(url: str) -> str:
    """Fetch url and return the sha256 of its terms text."""
    location = url.removeprefix("https://")
    if location == url:
        msg = f"refusing non-https terms url {url!r}"
        raise ValueError(msg)
    with urllib.request.urlopen(
        urllib.request.Request(
            f"https://{location}", headers={"User-Agent": "rules_dx-terms-check"}
        ),
        timeout=_TIMEOUT_SECONDS,
    ) as response:
        body = response.read()
        content_type = response.headers.get("Content-Type", "")
    return hashlib.sha256(terms_text(body, content_type)).hexdigest()


def pins(source: str) -> list[tuple[str, str, str]]:
    """Return (id, url, sha256) for each licence entry in core/licenses/pins.json."""
    return [
        (name, entry["url"], entry["terms_sha256"])
        for name, entry in sorted(json.loads(source).items())
    ]


def main(argv: Sequence[str]) -> int:
    """Check every pinned licence and return the process exit code."""
    if len(argv) != _EXPECTED_ARGC:
        sys.stderr.write("usage: terms_check.py <core/licenses/pins.json>\n")
        return 2
    entries = pins(Path(argv[1]).read_text(encoding="utf-8"))
    if not entries:
        sys.stderr.write(f"terms_check: no licence entries found in {argv[1]}\n")
        return 2
    changed = False
    for name, url, pinned in entries:
        try:
            actual = terms_sha256(url)
        except OSError as error:
            sys.stdout.write(f"{name}: fetch failed: {url}: {error}\n")
            changed = True
            continue
        if actual == pinned:
            sys.stdout.write(f"{name}: unchanged\n")
        else:
            sys.stdout.write(
                f"{name}: terms changed: {url} (pinned {pinned}, now {actual})\n"
            )
            changed = True
    return 1 if changed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
