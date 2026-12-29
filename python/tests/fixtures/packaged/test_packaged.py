"""A python_binary runs when py_pex_binary packages it."""

import sys
import unittest

from packaged import EXPECTED, located, output


class PexTest(unittest.TestCase):
    """Runs the pex of one python_binary."""

    def test_pex_runs(self) -> None:
        """The pex holds the entrypoint, the library and the wheel."""
        (pex,) = located("PEX")
        assert output([sys.executable, str(pex)]) == EXPECTED


if __name__ == "__main__":
    unittest.main()
