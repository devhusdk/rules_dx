"""Tests request resolution for the staged web server."""

import http.client
import ipaddress
import queue
import re
import socket
import subprocess
import sys
import threading
from pathlib import Path

import pytest
import web_server

NOT_FOUND = http.HTTPStatus.NOT_FOUND
UNSPECIFIED_IPV4 = str(ipaddress.IPv4Address(0))
USAGE_EXIT_CODE = 2


OUTSIDE_ROOT_TARGETS = [
    "/../secret.txt",
    "/%2e%2e/secret.txt",
    "/%2e%2e%2fsecret.txt",
    "/assets/%2e%2e/%2e%2e/secret.txt",
    "/%43:%5cWindows%5cwin.ini",
    "/C:/Windows/win.ini",
    "/C:%5cWindows%5cwin.ini",
    "/%5cWindows%5cwin.ini",
    "/%5c%5cserver%5cshare%5cfile",
    "/..%5csecret.txt",
    "/assets%5c..%5c..%5csecret.txt",
    "/app.js:stream",
    "/index.html%00.txt",
    "relative",
]
LOOPBACK_CASES = [
    ("127.0.0.1", True),
    ("127.5.6.7", True),
    ("::1", True),
    ("127.example.com", False),
    ("127.", False),
    ("localhost", False),
    (UNSPECIFIED_IPV4, False),
    ("::", False),
    ("::ffff:10.0.0.1", False),
    ("", False),
]
NON_LOOPBACK_HOSTS = [
    "::",
    "2001:db8::1",
    UNSPECIFIED_IPV4,
    "::ffff:10.0.0.1",
    "127.example.com",
]


def stage(tmp_path: Path) -> tuple[Path, str]:
    """Stage a served root next to a secret file outside it."""
    root = tmp_path / "root"
    (root / "assets").mkdir(parents=True)
    (root / "index.html").write_text("home", encoding="utf-8")
    (root / "assets" / "app.js").write_text("js", encoding="utf-8")
    (root / "my file.txt").write_text("spaced", encoding="utf-8")
    (tmp_path / "secret.txt").write_text("secret", encoding="utf-8")
    return tmp_path, str(root)


def _exchange(
    port: int, target: str, method: str = "GET"
) -> tuple[int, str | None, bytes]:
    """Return the status, Location header and body of one request."""
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    conn.putrequest(method, target, skip_host=False)
    conn.endheaders()
    response = conn.getresponse()
    body = response.read()
    conn.close()
    return response.status, response.getheader("Location"), body


def _get(port: int, target: str) -> tuple[int, bytes]:
    """Return the status and body of one GET request."""
    status, _, body = _exchange(port, target)
    return status, body


def _ipv6_loopback() -> bool:
    if not socket.has_ipv6:
        return False
    try:
        with socket.socket(socket.AF_INET6, socket.SOCK_STREAM) as probe:
            probe.bind(("::1", 0))
    except OSError:
        return False
    return True


needs_ipv6 = pytest.mark.skipif(
    not _ipv6_loopback(), reason="no IPv6 loopback on this host"
)


# Why: a piped stderr that nobody reads stalls the server once it fills, so serving tests pass None and pytest captures it.
def _launch(root: str, host: str, stderr: int | None) -> subprocess.Popen[str]:
    """Start the server as a subprocess on an ephemeral port."""
    return subprocess.Popen(
        [
            getattr(sys, "_base_executable", None) or sys.executable,
            web_server.__file__,
            "--root",
            root,
            "--host",
            host,
            "--port",
            "0",
        ],
        stdout=subprocess.PIPE,
        stderr=stderr,
        text=True,
    )


def _request(host: str, port: int, method: str) -> tuple[int, bytes]:
    """Return the status and body of one request to the server."""
    conn = http.client.HTTPConnection(host, port, timeout=10)
    conn.request(method, "/")
    response = conn.getresponse()
    body = response.read()
    conn.close()
    return response.status, body


def _stop(process: subprocess.Popen[str]) -> None:
    """Stop the server subprocess and close its pipes."""
    process.terminate()
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()
    if process.stdout is not None:
        process.stdout.close()
    if process.stderr is not None:
        process.stderr.close()


def _ready_line(process: subprocess.Popen[str], timeout: int = 20) -> str:
    """Return the first stdout line of the server within the timeout."""
    stdout = process.stdout
    assert stdout is not None
    lines: queue.Queue[str] = queue.Queue()
    threading.Thread(target=lambda: lines.put(stdout.readline()), daemon=True).start()
    try:
        return lines.get(timeout=timeout)
    except queue.Empty:
        msg = f"no ready line within {timeout} s"
        raise AssertionError(msg) from None


def _listening_inodes(port: int) -> set[str] | None:
    """Return the socket inodes listening on the port, or None without procfs."""
    inodes: set[str] = set()
    tables = [
        table
        for table in (Path("/proc/net/tcp"), Path("/proc/net/tcp6"))
        if table.exists()
    ]
    if not tables:
        return None
    for table in tables:
        with table.open(encoding="utf-8") as rows:
            next(rows, None)
            for row in rows:
                fields = row.split()
                local, state, inode = fields[1], fields[3], fields[9]
                if state == "0A" and int(local.rsplit(":", 1)[1], 16) == port:
                    inodes.add(inode)
    return inodes


def _assert_port_released(listener: set[str] | None, port: int) -> None:
    """Assert the sockets that listened on the port are gone."""
    if listener is None:
        return
    remaining = _listening_inodes(port)
    assert remaining is not None
    assert not listener & remaining


def _resolved(root: str, target: str) -> str:
    """Return the file the target resolves to, which must exist."""
    resolved = web_server.resolve(root, target)
    assert resolved is not None
    return resolved


class TestWebServer:
    """Request resolution and launch behaviour of the staged web server."""

    @pytest.fixture(autouse=True)
    def _staged(self, tmp_path: Path) -> None:
        """Stage a served root in a temporary directory."""
        self.tmp_path, self.root = stage(tmp_path)

    def test_serves_declared_files(self) -> None:
        """Check serves declared files."""
        root = self.root
        assert _resolved(root, "/").endswith("index.html")
        assert _resolved(root, "/assets/app.js").endswith("app.js")
        assert _resolved(root, "/my%20file.txt").endswith("my file.txt")
        assert _resolved(root, "/assets/app.js?x=1#y").endswith("app.js")

    def test_rejects_outside_root(self) -> None:
        """Check rejects outside root."""
        for target in OUTSIDE_ROOT_TARGETS:
            assert web_server.resolve(self.root, target) is None

    def test_rejects_absolute_path_on_posix(self) -> None:
        """Check rejects absolute path on posix."""
        secret = str(self.tmp_path / "secret.txt")
        assert web_server.resolve(self.root, "//" + secret) is None

    def _serve_in_thread(self) -> web_server.Server:
        """Start an in-process server on the staged root and an ephemeral port."""
        server = web_server.Server(("127.0.0.1", 0), web_server.Handler)
        server.dx_root = self.root
        server.dx_headers = []
        server.dx_isolated = False
        threading.Thread(target=server.serve_forever, daemon=True).start()
        return server

    def test_http_refuses_outside_root(self) -> None:
        """Check http refuses outside root."""
        server = self._serve_in_thread()
        try:
            port = server.server_address[1]
            assert _get(port, "/assets/app.js") == (200, b"js")
            assert _get(port, "/%43:%5cWindows%5cwin.ini")[0] == NOT_FOUND
            assert _get(port, "/..%5csecret.txt")[0] == NOT_FOUND
            assert _get(port, "/%2e%2e/secret.txt")[0] == NOT_FOUND
        finally:
            server.shutdown()
            server.server_close()

    def test_slash_redirect_names_directories_only(self) -> None:
        """Check slash redirect names directories only."""
        guide = Path(self.root) / "guide"
        guide.mkdir()
        (guide / "index.html").write_text("guide", encoding="utf-8")
        for target, location in [
            ("/guide", "/guide/"),
            ("/guide?q=1#top", "/guide/?q=1"),
            ("//guide", "/guide/"),
            ("/assets", "/assets/"),
        ]:
            assert web_server.slash_redirect(self.root, target) == location, target
        for target in [
            "/",
            "/guide/",
            "/assets/app.js",
            "/missing",
            "/%2e%2e",
            *OUTSIDE_ROOT_TARGETS,
        ]:
            assert web_server.slash_redirect(self.root, target) is None, target

    def test_http_redirects_a_directory_to_its_slash_form(self) -> None:
        """Check http redirects a directory to its slash form."""
        guide = Path(self.root) / "guide"
        guide.mkdir()
        (guide / "index.html").write_text("guide", encoding="utf-8")
        server = self._serve_in_thread()
        try:
            port = server.server_address[1]
            for method in ["GET", "HEAD"]:
                assert _exchange(port, "/guide?q=1", method) == (
                    http.HTTPStatus.FOUND,
                    "/guide/?q=1",
                    b"",
                ), method
            assert _get(port, "/guide/") == (200, b"guide")
            assert _get(port, "/") == (200, b"home")
        finally:
            server.shutdown()
            server.server_close()

    @needs_ipv6
    def test_launch_serves_on_ipv6_loopback(self) -> None:
        """Check launch serves on ipv6 loopback."""
        process = _launch(self.root, "::1", None)
        try:
            ready = _ready_line(process)
            match = re.match(r"dx-web-serve ready url=http://\[::1\]:(\d+)/ ", ready)
            assert match, ready
            port = int(match.group(1))
            assert port != 0
            listener = _listening_inodes(port)
            assert listener != set()
            assert _request("::1", port, "GET") == (200, b"home")
            assert _request("::1", port, "HEAD") == (200, b"")
        finally:
            _stop(process)
        assert process.returncode is not None
        _assert_port_released(listener, port)

    def test_launch_serves_on_ipv4_loopback(self) -> None:
        """Check launch serves on ipv4 loopback."""
        process = _launch(self.root, "127.0.0.1", None)
        try:
            ready = _ready_line(process)
            match = re.match(
                r"dx-web-serve ready url=http://127\.0\.0\.1:(\d+)/ ", ready
            )
            assert match, ready
            port = int(match.group(1))
            listener = _listening_inodes(port)
            assert listener != set()
            assert _request("127.0.0.1", port, "GET") == (200, b"home")
        finally:
            _stop(process)
        assert process.returncode is not None
        _assert_port_released(listener, port)

    def test_is_loopback(self) -> None:
        """Check is loopback."""
        for host, expected in LOOPBACK_CASES:
            assert web_server.is_loopback(host) is expected

    def test_launch_refuses_non_loopback(self) -> None:
        """Check launch refuses non loopback."""
        for host in NON_LOOPBACK_HOSTS:
            process = _launch(self.root, host, subprocess.PIPE)
            try:
                _, error = process.communicate(timeout=20)
            finally:
                _stop(process)
            assert process.returncode == USAGE_EXIT_CODE
            assert "refuses non-loopback host" in error
