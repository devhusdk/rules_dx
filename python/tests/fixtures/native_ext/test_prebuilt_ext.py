"""Checks python_extension imports a shared library another rule built."""

import unittest

import dxprebuilt

C_ANSWER = 42


class PrebuiltExtTest(unittest.TestCase):
    """Prebuilt extension cases."""

    def test_import(self) -> None:
        """The shared library loads under its module name."""
        assert dxprebuilt.ANSWER == C_ANSWER


if __name__ == "__main__":
    unittest.main()
