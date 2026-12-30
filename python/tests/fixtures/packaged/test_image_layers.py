"""A python_binary runs when py_image_layer packages it."""

import os
import tarfile
import unittest
from pathlib import Path

from packaged import EXPECTED, located, output


class ImageLayersTest(unittest.TestCase):
    """Runs the image layers of one python_binary."""

    def test_image_layers_run(self) -> None:
        """The layers unpacked over one root hold the whole application."""
        root = Path(os.environ["TEST_TMPDIR"]) / "image"
        for layer in located("LAYERS"):
            with tarfile.open(layer) as archive:
                archive.extractall(root, filter="tar")
        (launcher,) = [path for path in root.iterdir() if path.is_file()]
        assert output([str(launcher)]) == EXPECTED


if __name__ == "__main__":
    unittest.main()
