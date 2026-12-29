"""The application py_pex_binary and py_image_layer package."""

import sys

import coverage

from python.tests.fixtures.hello.hello import greet

sys.stdout.write(f"{coverage.__name__} {greet.__name__}\n")
