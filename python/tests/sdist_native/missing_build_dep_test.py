"""The sdist build tool reports why a build failed."""

import os
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

PYPROJECT = b"""[build-system]
requires = []
build-backend = "setuptools.build_meta"

[project]
name = "demo"
version = "0.0.0"
"""

IN_TREE_PYPROJECT = b"""[build-system]
requires = []
build-backend = "backend"
backend-path = ["."]

[project]
name = "demo"
version = "0.0.0"
"""

UNDECODABLE_BACKEND = b"""import sys


def build_wheel(wheel_directory, config_settings=None, metadata_directory=None):
    sys.stdout.flush()
    sys.stdout.buffer.write(b"backend log \\xff\\n")
    sys.stdout.buffer.flush()
    raise SystemExit("demo backend failed")
"""

CASES = [
    ("missing backend", {"pyproject.toml": PYPROJECT}, "setuptools.build_meta"),
    (
        "undecodable build log",
        {"pyproject.toml": IN_TREE_PYPROJECT, "backend.py": UNDECODABLE_BACKEND},
        "demo backend failed",
    ),
]


def build_failure(files: dict[str, bytes]) -> subprocess.CompletedProcess[str]:
    """Build an sdist holding files and return the build tool's result.

    Parameters
    ----------
    files : dict[str, bytes]
        The sdist's files by name, all under its top-level directory.

    Returns
    -------
    subprocess.CompletedProcess[str]
        The finished build tool process.

    """
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        sdist = root / "demo-0.0.0.tar.gz"
        with tarfile.open(sdist, "w:gz") as tar:
            for name, content in files.items():
                (root / name).write_bytes(content)
                tar.add(root / name, arcname=f"demo-0.0.0/{name}")
        return subprocess.run(
            [
                Path(os.environ["BUILD_TOOL"]).resolve(),
                str(sdist),
                str(root / "demo.whl"),
            ],
            capture_output=True,
            text=True,
            check=False,
        )


def main() -> None:
    """Build failing sdists and check each failure names its cause."""
    for name, files, expected in CASES:
        result = build_failure(files)
        if result.returncode != 1:
            sys.exit(
                f"{name}: expected exit code 1, got {result.returncode}\n{result.stderr}"
            )
        if expected not in result.stderr:
            sys.exit(f"{name}: stderr does not name {expected}:\n{result.stderr}")


if __name__ == "__main__":
    main()
