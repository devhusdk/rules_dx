"""Library fixture that has an unused import, unformatted code and a wrong type."""

import click
import pytest

VALUES=[1,2 ,3]
EXIT_CODE: str = pytest.ExitCode.OK
