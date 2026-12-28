import pytest


@pytest.mark.parametrize("value", [1, 3])
def test_odd(value):
    assert value % 2 == 1
