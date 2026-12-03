# Copyright 2026 devhusdk
"""Loopback JSON server over the catalog."""

import json
from dataclasses import asdict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import override
from urllib.parse import parse_qs, urlparse

from ledger.core.catalog import Catalog, UnknownSkuError


def make_server(catalog: Catalog, port: int = 0) -> ThreadingHTTPServer:
    """Return a loopback server for catalog on port; 0 picks a free port."""

    class Handler(BaseHTTPRequestHandler):
        """Request handler for the catalog JSON API."""

        @override
        def log_message(self, *args: object, **kwargs: object) -> None:
            """Discard request logging."""

        def reply(self, status: int, payload: object) -> None:
            """Send payload as a JSON response."""
            body = json.dumps(payload, sort_keys=True).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self) -> None:
            url = urlparse(self.path)
            query = parse_qs(url.query)
            try:
                if url.path == "/health":
                    self.reply(
                        200, {"status": "ok", "currency": catalog.config.currency}
                    )
                elif url.path == "/items":
                    self.reply(200, [asdict(item) for item in catalog.items()])
                elif url.path.startswith("/items/"):
                    self.reply(
                        200, asdict(catalog.get(url.path.removeprefix("/items/")))
                    )
                elif url.path == "/quote":
                    quantity = int(query.get("qty", ["1"])[0])
                    self.reply(200, catalog.quote(query["sku"][0], quantity))
                else:
                    self.reply(404, {"error": "not found"})
            except UnknownSkuError as error:
                self.reply(404, {"error": f"unknown sku {error.args[0]}"})
            except (KeyError, ValueError) as error:
                self.reply(400, {"error": str(error)})

    return ThreadingHTTPServer(("127.0.0.1", port), Handler)
