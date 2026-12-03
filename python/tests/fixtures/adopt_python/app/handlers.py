# Copyright 2026 devhusdk
"""Request handlers (stdlib-only)."""

import json


def encode(payload: object) -> str:
    """Encode a payload as canonical JSON."""
    return json.dumps(payload, sort_keys=True)


def decode(blob: str) -> object:
    """Decode a JSON blob."""
    return json.loads(blob)
