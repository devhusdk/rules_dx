# Copyright 2026 devhusdk
"""Service behavior over a real loopback socket."""

import http
import json
import threading
import urllib.error
import urllib.request
from collections.abc import Iterator
from typing import cast

import pytest
from ledger.core.catalog import Catalog
from ledger.core.config import Config
from ledger.service.server import make_server

OK = http.HTTPStatus.OK
BAD_REQUEST = http.HTTPStatus.BAD_REQUEST


@pytest.fixture
def base_url() -> Iterator[str]:
    """Serve a catalog on a free loopback port and yield its base URL."""
    server = make_server(Catalog(Config(currency="EUR", tax_percent=10)))
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    yield f"http://127.0.0.1:{server.server_address[1]}"
    server.shutdown()
    thread.join()
    server.server_close()


def fetch_json(url: str) -> tuple[int, object]:
    """Return the status and decoded JSON body for a GET of url."""
    status: int
    body: object
    location = url.removeprefix("http://")
    if location == url:
        msg = f"refusing non-http fetch for {url!r}"
        raise ValueError(msg)
    try:
        with urllib.request.urlopen(
            urllib.request.Request(f"http://{location}")
        ) as response:
            status, body = int(response.status), cast("object", json.load(response))
    except urllib.error.HTTPError as error:
        with error:
            status, body = error.code, cast("object", json.load(error))
    return status, body


def fetch(url: str) -> tuple[int, dict[str, object]]:
    """Return the status and JSON object body for a GET of url."""
    status, body = fetch_json(url)
    assert isinstance(body, dict)
    return status, cast("dict[str, object]", body)


def fetch_items(url: str) -> tuple[int, list[dict[str, object]]]:
    """Return the status and JSON array body for a GET of url."""
    status, body = fetch_json(url)
    assert isinstance(body, list)
    return status, cast("list[dict[str, object]]", body)


def test_health_reports_currency(base_url: str) -> None:
    """Health reports the configured currency."""
    assert fetch(base_url + "/health") == (200, {"currency": "EUR", "status": "ok"})


def test_items_and_single_item(base_url: str) -> None:
    """Items are listed and fetched individually."""
    status, items = fetch_items(base_url + "/items")
    assert status == OK
    assert [item["sku"] for item in items] == ["bolt-m6", "nut-m6", "washer-m6"]
    assert fetch(base_url + "/items/nut-m6") == (
        200,
        {"name": "Nut M6", "price_cents": 20, "sku": "nut-m6"},
    )


def test_quote_uses_config(base_url: str) -> None:
    """Quotes use the configured tax."""
    status, body = fetch(base_url + "/quote?sku=bolt-m6&qty=10")
    assert status == OK
    assert (body["net_cents"], body["tax_cents"], body["total_cents"]) == (450, 45, 495)


def test_errors_are_json(base_url: str) -> None:
    """Errors are reported as JSON."""
    assert fetch(base_url + "/items/ghost") == (404, {"error": "unknown sku ghost"})
    assert fetch(base_url + "/nothing") == (404, {"error": "not found"})
    status, body = fetch(base_url + "/quote?sku=nut-m6&qty=0")
    assert (status, body["error"]) == (400, "quantity must be at least 1")
    status, body = fetch(base_url + "/quote")
    assert status == BAD_REQUEST
