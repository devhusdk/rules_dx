# Copyright 2026 devhusdk
"""Prints the greeting."""

import sys

import greet

if __name__ == "__main__":
    sys.stdout.write(greet.greet("world") + "\n")
