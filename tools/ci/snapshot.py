"""Writes a JSON object from root-relative paths to the text of the files they name."""

import json
import sys
from pathlib import Path


def main() -> None:
    """Reads the output path and path pairs from the params file and writes the JSON."""
    lines = Path(sys.argv[1].removeprefix("@")).read_text(encoding="utf-8").splitlines()
    out = lines[0]
    pairs = lines[1:]
    texts = {
        short: Path(path).read_bytes().decode("utf-8", errors="replace")
        for short, path in zip(pairs[0::2], pairs[1::2], strict=True)
    }
    text = json.dumps(
        dict(sorted(texts.items())), ensure_ascii=False, separators=(",", ":")
    )
    Path(out).write_text(text, encoding="utf-8", newline="")


main()
