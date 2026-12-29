"""Load the cdylib the way a consumer would, away from its build outputs."""

import ctypes
import os
import shutil
import unittest
from pathlib import Path


class CdylibLoadTest(unittest.TestCase):
    """The shared library has no runtime dependency on its build tree."""

    def test_loads_away_from_its_build_outputs(self) -> None:
        """A copy in an empty directory still loads."""
        built = Path(os.environ["DX_CDYLIB"])
        copy = Path(os.environ["TEST_TMPDIR"]) / built.name
        shutil.copyfile(built, copy)
        ctypes.CDLL(str(copy))


if __name__ == "__main__":
    unittest.main()
