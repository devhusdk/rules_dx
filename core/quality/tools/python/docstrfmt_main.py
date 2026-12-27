"""docstrfmt entry point."""

import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

from tool_bootstrap import import_module


def one_worker(max_workers: int | None = None) -> ProcessPoolExecutor:
    """Return a pool that reports the files in the order they are submitted."""
    del max_workers
    return ProcessPoolExecutor(max_workers=1)


def main() -> None:
    """Run docstrfmt, whose workers would report the files in any order."""
    tool = import_module("docstrfmt.main")
    tool.__dict__.update(ProcessPoolExecutor=one_worker)
    tool.main()


if __name__ == "__main__":
    main()
