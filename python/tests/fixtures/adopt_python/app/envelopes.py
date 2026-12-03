# Copyright 2026 devhusdk
"""Helpers layered on handlers (same-package local edge)."""

import dataclasses

import handlers


@dataclasses.dataclass
class Envelope:
    """A tagged, encoded payload."""

    kind: str
    body: str


def wrap(kind: str, payload: object) -> Envelope:
    """Wrap an encoded payload in an envelope of the given kind."""
    return Envelope(kind=kind, body=handlers.encode(payload))
