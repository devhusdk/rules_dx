"""Imports a package that two wheels share."""

import cssbeautifier
import jsbeautifier

if __name__ == "__main__":
    assert cssbeautifier.beautify("a{b:c}") == "a {\n    b: c\n}"
    assert jsbeautifier.beautify("f(  1)") == "f(1)"
