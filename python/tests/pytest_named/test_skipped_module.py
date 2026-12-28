"""A test file that skips itself."""

import pytest

pytest.skip("nothing here runs on this host", allow_module_level=True)
