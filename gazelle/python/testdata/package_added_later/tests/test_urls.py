from app.web.urls import url


def test_url():
    assert url() == ""
