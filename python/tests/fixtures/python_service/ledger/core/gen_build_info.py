# Copyright 2026 devhusdk
"""Write the build_info module from the packaged item data."""

import hashlib
import json
import sys
from pathlib import Path


def render(raw: bytes) -> str:
    """Return the build_info module source for the raw item data."""
    items = json.loads(raw)
    skus = "".join(f"    {json.dumps(item['sku'])},\n" for item in items)
    return (
        '"""Generated from items.json."""\n\n'
        "SCHEMA_VERSION = 1\n"
        f"ITEM_COUNT = {len(items)}\n"
        f"SKUS = (\n{skus})\n"
        f'ITEMS_SHA256 = "{hashlib.sha256(raw).hexdigest()}"\n'
    )


def main(argv: list[str]) -> None:
    """Write the build_info module named by argv[2] from the data named by argv[1]."""
    source, target = argv[1], argv[2]
    raw = Path(source).read_bytes()
    Path(target).write_text(render(raw), encoding="utf-8")


if __name__ == "__main__":
    main(sys.argv)
