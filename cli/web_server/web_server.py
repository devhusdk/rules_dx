"""Serves one staged browser directory over loopback only."""

import argparse
import contextlib
import http.server
import ipaddress
import json
import os
import socket
import socketserver
import sys
import urllib.parse
from collections.abc import Sequence
from pathlib import Path
from typing import cast, override

_MEDIA_TYPES = {
    "html": "text/html; charset=utf-8",
    "css": "text/css; charset=utf-8",
    "js": "text/javascript; charset=utf-8",
    "mjs": "text/javascript; charset=utf-8",
    "json": "application/json",
    "map": "application/json",
    "wasm": "application/wasm",
    "svg": "image/svg+xml",
    "png": "image/png",
    "gif": "image/gif",
    "jpg": "image/jpeg",
    "jpeg": "image/jpeg",
    "ico": "image/x-icon",
    "webp": "image/webp",
    "woff": "font/woff",
    "woff2": "font/woff2",
    "ttf": "font/ttf",
    "otf": "font/otf",
    "txt": "text/plain; charset=utf-8",
    "md": "text/plain; charset=utf-8",
}

_ISOLATION_HEADERS = (
    ("Cross-Origin-Opener-Policy", "same-origin"),
    ("Cross-Origin-Embedder-Policy", "require-corp"),
)

_FORBIDDEN = ("\\", ":", "\0")

_MAX_PORT = 65535

_READY = "dx-web-serve ready url=http://{authority}/ root={root}"


def media_type(name: str) -> str:
    """Return the served media type for one file name."""
    _, dot, extension = name.rpartition(".")
    if not dot:
        return "application/octet-stream"
    return _MEDIA_TYPES.get(extension.lower(), "application/octet-stream")


def parse_header(text: str) -> tuple[str, str]:
    """Split one Name: value header, or raise ValueError."""
    name, colon, value = text.partition(":")
    if not colon or not name.strip() or ":" in name:
        msg = "malformed header " + repr(text)
        raise ValueError(msg)
    return name.strip(), value.strip()


def is_loopback(host: str) -> bool:
    """Report whether one host is a loopback IP literal."""
    try:
        address = ipaddress.ip_address(host)
    except ValueError:
        return False
    return address.is_loopback


def _absolute(path: Path) -> str:
    """Return the absolute, normalized path without resolving symlinks."""
    return os.path.normpath(Path.cwd() / path)


def _split_target(target: str) -> tuple[str, str]:
    """Split one request target into its raw path and ?query, dropping any fragment."""
    path, mark, query = target.split("#", 1)[0].partition("?")
    return path, mark + query


def _under_root(root: str, path: str) -> Path | None:
    """Map one raw request path to a path under root, or None."""
    decoded = urllib.parse.unquote(path)
    if not decoded.startswith("/"):
        return None
    parts = [part for part in decoded.split("/") if part not in ("", ".")]
    for part in parts:
        if part == ".." or any(char in part for char in _FORBIDDEN):
            return None
    candidate = Path(root)
    for part in parts:
        candidate /= part
    base = _absolute(Path(root))
    full = _absolute(candidate)
    if os.path.splitdrive(full)[0] != os.path.splitdrive(base)[0]:
        return None
    if os.path.commonpath([base, full]) != base:
        return None
    return candidate


def slash_redirect(root: str, target: str) -> str | None:
    """Return the slash form of a target naming a directory without one, or None."""
    path, query = _split_target(target)
    if path.endswith("/"):
        return None
    candidate = _under_root(root, path)
    if candidate is None or not candidate.is_dir():
        return None
    return "/" + path.lstrip("/") + "/" + query


def resolve(root: str, target: str) -> str | None:
    """Map one request target to a file under root, or None."""
    candidate = _under_root(root, _split_target(target)[0])
    if candidate is None:
        return None
    if candidate.is_dir():
        candidate /= "index.html"
    if not candidate.is_file():
        return None
    return str(candidate)


class Handler(http.server.BaseHTTPRequestHandler):
    """Serves staged files with pinned media types and configured headers."""

    server_version = "DxWebServe/1"

    @property
    def _dx(self) -> "Server":
        """The server this handler runs under."""
        return cast("Server", self.server)

    def _silent(self, *_args: object, **_kwargs: object) -> None:
        """Discard request logging."""
        return

    log_message = _silent

    def _reply(self, status: int, kind: str, body: str | bytes) -> None:
        data = body if isinstance(body, bytes) else body.encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        for name, value in self._dx.dx_headers:
            self.send_header(name, value)
        if self._dx.dx_isolated:
            for name, value in _ISOLATION_HEADERS:
                self.send_header(name, value)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(data)

    def _redirect(self, location: str) -> None:
        self.send_response(302)
        self.send_header("Location", location)
        self.send_header("Content-Length", "0")
        for name, value in self._dx.dx_headers:
            self.send_header(name, value)
        self.end_headers()

    def _serve(self) -> None:
        location = slash_redirect(self._dx.dx_root, self.path)
        if location is not None:
            self._redirect(location)
            return
        file = resolve(self._dx.dx_root, self.path)
        if file is None:
            self._reply(404, "text/plain; charset=utf-8", "Not Found")
            return
        try:
            body = Path(file).read_bytes()
        except OSError:
            self._reply(404, "text/plain; charset=utf-8", "Not Found")
            return
        self._reply(200, media_type(file), body)

    def do_GET(self) -> None:
        """Serve one GET request."""
        self._serve()

    def do_HEAD(self) -> None:
        """Serve one HEAD request."""
        self._serve()

    def _reject(self) -> None:
        """Reject one non-read request."""
        self.send_response(405)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Allow", "GET, HEAD")
        self.send_header("Content-Length", "18")
        for name, value in self._dx.dx_headers:
            self.send_header(name, value)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(b"Method Not Allowed")

    def do_POST(self) -> None:
        """Reject one POST request."""
        self._reject()

    def do_PUT(self) -> None:
        """Reject one PUT request."""
        self._reject()

    def do_DELETE(self) -> None:
        """Reject one DELETE request."""
        self._reject()

    @override
    def handle_one_request(self) -> None:
        """Handle one request, closing the connection on a transport error."""
        try:
            super().handle_one_request()
        except (ConnectionError, ValueError):
            self.close_connection = True


class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    """Exits promptly; worker threads never outlive the process."""

    daemon_threads = True
    allow_reuse_address = os.name != "nt"
    dx_root = ""
    dx_headers: Sequence[tuple[str, str]] = ()
    dx_isolated = False


class Server6(Server):
    """Serves over IPv6 loopback."""

    address_family = socket.AF_INET6


def make_server(host: str, port: int) -> Server:
    """Return a server bound to host and port, over IPv6 for an IPv6 literal."""
    server_class = Server6 if ":" in host else Server
    return server_class((host, port), Handler)


def check_manifest(root: str) -> str | None:
    """Fail when a staged Wasm manifest names files the directory lacks."""
    manifest = Path(root) / "manifest.json"
    if not manifest.is_file():
        return None
    try:
        with manifest.open(encoding="utf-8") as handle:
            described = json.load(handle)
    except (OSError, ValueError) as error:
        return "unreadable manifest.json: " + str(error)
    if not isinstance(described, dict) or not (
        "entry" in described or "wasm" in described
    ):
        return None
    for key in ("entry", "wasm"):
        name = described.get(key)
        if not name or not (Path(root) / name).is_file():
            return "missing " + str(name or key)
    return None


def parse_args(argv: Sequence[str]) -> argparse.Namespace:
    """Parse one server invocation."""
    parser = argparse.ArgumentParser(prog="dx-web-serve")
    root = os.environ.get("DX_WEB_ROOT")
    parser.add_argument("--root", default=root, required=root is None)
    parser.add_argument("--port", type=int, default=8000)
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--header", action="append", default=[])
    parser.add_argument("--cross-origin-isolated", action="store_true")
    return parser.parse_args(argv)


def _usage_error(root: str, host: str, port: int) -> str | None:
    """Return why the arguments cannot be served, or None when they can."""
    if not Path(root).is_dir():
        return "no directory " + root
    if not (Path(root) / "index.html").is_file():
        return "no index.html in " + root
    missing = check_manifest(root)
    if missing is not None:
        return missing
    if port < 0 or port > _MAX_PORT:
        return "bad port " + str(port)
    if not is_loopback(host):
        return "refuses non-loopback host " + host
    return None


def _fail(message: str) -> None:
    """Write one dx-web-serve error line to stderr."""
    sys.stderr.write("dx-web-serve: error: " + message + "\n")


def run(argv: Sequence[str] | None = None) -> int:
    """Serve until interrupted, returning the process exit code."""
    args = parse_args(sys.argv[1:] if argv is None else argv)
    root = args.root
    usage_error = _usage_error(args.root, args.host, args.port)
    if usage_error is not None:
        _fail(usage_error)
        return 2
    try:
        headers = [parse_header(text) for text in args.header]
    except ValueError as error:
        _fail(str(error))
        return 2
    try:
        server = make_server(args.host, args.port)
    except OSError as error:
        _fail("cannot bind " + args.host + ": " + str(args.port) + ": " + str(error))
        return 1
    server.dx_root = root
    server.dx_headers = headers
    server.dx_isolated = args.cross_origin_isolated
    port = server.server_address[1]
    host = "[" + args.host + "]" if ":" in args.host else args.host
    sys.stdout.write(_READY.format(authority=host + ":" + str(port), root=root) + "\n")
    sys.stdout.flush()
    with contextlib.suppress(KeyboardInterrupt):
        server.serve_forever()
    server.server_close()
    return 0


if __name__ == "__main__":
    sys.exit(run())
