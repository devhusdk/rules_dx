# Copyright 2026 devhusdk
"""Shared helpers that stay libraries."""

import envelopes


def make_payload() -> dict[str, int]:
    """Return the seed payload."""
    return {"seed": 7}


def wrap_seed() -> envelopes.Envelope:
    """Return the seed payload in an envelope."""
    return envelopes.wrap("seed", make_payload())
