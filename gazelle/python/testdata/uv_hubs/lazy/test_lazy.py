try:
    import coverage
except ImportError:
    coverage = None


def test_lazy():
    assert coverage
