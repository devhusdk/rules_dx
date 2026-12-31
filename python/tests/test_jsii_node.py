"""The pinned node starts from the path jsii reads."""

import os
import subprocess
import unittest


class JsiiNodeTest(unittest.TestCase):
    """Runs node the way jsii does."""

    def test_the_pinned_node_starts_from_the_path_jsii_reads(self) -> None:
        """A relative rootpath in JSII_NODE starts from the test directory."""
        run = subprocess.run(
            [os.environ["JSII_NODE"], "--version"],
            capture_output=True,
            check=False,
            text=True,
        )

        assert run.returncode == 0, run.stderr


if __name__ == "__main__":
    unittest.main()
