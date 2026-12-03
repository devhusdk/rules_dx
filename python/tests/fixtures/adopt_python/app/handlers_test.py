# Copyright 2026 devhusdk
"""Tests for handlers + envelopes (real tests: `_test` suffix)."""

import envelopes
import handlers


def test_roundtrip() -> None:
    """Encoding then decoding returns the payload."""
    assert handlers.decode(handlers.encode({"b": 1, "a": 2})) == {"a": 2, "b": 1}


def test_wrap() -> None:
    """Wrapping encodes the payload into the envelope body."""
    env = envelopes.wrap("greet", {"hi": True})
    assert env.kind == "greet"
    assert handlers.decode(env.body) == {"hi": True}
