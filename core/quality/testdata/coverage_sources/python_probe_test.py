"""A test that depends on a library."""

from python_probe import answer

if answer() != 42:
    raise SystemExit(1)
