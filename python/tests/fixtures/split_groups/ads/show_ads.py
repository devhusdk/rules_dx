"""Print the markdown-it-py release of this folder's dependency group."""

import sys

import markdown_it

if __name__ == "__main__":
    sys.stdout.write(markdown_it.__version__ + "\n")
