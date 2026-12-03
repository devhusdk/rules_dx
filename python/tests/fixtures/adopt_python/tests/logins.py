# Copyright 2026 devhusdk
"""Login helpers (library)."""

import hashlib


def digest(name: str) -> str:
    """Return a short stable digest of name."""
    return hashlib.sha256(name.encode()).hexdigest()[:16]
