"""python_test with one warning allowed in interpreter_options still raises the others."""

import sys
import warnings


def main() -> int:
    """Check that a DeprecationWarning does not raise and a UserWarning does."""
    warnings.warn("deprecated", DeprecationWarning, stacklevel=1)
    try:
        warnings.warn("user", UserWarning, stacklevel=1)
    except UserWarning:
        return 0
    return 1


if __name__ == "__main__":
    sys.exit(main())
