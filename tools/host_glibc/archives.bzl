"""Lists the pinned Linux archives whose programs run on the user's machine."""

load("//android/private/sdk:repos.bzl", "DEFAULT_MIRROR")
load("//core:jammy_runtime.bzl", "jammy_deb_urls")
load("//core:pins_data.bzl", "ARCHIVES", "DATA", "PINS")
load("//core/modules:platforms.bzl", "HOST_GLIBC_FLOOR")

visibility("private")

_WALK_LIMIT = 1000000

_LINUX_NAMES = ["linux", "aarch64", "amd64", "arm64", "x86_64"]

_OTHER_NAMES = ["apple", "darwin", "emscripten", "macos", "mingw", "musl", "windows"]

def _is_linux_archive(name, url):
    text = (name + " " + url).lower()
    return any([word in text for word in _LINUX_NAMES]) and not any([word in text for word in _OTHER_NAMES])

def _url(path, pin):
    if "urls" in pin:
        return pin["urls"][0]
    if "deb" in pin:
        return jammy_deb_urls(DATA["dx_jammy"]["version"], pin["pool"], pin["deb"])[0]
    if path.startswith("dx_android/"):
        return DEFAULT_MIRROR + "/" + path.split("/")[-1]
    return ""

def linux_archives(tables):
    """Returns the name and URL of each Linux archive in nested pin tables by sha256."""
    archives = {}
    stack = [(name, value) for table in tables for name, value in table.items()]
    for _ in range(_WALK_LIMIT):
        if not stack:
            return archives
        path, node = stack.pop()
        if type(node) == "list":
            stack.extend([("{}/{}".format(path, i), item) for i, item in enumerate(node)])
        elif type(node) == "dict":
            stack.extend([(path + "/" + key, item) for key, item in node.items()])
            url = _url(path, node) if "sha256" in node else ""
            if url and _is_linux_archive(path, url):
                archives[node["sha256"]] = {"name": path, "url": url}
    fail("more than {} nested pins".format(_WALK_LIMIT))

PINS_JSON = json.encode_indent(
    {
        "archives": linux_archives([ARCHIVES, PINS, DATA]),
        "floor": HOST_GLIBC_FLOOR,
    },
    indent = "  ",
)
