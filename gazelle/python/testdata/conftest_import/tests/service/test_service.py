from service.conftest import SERVICE
from service.helpers import EXPECTED


def test_service():
    assert SERVICE == EXPECTED
