"""Run only as a module: the import is relative."""

import sys

from .greet import greet

sys.stdout.write(f"{__package__} {greet(sys.argv[1])}\n")
