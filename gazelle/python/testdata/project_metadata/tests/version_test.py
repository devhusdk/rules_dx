from importlib.metadata import version


def test_version():
    assert version("min") == "1.0.0"
