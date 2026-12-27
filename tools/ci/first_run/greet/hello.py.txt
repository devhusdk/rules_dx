"""Greeting helper."""

import idna


def greet(name: str) -> str:
    """Return a greeting for name."""
    return f"Hello, {idna.decode(idna.encode(name))}!"
