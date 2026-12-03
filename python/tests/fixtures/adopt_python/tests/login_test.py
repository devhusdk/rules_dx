# Copyright 2026 devhusdk
"""Real tests for the login helpers (`_test` suffix)."""

import logins

DIGEST_LENGTH = 16


def test_digest_stable() -> None:
    """Digests of equal names are equal."""
    assert logins.digest("ada") == logins.digest("ada")


def test_digest_length() -> None:
    """Digests are sixteen characters."""
    assert len(logins.digest("ada")) == DIGEST_LENGTH
