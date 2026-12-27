"""Regenerate checked-in artifact metadata."""

import base64
import gzip
import hashlib
import http.client
import json
import lzma
import os
import pathlib
import re
import shutil
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import urllib.parse
import urllib.request
import zipfile
from collections.abc import Sequence
from concurrent.futures import ThreadPoolExecutor
from typing import IO, Any, Literal, NamedTuple

type Json = str | float | bool | list[Json] | dict[str, Json] | None
type Spec = dict[str, Any]
type Member = dict[str, str | int | bool]
type AbiFloor = dict[str, str | None]

FETCH_RETRIES = 3
FETCH_STALL_SECONDS = 30
FETCH_BACKOFF_SECONDS = 2
FETCH_CHUNK = 65536
COLLECT_WORKERS = 8
FETCH_ERRORS = (OSError, http.client.HTTPException, ValueError)

TLNET = "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final"
TLPDB_URL = TLNET + "/tlpkg/texlive.tlpdb.xz"


def source_dir() -> pathlib.Path:
    """Return the directory of pins.json and of the lock written next to it.

    Returns
    -------
    pathlib.Path
        The workspace copy under ``bazel run``, else ``DX_ARTIFACTS_DIR``, else this
        file's directory.

    """
    workspace = os.environ.get("BUILD_WORKSPACE_DIRECTORY")
    if workspace is not None and workspace != "":
        return pathlib.Path(workspace) / "core" / "quality" / "artifacts"
    return pathlib.Path(
        os.environ.get("DX_ARTIFACTS_DIR") or pathlib.Path(__file__).resolve().parent
    )


PINS_PATH = source_dir() / "pins.json"
LOCK_NAME = "tools.lock.json"

ZIP_CREATE_UNIX = 3

ELF_MAGIC = b"\x7fELF"
ELF_CLASS_32 = 1
ELF_CLASS_64 = 2
ELF_LITTLE_ENDIAN = 1
ELF_BIG_ENDIAN = 2
ET_DYN = 3
PT_LOAD = 1
PT_DYNAMIC = 2
PT_INTERP = 3
PT_NOTE = 4
DT_NULL = 0
DT_NEEDED = 1
DT_STRTAB = 5
DT_VERDEF = 0x6FFFFFFC
DT_VERDEFNUM = 0x6FFFFFFD
DT_VERNEED = 0x6FFFFFFE
DT_VERNEEDNUM = 0x6FFFFFFF
VER_FLG_WEAK = 0x2
GLIBC_ABI_VERSIONS = {"GLIBC_ABI_DT_RELR": "GLIBC_2.36"}
NT_GNU_ABI_TAG = 1
ELF_ABI_OS_LINUX = 0
ELF_NOTE_HEADER = 12
ELF_ABI_NOTE_MIN = 16
ELF_ABI_PARTS = 3
ELF_NOTE_ALIGN = 4

PE_HEADER_SIZE = 0x40
PE_OFFSET_FIELD = slice(0x3C, 0x40)
COFF_HEADER_SIZE = 6

SHA256_PARTS_BSD = 4
SHA256_PARTS_GNU = 2
TLPDB_NAME_PREFIX = "name "
TLPDB_CHECKSUM_PREFIX = "containerchecksum "

GITHUB_ASSET_URL = re.compile(
    r"https://github\.com/([^/]+/[^/]+)/releases/download/(.+)/([^/]+)"
)
GITHUB_RELEASE_URL = "https://api.github.com/repos/%s/releases/tags/%s"
GITHUB_DIGEST_SOURCE = "GitHub release asset digest (sha256)"
NPM_ASSET_URL = re.compile(r"https://registry\.npmjs\.org/(.+)/-/[^/]+")
NPM_VERSION_URL = "https://registry.npmjs.org/%s/%s"


def expand(value: Json, version: str) -> Json:
    """Replace every {version} in a pins.json value.

    Parameters
    ----------
    value : Json
        A pins.json value, expanded recursively through lists and objects.
    version : str
        The version substituted for each ``{version}`` placeholder.

    Returns
    -------
    Json
        The value with every placeholder replaced.

    """
    if isinstance(value, str):
        return value.replace("{version}", version)
    if isinstance(value, list):
        return [expand(item, version) for item in value]
    if isinstance(value, dict):
        return {key: expand(item, version) for key, item in value.items()}
    return value


def load_tools(path: pathlib.Path = PINS_PATH) -> dict[str, Spec]:
    """Return the per-tool specs of pins.json with {version} expanded.

    Parameters
    ----------
    path : pathlib.Path
        The pins.json file to read.

    Returns
    -------
    dict[str, Spec]
        One spec per tool name.

    """
    with path.open(encoding="utf-8") as handle:
        pins = json.load(handle)["tools"]
    tools: dict[str, Spec] = {}
    for name, entry in pins.items():
        version = entry["version"]
        spec = {"upstream_version": version}
        for key, value in entry.items():
            if key == "version":
                continue
            spec["platforms" if key == "cells" else key] = expand(value, version)
        tools[name] = spec
    return tools


TOOLS: dict[str, Spec] = load_tools()


def require_tool(name: str) -> str:
    """Return the PATH location of a maintainer tool or exit.

    Parameters
    ----------
    name : str
        The executable name to look up.

    Returns
    -------
    str
        The resolved executable path.

    """
    found = shutil.which(name)
    if found is not None:
        return found
    sys.exit(f"update: required maintainer tool {name!r} not found on PATH")


def _run(argv: Sequence[str]) -> str:
    process = subprocess.run(argv, capture_output=True, text=True, check=False)
    if process.returncode != 0:
        sys.exit(f"update: {' '.join(argv)} failed:\n{process.stderr}")
    return process.stdout


def _fetch_once(url: str, path: pathlib.Path) -> None:
    location = url.removeprefix("https://")
    if location == url:
        msg = f"refusing non-https fetch for {url!r}"
        raise ValueError(msg)
    headers = {"User-Agent": "rules_dx-artifact-update"}
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN", "")
    if token and location.startswith("api.github.com/"):
        headers["Authorization"] = f"Bearer {token}"
    with (
        urllib.request.urlopen(
            urllib.request.Request(f"https://{location}", headers=headers),
            timeout=FETCH_STALL_SECONDS,
        ) as response,
        path.open("wb") as out,
    ):
        written = 0
        for chunk in iter(lambda: response.read(FETCH_CHUNK), b""):
            out.write(chunk)
            written += len(chunk)
        expected = response.headers.get("Content-Length")
    if expected is not None and written != int(expected):
        msg = f"short body: got {written} of {expected} bytes"
        raise OSError(msg)


def download(url: str, path: pathlib.Path) -> None:
    """Fetch one https URL into a file, retrying transient failures.

    Parameters
    ----------
    url : str
        The https URL to fetch.
    path : pathlib.Path
        The file the body is written to.

    Returns
    -------
    None

    """
    scheme = urllib.parse.urlparse(url).scheme
    if scheme != "https":
        sys.exit(f"update: refusing non-https fetch for {url!r}")
    last_error = None
    for attempt in range(1, FETCH_RETRIES + 1):
        try:
            _fetch_once(url, path)
        except FETCH_ERRORS as error:
            last_error = error
            sys.stderr.write(
                f"update: attempt {attempt} of {FETCH_RETRIES} failed for {url!r}: "
                f"{error!r}\n"
            )
            sys.stderr.flush()
            if attempt < FETCH_RETRIES:
                time.sleep(FETCH_BACKOFF_SECONDS * attempt)
        else:
            return
    sys.exit(
        f"update: download failed after {FETCH_RETRIES} attempts for {url!r}: "
        f"{last_error}"
    )


def _sha256(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(FETCH_CHUNK), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _check_member_name(asset: str, name: str) -> None:
    """Stop on any archive member name that could escape the work directory.

    Parameters
    ----------
    asset : str
        The archive name used in the failure message.
    name : str
        The member name to validate.

    Returns
    -------
    None

    """
    reason: str | None = None
    if not name:
        reason = "empty name"
    elif name.startswith("/") or re.match(r"^[A-Za-z]:", name):
        reason = "absolute path"
    elif "\\" in name:
        reason = "backslash in name"
    elif ".." in pathlib.PurePosixPath(name).parts:
        reason = "parent directory component"
    if reason:
        sys.exit(f"update: {asset} member {name!r}: {reason}")


def _check_duplicate(asset: str, name: str, seen: set[str]) -> None:
    key = os.path.normpath(name)
    if key in seen:
        sys.exit(f"update: {asset} member {name!r}: duplicate name")
    seen.add(key)


def _stream_executable(
    workdir: pathlib.Path, executable: str, source: IO[bytes]
) -> tuple[pathlib.Path, str]:
    """Copy the executable's bytes to workdir and return (path, sha256).

    Parameters
    ----------
    workdir : pathlib.Path
        The directory the executable is written under.
    executable : str
        The archive-relative executable path.
    source : IO[bytes]
        The open archive member.

    Returns
    -------
    tuple[pathlib.Path, str]
        The written file and its sha256.

    """
    exe_path = workdir / executable
    exe_path.parent.mkdir(parents=True, exist_ok=True)
    digest = hashlib.sha256()
    with exe_path.open("wb") as out:
        for chunk in iter(lambda: source.read(FETCH_CHUNK), b""):
            digest.update(chunk)
            out.write(chunk)
    return exe_path, digest.hexdigest()


TAR_READ_MODES: dict[str, Literal["r:gz", "r:xz"]] = {
    "tar.gz": "r:gz",
    "tar.xz": "r:xz",
}


def tar_members(
    asset_path: pathlib.Path,
    workdir: pathlib.Path,
    executable: str,
    kind: str = "tar.gz",
    links: str = "error",
) -> tuple[list[Member], pathlib.Path, str]:
    """List a tar archive's members and extract only its executable.

    Parameters
    ----------
    asset_path : pathlib.Path
        The downloaded archive.
    workdir : pathlib.Path
        The directory the executable is written under.
    executable : str
        The archive-relative executable path.
    kind : str
        The archive format, a key of ``TAR_READ_MODES``.
    links : str
        ``skip`` to ignore links, anything else to reject them.

    Returns
    -------
    tuple[list[Member], pathlib.Path, str]
        The member records, the extracted executable and its sha256.

    Raises
    ------
    RuntimeError
        If the executable has no readable content.

    """
    asset = asset_path.name
    members: list[Member] = []
    seen: set[str] = set()
    exe_member: tarfile.TarInfo | None = None
    with tarfile.open(asset_path, TAR_READ_MODES[kind]) as archive_file:
        for member in archive_file.getmembers():
            _check_member_name(asset, member.name)
            if member.issym() or member.islnk():
                if links != "skip":
                    sys.exit(f"update: {asset} member {member.name!r}: link")
                continue
            if member.isdev() or member.isfifo():
                sys.exit(f"update: {asset} member {member.name!r}: device or fifo")
            if not member.isdir():
                _check_duplicate(asset, member.name, seen)
            members.append(
                {
                    "name": member.name,
                    "size": member.size,
                    "mode": oct(member.mode),
                    "is_executable": bool(member.mode & 0o111) and member.isfile(),
                }
            )
            if os.path.normpath(member.name) == os.path.normpath(executable):
                exe_member = member
        if exe_member is None or not exe_member.isfile():
            sys.exit(
                f"update: {asset} member {executable!r}: missing or not a regular file"
            )
        source = archive_file.extractfile(exe_member)
        if source is None:
            msg = f"{asset} member {executable!r}: no readable content"
            raise RuntimeError(msg)
        exe_path, exe_digest = _stream_executable(workdir, executable, source)
    return members, exe_path, exe_digest


def zip_members(
    asset_path: pathlib.Path, workdir: pathlib.Path, executable: str
) -> tuple[list[Member], pathlib.Path, str]:
    """List a zip archive's members and extract only its executable.

    Parameters
    ----------
    asset_path : pathlib.Path
        The downloaded archive.
    workdir : pathlib.Path
        The directory the executable is written under.
    executable : str
        The archive-relative executable path.

    Returns
    -------
    tuple[list[Member], pathlib.Path, str]
        The member records, the extracted executable and its sha256.

    """
    asset = asset_path.name
    members: list[Member] = []
    seen: set[str] = set()
    exe_info: zipfile.ZipInfo | None = None
    with zipfile.ZipFile(asset_path) as archive_file:
        for info in archive_file.infolist():
            _check_member_name(asset, info.filename)
            unix_mode = (info.external_attr >> 16) & 0o177777
            if info.create_system == ZIP_CREATE_UNIX and stat.S_ISLNK(unix_mode):
                sys.exit(f"update: {asset} member {info.filename!r}: symlink")
            if not info.is_dir():
                _check_duplicate(asset, info.filename, seen)
            mode = (info.external_attr >> 16) & 0o777
            is_dir = info.is_dir()
            is_exe = (not is_dir) and (
                info.filename.endswith(".exe") or bool(mode & 0o111)
            )
            members.append(
                {
                    "name": info.filename,
                    "size": info.file_size,
                    "mode": oct(mode),
                    "is_executable": is_exe,
                }
            )
            if os.path.normpath(info.filename) == os.path.normpath(executable):
                exe_info = info
        if exe_info is None or exe_info.is_dir():
            sys.exit(
                f"update: {asset} member {executable!r}: missing or not a regular file"
            )
        with archive_file.open(exe_info) as source:
            exe_path, exe_digest = _stream_executable(workdir, executable, source)
    return members, exe_path, exe_digest


def _cstr(data: bytes, offset: int) -> str:
    return data[offset : data.index(b"\0", offset)].decode("ascii", "replace")


class ElfInfo(NamedTuple):
    """What the updater reads out of one ELF file.

    Attributes
    ----------
    e_type : int
        The ELF object type.
    interpreter : str | None
        The program interpreter, None for static files.
    needed : list[str]
        The DT_NEEDED library names.
    versions : list[str]
        The symbol version names the file defines or cannot start without.
    abi : str | None
        The GNU ABI tag, None when absent.

    """

    e_type: int
    interpreter: str | None
    needed: list[str]
    versions: list[str]
    abi: str | None


class _VersionTable(NamedTuple):
    tag: int
    count_tag: int
    header: str
    aux_at: int
    aux_header: str
    aux_count: int


_VERSION_TABLES = (
    _VersionTable(DT_VERNEED, DT_VERNEEDNUM, "HHIII", 3, "IHHII", 1),
    _VersionTable(DT_VERDEF, DT_VERDEFNUM, "HHHHIII", 5, "II", 3),
)

_Segment = tuple[int, int, int, int]


def _elf_format(path: pathlib.Path, data: bytes) -> tuple[bool, str, str]:
    valid_classes = (ELF_CLASS_32, ELF_CLASS_64)
    valid_data = (ELF_LITTLE_ENDIAN, ELF_BIG_ENDIAN)
    if (
        data[:4] != ELF_MAGIC
        or data[4] not in valid_classes
        or data[5] not in valid_data
    ):
        sys.exit(f"update: {path} is not an ELF file")
    wide = data[4] == ELF_CLASS_64
    end = "<" if data[5] == ELF_LITTLE_ENDIAN else ">"
    return wide, end, "Q" if wide else "I"


def _segments(data: bytes, end: str, word: str, *, wide: bool) -> list[_Segment]:
    phoff = struct.unpack_from(end + word, data, 32 if wide else 28)[0]
    phentsize, phnum = struct.unpack_from(end + "HH", data, 54 if wide else 42)
    segments: list[_Segment] = []
    for index in range(phnum):
        base = phoff + index * phentsize
        if wide:
            kind, _, offset, vaddr, _, filesz, _, _ = struct.unpack_from(
                end + "IIQQQQQQ", data, base
            )
        else:
            kind, offset, vaddr, _, filesz, _, _, _ = struct.unpack_from(
                end + "IIIIIIII", data, base
            )
        segments.append((kind, offset, vaddr, filesz))
    return segments


def _file_offset(path: pathlib.Path, segments: list[_Segment], vaddr: int) -> int:
    for kind, offset, start, filesz in segments:
        if kind == PT_LOAD and start <= vaddr < start + filesz:
            return offset + vaddr - start
    sys.exit(f"update: {path} has an address outside its load segments")


def _dynamic_entries(
    data: bytes, end: str, word: str, offset: int, filesz: int
) -> list[tuple[int, int]]:
    entries: list[tuple[int, int]] = []
    size = struct.calcsize(end + word)
    for pos in range(offset, offset + filesz, 2 * size):
        tag, value = struct.unpack_from(end + word + word, data, pos)
        if tag == DT_NULL:
            break
        entries.append((tag, value))
    return entries


def _abi_note(data: bytes, end: str, offset: int, filesz: int) -> str | None:
    abi = None
    pos, stop = offset, offset + filesz
    while pos + ELF_NOTE_HEADER <= stop:
        namesz, descsz, note_type = struct.unpack_from(end + "III", data, pos)
        name = data[pos + ELF_NOTE_HEADER : pos + ELF_NOTE_HEADER + namesz].rstrip(
            b"\0"
        )
        desc = pos + ELF_NOTE_HEADER + (namesz + 3) // ELF_NOTE_ALIGN * ELF_NOTE_ALIGN
        if (
            name == b"GNU"
            and note_type == NT_GNU_ABI_TAG
            and descsz >= ELF_ABI_NOTE_MIN
        ):
            system, *version = struct.unpack_from(end + "IIII", data, desc)
            if system == ELF_ABI_OS_LINUX:
                abi = ".".join(str(part) for part in version[:ELF_ABI_PARTS])
        pos = desc + (descsz + 3) // ELF_NOTE_ALIGN * ELF_NOTE_ALIGN
    return abi


class _Image(NamedTuple):
    data: bytes
    end: str


def _version_names(
    image: _Image, strtab: int, pos: int, count: int, table: _VersionTable
) -> list[str]:
    data, end = image
    names: list[str] = []
    for _ in range(count):
        fields = struct.unpack_from(end + table.header, data, pos)
        aux = pos + fields[table.aux_at]
        for _ in range(fields[table.aux_count]):
            values = struct.unpack_from(end + table.aux_header, data, aux)
            if table.tag != DT_VERNEED or not values[1] & VER_FLG_WEAK:
                names.append(_cstr(data, strtab + values[-2]))
            if not values[-1]:
                break
            aux += values[-1]
        if not fields[-1]:
            break
        pos += fields[-1]
    return names


def _scan_segments(
    data: bytes, end: str, word: str, segments: list[_Segment]
) -> tuple[str | None, list[tuple[int, int]], str | None]:
    interpreter = None
    dynamic: list[tuple[int, int]] = []
    abi = None
    for kind, offset, _, filesz in segments:
        if kind == PT_INTERP:
            interpreter = _cstr(data, offset)
        elif kind == PT_DYNAMIC:
            dynamic.extend(_dynamic_entries(data, end, word, offset, filesz))
        elif kind == PT_NOTE:
            note = _abi_note(data, end, offset, filesz)
            if note is not None:
                abi = note
    return interpreter, dynamic, abi


def read_elf(path: pathlib.Path) -> ElfInfo:
    """Read type, interpreter, needed libraries, symbol versions and ABI tag.

    Parameters
    ----------
    path : pathlib.Path
        The ELF file to parse.

    Returns
    -------
    ElfInfo
        What the file declares; exits when it is not an ELF file.

    """
    data = path.read_bytes()
    wide, end, word = _elf_format(path, data)
    e_type = struct.unpack_from(end + "H", data, 16)[0]
    segments = _segments(data, end, word, wide=wide)
    interpreter, dynamic, abi = _scan_segments(data, end, word, segments)

    tags: dict[int, int] = {}
    needed_offsets: list[int] = []
    for tag, value in dynamic:
        if tag == DT_NEEDED:
            needed_offsets.append(value)
        tags.setdefault(tag, value)
    needed: list[str] = []
    versions: list[str] = []
    if DT_STRTAB in tags:
        strtab = _file_offset(path, segments, tags[DT_STRTAB])
        needed = [_cstr(data, strtab + value) for value in needed_offsets]
        for table in _VERSION_TABLES:
            if table.tag not in tags:
                continue
            pos = _file_offset(path, segments, tags[table.tag])
            count = tags.get(table.count_tag, 0)
            versions.extend(
                _version_names(_Image(data, end), strtab, pos, count, table)
            )
    return ElfInfo(e_type, interpreter, needed, versions, abi)


def elf_linkage(path: pathlib.Path) -> tuple[str, str | None, list[str]]:
    """Classify an ELF file as dynamic, pie or static.

    Parameters
    ----------
    path : pathlib.Path
        The ELF file to inspect.

    Returns
    -------
    tuple[str, str | None, list[str]]
        The linkage, the interpreter and the sorted needed libraries.

    """
    info = read_elf(path)
    if info.interpreter is not None and info.interpreter != "":
        linkage = "dynamic"
    elif info.e_type == ET_DYN:
        linkage = "pie"
    else:
        linkage = "static"
    return linkage, info.interpreter, sorted(set(info.needed))


def _highest_version(versions: list[str], prefix: str) -> str | None:
    best = None
    for version in versions:
        if not version.startswith(prefix):
            continue
        text = version[len(prefix) :]
        if not re.fullmatch(r"[0-9]+(\.[0-9]+)*", text):
            continue
        key = tuple(int(part) for part in text.split("."))
        if best is None or key > best[0]:
            best = (key, text)
    return best[1] if best else None


def _glibc_versions(path: pathlib.Path, versions: list[str]) -> list[str]:
    known = [GLIBC_ABI_VERSIONS.get(version, version) for version in versions]
    for version in known:
        if version.startswith("GLIBC_ABI_"):
            sys.exit(
                f"update: {path} needs {version}; "
                "add the glibc release that brought it to GLIBC_ABI_VERSIONS"
            )
    return known


def abi_floor(path: pathlib.Path) -> AbiFloor:
    """Compute the kernel, libc and libstdc++ floor an ELF file needs.

    Parameters
    ----------
    path : pathlib.Path
        The ELF file to inspect.

    Returns
    -------
    AbiFloor
        The minimum version per runtime, None where it is not needed.

    """
    floor: AbiFloor = {"kernel": None, "libc": None, "libstdcxx": None}
    linkage, _, _ = elf_linkage(path)
    if linkage == "static":
        return floor
    info = read_elf(path)
    floor["libc"] = _highest_version(_glibc_versions(path, info.versions), "GLIBC_")
    floor["libstdcxx"] = _highest_version(info.versions, "GLIBCXX_")
    floor["kernel"] = info.abi
    return floor


STATIC_TOOLS = (
    "buf",
    "buildifier",
    "helm",
    "keep_sorted",
    "kubeconform",
    "lychee",
    "shfmt",
    "terraform",
    "typos",
)


def _native_bounds(tool: str) -> tuple[str, None, list[str], AbiFloor]:
    linkage = "static" if tool in STATIC_TOOLS else "dynamic"
    return linkage, None, [], {"kernel": None, "libc": None, "libstdcxx": None}


PE_MACHINES = {"x86_64": 0x8664, "arm64": 0xAA64}


def _pe_machine(path: pathlib.Path) -> int:
    """Return the COFF machine field of a PE file, or exit if it is not a PE.

    Parameters
    ----------
    path : pathlib.Path
        The file to inspect.

    Returns
    -------
    int
        The COFF machine field.

    """
    with path.open("rb") as handle:
        head = handle.read(PE_HEADER_SIZE)
        if len(head) < PE_HEADER_SIZE or head[:2] != b"MZ":
            sys.exit(f"update: {path} is not a PE file (no MZ header)")
        offset = int.from_bytes(head[PE_OFFSET_FIELD], "little")
        handle.seek(offset)
        coff = handle.read(COFF_HEADER_SIZE)
    if len(coff) < COFF_HEADER_SIZE or coff[:4] != b"PE\0\0":
        sys.exit(f"update: {path} is not a PE file (no PE signature)")
    return int.from_bytes(coff[4:COFF_HEADER_SIZE], "little")


def check_pe_machine(asset: str, spec: Spec, exe_path: pathlib.Path) -> None:
    """Exit unless a PE file targets the machine its platform slot names.

    Parameters
    ----------
    asset : str
        The asset name used in the failure message.
    spec : Spec
        The platform spec; its ``cpu`` selects the expected machine.
    exe_path : pathlib.Path
        The extracted executable.

    Returns
    -------
    None

    """
    expected = PE_MACHINES.get(spec["cpu"])
    if expected is None:
        sys.exit(f"update: {asset}: no PE machine type known for cpu {spec['cpu']!r}")
    machine = _pe_machine(exe_path)
    if machine != expected:
        sys.exit(
            f"update: {asset}: PE machine 0x{machine:04X}, "
            f"expected 0x{expected:04X} for {spec['cpu']}"
        )


def _starlark_str(value: str) -> str:
    escaped = value.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")
    return f'"{escaped}"'


def _starlark_list(value: list[object], indent: int) -> str:
    if not value:
        return "[]"
    pad = " " * indent
    items = [pad + starlark(item, indent + 4) for item in value]
    joined = ",\n".join(items)
    return f"[\n{joined},\n{' ' * (indent - 4)}]"


def _starlark_dict(value: dict[str, object], indent: int) -> str:
    if not value:
        return "{}"
    pad = " " * indent
    items = [
        f"{pad}{starlark(key)}: {starlark(item, indent + 4)}"
        for key, item in sorted(value.items())
    ]
    joined = ",\n".join(items)
    return f"{{\n{joined},\n{' ' * (indent - 4)}}}"


def starlark(value: object, indent: int = 4) -> str:
    """Render a JSON-like value as Starlark source.

    Parameters
    ----------
    value : object
        None, a bool, int, str, list or dict of those.
    indent : int
        The indentation of nested items.

    Returns
    -------
    str
        The Starlark literal.

    Raises
    ------
    TypeError
        If the value holds a type Starlark metadata cannot express.

    """
    if value is None:
        return "None"
    if isinstance(value, bool):
        return "True" if value else "False"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, str):
        return _starlark_str(value)
    if isinstance(value, list):
        return _starlark_list(value, indent)
    if isinstance(value, dict):
        return _starlark_dict(value, indent)
    msg = f"unsupported metadata value: {value!r}"
    raise TypeError(msg)


PYPI_JSON_URL = "https://pypi.org/pypi/%s/%s/json"


def pypi_digest_error(metadata: Spec, spec: Spec, digest: str) -> str | None:
    """Check a pinned wheel against the PyPI JSON entry for its exact version.

    Parameters
    ----------
    metadata : Spec
        The PyPI JSON document.
    spec : Spec
        The platform spec naming the wheel.
    digest : str
        The sha256 of the downloaded wheel.

    Returns
    -------
    str | None
        The failure message, or None when PyPI agrees.

    """
    wanted = spec["pypi"]["filename"]
    for entry in metadata.get("urls", []):
        if entry.get("filename") != wanted:
            continue
        if entry.get("url") != spec["url"]:
            return (
                f"update: {wanted} url {spec['url']!r} "
                f"does not match PyPI {entry.get('url')!r}"
            )
        published = entry.get("digests", {}).get("sha256")
        if published != digest:
            return f"update: {wanted} digest {digest} does not match PyPI {published}"
        return None
    return f"update: {wanted} is not published for this version on PyPI"


_TLPDB_CHECKSUMS: dict[str, str] = {}
_TLPDB_LOCK = threading.Lock()


def tlpdb_checksum(package: str, workdir: pathlib.Path) -> str | None:
    """Return the sha512 TeX Live publishes for one package archive.

    Parameters
    ----------
    package : str
        The TeX Live package name.
    workdir : pathlib.Path
        The directory the database is downloaded into.

    Returns
    -------
    str | None
        The container checksum, or None when the package is unknown.

    """
    with _TLPDB_LOCK:
        if not _TLPDB_CHECKSUMS:
            path = workdir / "texlive.tlpdb.xz"
            download(TLPDB_URL, path)
            with lzma.open(path, "rt", encoding="utf-8") as handle:
                text = handle.read()
            for block in text.split("\n\n"):
                name = checksum = ""
                for line in block.splitlines():
                    if line.startswith(TLPDB_NAME_PREFIX):
                        name = line[len(TLPDB_NAME_PREFIX) :].strip()
                    elif line.startswith(TLPDB_CHECKSUM_PREFIX):
                        checksum = line[len(TLPDB_CHECKSUM_PREFIX) :].strip()
                if name and checksum:
                    _TLPDB_CHECKSUMS[name] = checksum
    return _TLPDB_CHECKSUMS.get(package)


def _sha512(path: pathlib.Path) -> bytes:
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha512").digest()


def check_tlpdb(
    asset: str, package: str, path: pathlib.Path, workdir: pathlib.Path
) -> None:
    """Exit unless an archive matches the sha512 texlive.tlpdb publishes.

    Parameters
    ----------
    asset : str
        The asset name used in the failure message.
    package : str
        The TeX Live package name.
    path : pathlib.Path
        The downloaded archive.
    workdir : pathlib.Path
        The directory the database is downloaded into.

    Returns
    -------
    None

    """
    digest = _sha512(path).hex()
    expected = tlpdb_checksum(package, workdir)
    if expected != digest:
        sys.exit(
            f"update: {asset} sha512 {digest} does not match texlive.tlpdb {expected}"
        )


def _zip_runtime_file(entry: Spec, workdir: pathlib.Path) -> Spec:
    """Return the runtime file taken from a zip the tool itself ships in.

    Parameters
    ----------
    entry : Spec
        The ``runtime`` entry of a platform spec.
    workdir : pathlib.Path
        The directory that holds the tool's own zip.

    Returns
    -------
    Spec
        The pinned runtime file record.

    """
    archive_path = workdir / entry["asset"]
    with zipfile.ZipFile(archive_path) as archive_file:
        member_digest = hashlib.sha256(archive_file.read(entry["member"])).hexdigest()
    return {
        "path": entry["path"],
        "url": entry["url"],
        "sha256": _sha256(archive_path),
        "format": "zip",
        "member": entry["member"],
        "member_sha256": member_digest,
    }


def _tar_runtime_file(entry: Spec, workdir: pathlib.Path) -> Spec:
    archive_path = workdir / ("runtime-" + entry["asset"])
    if not archive_path.exists():
        download(entry["url"], archive_path)
    check_tlpdb(entry["asset"], entry["tlpdb"], archive_path, workdir)
    member_digest = None
    with tarfile.open(archive_path, "r:xz") as archive_file:
        for member in archive_file.getmembers():
            _check_member_name(entry["asset"], member.name)
            if member.name != entry["member"]:
                continue
            if not member.isfile():
                sys.exit(
                    f"update: {entry['asset']} member {member.name!r}: "
                    "not a regular file"
                )
            source = archive_file.extractfile(member)
            if source is None:
                msg = f"{entry['asset']} member {member.name!r}: no readable content"
                raise RuntimeError(msg)
            member_digest = hashlib.sha256(source.read()).hexdigest()
    if member_digest is None:
        sys.exit(f"update: {entry['asset']} member {entry['member']!r}: missing")
    return {
        "path": entry["path"],
        "url": entry["url"],
        "sha256": _sha256(archive_path),
        "format": entry["kind"],
        "member": entry["member"],
        "member_sha256": member_digest,
    }


def runtime_files(spec: Spec, workdir: pathlib.Path) -> list[Spec]:
    """Return the extra files one tool needs next to its executable.

    Parameters
    ----------
    spec : Spec
        The platform spec whose ``runtime`` entries are pinned.
    workdir : pathlib.Path
        The directory archives are downloaded into.

    Returns
    -------
    list[Spec]
        One pinned record per runtime entry.

    """
    files: list[Spec] = []
    for entry in spec.get("runtime", []):
        if "content" in entry:
            files.append(
                {
                    "path": entry["path"],
                    "content": entry["content"],
                    "sha256": hashlib.sha256(entry["content"].encode()).hexdigest(),
                }
            )
        elif entry["kind"] == "zip":
            files.append(_zip_runtime_file(entry, workdir))
        else:
            files.append(_tar_runtime_file(entry, workdir))
    return files


def published_digests(text: str, asset: str) -> dict[str, str]:
    """Map asset names to lowercase digests from a checksums file.

    Parameters
    ----------
    text : str
        The checksums file, in GNU or BSD style or as a lone digest.
    asset : str
        The asset a lone digest belongs to.

    Returns
    -------
    dict[str, str]
        The lowercase digest per asset name.

    """
    published: dict[str, str] = {}
    for line in text.splitlines():
        parts = line.split()
        if (
            len(parts) == SHA256_PARTS_BSD
            and parts[1].startswith("(")
            and parts[2] == "="
        ):
            published[parts[1].strip("()")] = parts[3].lower()
        elif len(parts) == SHA256_PARTS_GNU:
            published[pathlib.PurePath(parts[1].lstrip("*")).name] = parts[0].lower()
        elif len(parts) == 1:
            published[asset] = parts[0].lower()
    return published


def _check_npm(package: str, tool: str, spec: Spec, workdir: pathlib.Path) -> bool:
    json_path = workdir / "npm.json"
    download(NPM_VERSION_URL % (package, TOOLS[tool]["upstream_version"]), json_path)
    dist = json.loads(json_path.read_text(encoding="utf-8"))["dist"]
    integrity = dist.get("integrity")
    if integrity is None:
        return False
    encoded = base64.b64encode(_sha512(workdir / spec["asset"])).decode()
    if f"sha512-{encoded}" not in integrity.split():
        sys.exit(
            f"update: {spec['asset']} sha512-{encoded} does not match npm {integrity}"
        )
    return True


def _verify_digest(
    tool: str, spec: Spec, digest: str, workdir: pathlib.Path
) -> str | None:
    asset_path = workdir / spec["asset"]
    checksum_source = None
    if "tlpdb" in spec:
        check_tlpdb(spec["asset"], spec["tlpdb"], asset_path, workdir)
        checksum_source = "texlive.tlpdb containerchecksum (sha512)"
    if "checksums_url" in spec:
        checksums_path = workdir / "checksums.txt"
        download(spec["checksums_url"], checksums_path)
        published = published_digests(
            checksums_path.read_text(encoding="utf-8"), spec["asset"]
        )
        expected = published.get(spec["asset"])
        if expected != digest:
            sys.exit(
                f"update: {spec['asset']} digest {digest} "
                f"does not match published {expected}"
            )
        checksum_source = "upstream published checksums file"
    if "pypi" in spec:
        json_path = workdir / "pypi.json"
        download(
            PYPI_JSON_URL % (spec["pypi"]["project"], TOOLS[tool]["upstream_version"]),
            json_path,
        )
        error = pypi_digest_error(
            json.loads(json_path.read_text(encoding="utf-8")), spec, digest
        )
        if error is not None:
            sys.exit(error)
        checksum_source = "PyPI JSON API sha256 digest"
    npm = NPM_ASSET_URL.fullmatch(spec["url"])
    if npm is not None and _check_npm(npm[1], tool, spec, workdir):
        checksum_source = "npm registry integrity (sha512)"
    return checksum_source


def _github_digests(repo: str, tag: str) -> dict[str, str | None]:
    with tempfile.TemporaryDirectory(
        prefix="dx-artifacts-", dir=os.environ.get("TEST_TMPDIR")
    ) as workdir:
        path = pathlib.Path(workdir) / "release.json"
        download(GITHUB_RELEASE_URL % (repo, tag), path)
        assets = json.loads(path.read_text(encoding="utf-8"))["assets"]
    return {asset["name"]: asset.get("digest") for asset in assets}


def compare_github_digests(entries: Sequence[Spec]) -> None:
    """Compare the entries nothing was compared with to their GitHub asset digest.

    Parameters
    ----------
    entries : Sequence[Spec]
        The lock entries; ``checksum_source`` is set on each one that matches.

    Returns
    -------
    None

    """
    releases: dict[tuple[str, str], dict[str, str | None]] = {}
    for entry in entries:
        match = GITHUB_ASSET_URL.fullmatch(entry["url"])
        if entry["checksum_source"] is not None or match is None:
            continue
        repo, tag, name = match.groups()
        if (repo, tag) not in releases:
            releases[repo, tag] = _github_digests(repo, tag)
        published = releases[repo, tag].get(urllib.parse.unquote(name))
        if published is None:
            continue
        if published != f"sha256:{entry['sha256']}":
            sys.exit(
                f"update: {name} digest sha256:{entry['sha256']} "
                f"does not match GitHub {published}"
            )
        entry["checksum_source"] = GITHUB_DIGEST_SOURCE


def _keep_github_source(lock: Spec, locked: Spec) -> None:
    for tool, cells in lock.items():
        for key, entry in cells.items():
            source = locked.get(tool, {}).get(key, {}).get("checksum_source")
            if entry["checksum_source"] is None and source == GITHUB_DIGEST_SOURCE:
                entry["checksum_source"] = source


def _dropped_source(lock: Spec, locked: Spec) -> str | None:
    for tool, cells in lock.items():
        for key, entry in cells.items():
            source = locked.get(tool, {}).get(key, {}).get("checksum_source")
            if entry["checksum_source"] is None and source is not None:
                return (
                    f"update: no checksum is published for {tool} on {key} "
                    f"({entry['url']}), but the locked download was compared "
                    f"with: {source}; delete that entry from {LOCK_NAME} to "
                    "accept an unchecked download"
                )
    return None


def _single_member(
    spec: Spec, workdir: pathlib.Path, inner: bytes, fmt: str
) -> tuple[Spec, pathlib.Path, str]:
    member_path = workdir / spec["executable"]
    member_path.write_bytes(inner)
    exe_digest = hashlib.sha256(inner).hexdigest()
    archive = {
        "format": fmt,
        "member": spec["executable"],
        "member_sha256": exe_digest,
        "member_size": len(inner),
    }
    return archive, member_path, exe_digest


def _extract(
    spec: Spec, asset_path: pathlib.Path, digest: str, workdir: pathlib.Path
) -> tuple[Spec, pathlib.Path, str]:
    kind = spec["kind"]
    if kind == "raw":
        return {"format": "none"}, asset_path, digest
    if kind == "gzip":
        with gzip.open(asset_path, "rb") as handle:
            inner = handle.read()
        return _single_member(spec, workdir, inner, "gzip")
    if kind == "zstd":
        inner_path = workdir / "decompressed"
        _run(
            [
                require_tool("zstd"),
                "-d",
                "-q",
                "-f",
                "-o",
                str(inner_path),
                str(asset_path),
            ]
        )
        return _single_member(spec, workdir, inner_path.read_bytes(), "zstd")
    if kind in TAR_READ_MODES:
        members, exe_path, exe_digest = tar_members(
            asset_path,
            workdir,
            spec["executable"],
            kind,
            spec.get("links", "error"),
        )
        return {"format": kind, "members": members}, exe_path, exe_digest
    if kind == "zip":
        members, exe_path, exe_digest = zip_members(
            asset_path, workdir, spec["executable"]
        )
        return {"format": "zip", "members": members}, exe_path, exe_digest
    sys.exit(f"update: unknown asset kind {kind!r}")


def collect(tool: str, spec: Spec, workdir: pathlib.Path) -> Spec:
    """Download one platform's asset and build its lock entry.

    Parameters
    ----------
    tool : str
        The tool name, a key of ``TOOLS``.
    spec : Spec
        The platform spec.
    workdir : pathlib.Path
        The scratch directory downloads are written into.

    Returns
    -------
    Spec
        The lock entry for the platform.

    """
    asset_path = workdir / spec["asset"]
    download(spec["url"], asset_path)
    size = asset_path.stat().st_size
    digest = _sha256(asset_path)
    checksum_source = _verify_digest(tool, spec, digest, workdir)
    archive, exe_path, exe_digest = _extract(spec, asset_path, digest, workdir)

    if spec["os"] == "windows":
        check_pe_machine(spec["asset"], spec, exe_path)

    if spec["os"] == "linux":
        linkage, interpreter, needed = elf_linkage(exe_path)
        if linkage == "pie":
            linkage = "static-pie"
        floor = abi_floor(exe_path)
    else:
        linkage, interpreter, needed, floor = _native_bounds(tool)
    return {
        "tool": tool,
        "upstream_version": TOOLS[tool]["upstream_version"],
        "delivery_class": "standalone",
        "os": spec["os"],
        "cpu": spec["cpu"],
        "url": spec["url"],
        "sha256": digest,
        "size": size,
        "checksum_source": checksum_source,
        "archive": archive,
        "executable": spec["executable"],
        "executable_sha256": exe_digest,
        "linkage": linkage,
        "interpreter": interpreter,
        "needed_shared_libraries": needed,
        "abi_floor": floor,
        "runtime_files": runtime_files(spec, workdir),
        "licenses": TOOLS[tool]["licenses"],
    }


HADOLINT_CABAL_URL = (
    "https://raw.githubusercontent.com/hadolint/hadolint/v%s/hadolint.cabal"
)


def _version_tuple(text: str) -> tuple[int, ...]:
    return tuple(int(part) for part in text.split("."))


def _shellcheck_range(cabal_text: str) -> tuple[str, str] | None:
    """Return the (lower, upper) ShellCheck bounds hadolint.cabal declares.

    Parameters
    ----------
    cabal_text : str
        The contents of hadolint.cabal.

    Returns
    -------
    tuple[str, str] | None
        The bounds, or None when no range is declared.

    """
    match = re.search(r"\bShellCheck\s*>=\s*([0-9.]+)\s*&&\s*<\s*([0-9.]+)", cabal_text)
    if not match:
        return None
    return str(match.group(1)), str(match.group(2))


def hadolint_shellcheck_error(
    cabal_text: str, hadolint_version: str, shellcheck_version: str
) -> str | None:
    """Check the declared cabal range, not the ShellCheck hadolint actually linked.

    Parameters
    ----------
    cabal_text : str
        The contents of hadolint.cabal.
    hadolint_version : str
        The pinned hadolint version.
    shellcheck_version : str
        The pinned ShellCheck version.

    Returns
    -------
    str | None
        The failure message, or None when the pin is inside the range.

    """
    bounds = _shellcheck_range(cabal_text)
    if bounds is None:
        return (
            f"update: hadolint {hadolint_version}: "
            "no `ShellCheck >=X && <Y` range in hadolint.cabal"
        )
    lower, upper = bounds
    pinned = _version_tuple(shellcheck_version)
    if _version_tuple(lower) <= pinned < _version_tuple(upper):
        return None
    return (
        f"update: hadolint {hadolint_version} declares ShellCheck >={lower} "
        f"&& <{upper} in hadolint.cabal, "
        f"but shellcheck is pinned at {shellcheck_version}; "
        "move the two pins together (this checks "
        "the cabal range, not the ShellCheck version linked into the binary)"
    )


def check_hadolint_shellcheck(workdir: pathlib.Path) -> None:
    """Exit unless the pinned ShellCheck satisfies hadolint's cabal range.

    Parameters
    ----------
    workdir : pathlib.Path
        The directory hadolint.cabal is downloaded into.

    Returns
    -------
    None

    """
    version = TOOLS["hadolint"]["upstream_version"]
    path = workdir / "hadolint.cabal"
    download(HADOLINT_CABAL_URL % version, path)
    error = hadolint_shellcheck_error(
        path.read_text(encoding="utf-8"),
        version,
        TOOLS["shellcheck"]["upstream_version"],
    )
    if error is not None:
        sys.exit(error)


def lock_content(lock: Spec) -> str:
    """Serialize the lock as sorted, stable JSON.

    Parameters
    ----------
    lock : Spec
        The lock keyed by tool and platform.

    Returns
    -------
    str
        The tools.lock.json text.

    """
    return json.dumps(lock, indent=2, sort_keys=True, ensure_ascii=False) + "\n"


def parse_args(argv: Sequence[str]) -> tuple[str | None, bool]:
    """Parse ``[--verify-only] [--tool NAME]`` or exit with usage.

    Parameters
    ----------
    argv : Sequence[str]
        The command-line arguments without the program name.

    Returns
    -------
    tuple[str | None, bool]
        The selected tool or None, and whether to only verify.

    """
    usage = "usage: update [--verify-only] [--tool NAME]"
    tool: str | None = None
    verify_only = False
    args = list(argv)
    while args:
        arg = args.pop(0)
        if arg == "--verify-only":
            verify_only = True
        elif arg == "--tool" and args:
            tool = args.pop(0)
        else:
            sys.exit(usage)
    if tool is not None and tool not in TOOLS:
        sys.exit(f"update: unknown tool {tool!r}")
    return tool, verify_only


def _collect_platform(tool: str, spec: Spec) -> Spec:
    with tempfile.TemporaryDirectory(
        prefix="dx-artifacts-", dir=os.environ.get("TEST_TMPDIR")
    ) as workdir:
        return collect(tool, spec, pathlib.Path(workdir))


def _collect_tools(only_tool: str | None, lock: Spec) -> list[Spec]:
    selected = [tool for tool in TOOLS if only_tool in (None, tool)]
    with ThreadPoolExecutor(max_workers=COLLECT_WORKERS) as pool:
        pending = {
            tool: {
                platform_key: pool.submit(_collect_platform, tool, spec)
                for platform_key, spec in TOOLS[tool]["platforms"].items()
            }
            for tool in selected
        }
        for tool, futures in pending.items():
            lock[tool] = {key: future.result() for key, future in futures.items()}
    return [entry for tool in selected for entry in lock[tool].values()]


def main(argv: Sequence[str]) -> None:
    """Regenerate or verify tools.lock.json.

    Parameters
    ----------
    argv : Sequence[str]
        The command-line arguments without the program name.

    Returns
    -------
    None

    """
    only_tool, verify_only = parse_args(argv)
    source = source_dir()
    if not source.is_dir():
        sys.exit(f"update: source directory {str(source)!r} not found")
    if only_tool in (None, "hadolint", "shellcheck"):
        with tempfile.TemporaryDirectory(
            prefix="dx-artifacts-", dir=os.environ.get("TEST_TMPDIR")
        ) as workdir:
            check_hadolint_shellcheck(pathlib.Path(workdir))
    path = source / LOCK_NAME
    locked: Spec = {}
    if path.exists():
        locked = json.loads(path.read_text(encoding="utf-8"))
    lock = {} if only_tool is None else dict(locked)
    collected = _collect_tools(only_tool, lock)
    if verify_only:
        _keep_github_source(lock, locked)
    else:
        compare_github_digests(collected)
        error = _dropped_source(lock, locked)
        if error is not None:
            sys.exit(error)
    if verify_only:
        if not path.exists():
            sys.exit(f"update: {path} is missing")
        if lock != locked:
            sys.exit(f"update: {path} is stale or upstream bytes changed")
        sys.stdout.write(f"update: {LOCK_NAME} verified\n")
    else:
        written = path.with_name(f"{path.name}.tmp")
        written.write_text(lock_content(lock), encoding="utf-8")
        written.replace(path)
        sys.stdout.write(f"update: wrote {path} ({len(lock)} tools)\n")


if __name__ == "__main__":
    main(sys.argv[1:])
