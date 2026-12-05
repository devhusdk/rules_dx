"""python-geohash is sdist-only; importing _geohash proves the C extension was built."""

import hashlib
import struct
import sys
import sysconfig
from pathlib import Path

import _geohash
import geohash

PE32_PLUS_MAGIC = 0x20B
COORDINATE_TOLERANCE = 1e-6


def pe_imports(data: bytes) -> list[str]:
    """Names from the PE import directory, the list dumpbin /dependents prints."""
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    assert data[pe : pe + 4] == b"PE\0\0"
    nsections, _, _, _, opt_size = struct.unpack_from("<HIIIH", data, pe + 6)
    opt = pe + 24
    magic = struct.unpack_from("<H", data, opt)[0]
    dirs = opt + (112 if magic == PE32_PLUS_MAGIC else 96)
    rva = struct.unpack_from("<I", data, dirs + 8)[0]
    sections: list[tuple[int, int, int]] = []
    for i in range(nsections):
        _, vsize, va, rawsize, raw = struct.unpack_from(
            "<8sIIII", data, opt + opt_size + 40 * i
        )
        sections.append((va, max(vsize, rawsize), raw))

    def offset(r: int) -> int:
        for va, size, raw in sections:
            if va <= r < va + size:
                return r - va + raw
        msg = f"rva {r:#x} is in no section"
        raise AssertionError(msg)

    names = []
    entry = offset(rva)
    while True:
        name_rva = struct.unpack_from("<I", data, entry + 12)[0]
        if name_rva == 0:
            return sorted(names)
        start = offset(name_rva)
        names.append(data[start : data.index(b"\0", start)].decode().lower())
        entry += 20


def test_extension_is_compiled() -> None:
    """The extension file carries the interpreter extension suffix."""
    path = _geohash.__file__
    assert path is not None
    assert path.endswith(sysconfig.get_config_var("EXT_SUFFIX"))


def test_windows_extension_imports() -> None:
    """The Windows extension imports the Python and C runtime DLLs."""
    if sys.platform != "win32":
        return
    path = _geohash.__file__
    assert path is not None
    data = Path(path).read_bytes()
    dlls = pe_imports(data)
    sys.stdout.write(f"pyd {path}\n")
    sys.stdout.write(f"pyd sha256 {hashlib.sha256(data).hexdigest()}\n")
    sys.stdout.write(f"ext suffix {sysconfig.get_config_var('EXT_SUFFIX')}\n")
    sys.stdout.write(f"python compiler {sys.version}\n")
    sys.stdout.write(f"imports {dlls}\n")
    assert any(d.startswith("python3") for d in dlls)
    assert "vcruntime140.dll" in dlls


def test_round_trip() -> None:
    """Encoding then decoding is accurate to the precision used."""
    encoded = geohash.encode(37.7749, -122.4194, precision=12)
    lat, lon = geohash.decode(encoded)
    assert abs(lat - 37.7749) < COORDINATE_TOLERANCE
    assert abs(lon + 122.4194) < COORDINATE_TOLERANCE


if __name__ == "__main__":
    test_extension_is_compiled()
    test_windows_extension_imports()
    test_round_trip()
