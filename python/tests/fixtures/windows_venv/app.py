"""Uses the venv in the ways that start another Python, and reports each."""

import json
import multiprocessing
import subprocess
import sys

import first_party

CHILD = "import sys, first_party; print(sys.prefix)"


def prefix_in_worker(module: str) -> str:
    """Return the worker's venv after a first-party import."""
    __import__(module)
    return sys.prefix


if __name__ == "__main__":
    with multiprocessing.get_context("spawn").Pool(1) as pool:
        worker = pool.map(prefix_in_worker, [first_party.NAME])[0]
    print(
        json.dumps(
            {
                "prefix": sys.prefix,
                "base_prefix": sys.base_prefix,
                "child": subprocess.check_output([sys.executable, "-c", CHILD], text=True).strip(),
                "worker": worker,
            }
        )
    )
