# Copyright 2026 devhusdk
"""Conventional test-dir file that stays a library."""

import logins


def fixture_name() -> str:
    """Return the fixture login name."""
    return "ada"


def fixture_digest() -> str:
    """Return the digest of the fixture login name."""
    return logins.digest(fixture_name())
