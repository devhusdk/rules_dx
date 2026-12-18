"""Reports how Bazel delivered this test's venv python.exe."""

import os
import stat
import sys
import unittest
from pathlib import Path


class DeliveredFileTest(unittest.TestCase):
    """The venv python.exe as Bazel wrote it."""

    def test_python_is_a_regular_file(self) -> None:
        """No symlink or other reparse point stands in for python.exe."""
        bad = []
        for python in sorted((Path(sys.prefix) / "bin").glob("python*")):
            info = os.lstat(python)
            reparse = bool(info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT)
            print(python, "real", os.path.realpath(python), "size", info.st_size, "reparse", reparse)
            if reparse or not stat.S_ISREG(info.st_mode):
                bad.append(python)
        print("mode", os.environ.get("DX_SYMLINK_MODE"), "executable", sys.executable)
        assert not bad, bad


if __name__ == "__main__":
    unittest.main()
