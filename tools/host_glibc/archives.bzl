"""Lists the pinned Linux archives whose programs run on the user's machine."""

load("//android/private/sdk:repos.bzl", "DEFAULT_MIRROR")
load("//core:jammy_runtime.bzl", "jammy_deb_urls")
load("//core:pins_data.bzl", "ARCHIVES", "DATA", "PINS")
load("//core/modules:platforms.bzl", "HOST_GLIBC_FLOOR")
load("//d/private/toolchain:repos.bzl", "ldc_runtime")
load("//erlang/private/toolchain:pins.bzl", ERLANG_CELLS = "CELLS")
load("//java/private/grpc:extensions.bzl", "grpc_java_plugin_runtime")
load("//qt/private/toolchain:archives.bzl", "runtime_url_for", "url_for")
load("//qt/private/toolchain:pins.bzl", QT_CELLS = "CELLS")
load("//typescript/private/playwright:closure.bzl", "chromium_closure")

visibility("private")

_WALK_LIMIT = 1000000

_CPU_PLATFORMS = {
    "aarch64": "linux_arm64",
    "amd64": "linux_x86_64",
    "arm64": "linux_arm64",
    "x86_64": "linux_x86_64",
}

_PLATFORMS = ["linux_arm64", "linux_x86_64"]

_LINUX_NAMES = ["linux"] + list(_CPU_PLATFORMS)

_OTHER_NAMES = [".pkg.tar.", "apple", "darwin", "emscripten", "macos", "mingw", "musl", "windows"]

_PORTABLE_RUBY_URL = "https://github.com/bazel-contrib/portable-ruby/releases/download/{version}-1/{name}"

_TOOLS = {
    "dx_sorbet/portable_ruby": "ruby",
    "dx_swift_format": "swift",
    "julia_src": "julia",
}

def _is_linux_archive(text):
    return any([word in text for word in _LINUX_NAMES]) and not any([word in text for word in _OTHER_NAMES])

def _platform(text):
    found = sorted([(text.find(cpu), platform) for cpu, platform in _CPU_PLATFORMS.items() if cpu in text])
    return found[0][1] if found else "linux_x86_64"

def _tool(path):
    for prefix, tool in _TOOLS.items():
        if path.startswith(prefix):
            return tool
    name = path.split("/")[0].removeprefix("dx_").removesuffix("_toolchains")
    for platform in _PLATFORMS:
        name = name.removesuffix("_" + platform)
    return name

def _jammy_tools():
    tools = {}
    for platform in _PLATFORMS:
        closures = {
            "d": ldc_runtime(platform),
            "erlang": ERLANG_CELLS[platform].runtime,
            "grpc_java_plugin": grpc_java_plugin_runtime(platform),
            "playwright": chromium_closure(platform),
        }
        for tool, packages in closures.items():
            for package in packages:
                tools.setdefault(package.sha256, []).append(tool)
    return tools

_JAMMY_TOOLS = _jammy_tools()

def _qt_pins():
    mirror = DATA["dx_qt"]["qt_mirror"]
    runtime_mirror = DATA["dx_qt"]["runtime_mirror"]
    cells = {}
    for platform in _PLATFORMS:
        cell = QT_CELLS[platform]
        urls = {key: (archive.sha256, url_for(cell, key, mirror)) for key, archive in cell.archives.items()}
        urls |= {package.name: (package.sha256, runtime_url_for(cell.runtime, package, runtime_mirror)) for package in cell.runtime.packages}
        cells[platform] = {
            name: {"floor": cell.runtime.glibc, "sha256": sha256, "urls": [url]}
            for name, (sha256, url) in urls.items()
        }
    return {"dx_qt": cells}

def _url(path, pin):
    if "urls" in pin:
        return pin["urls"][0]
    if "deb" in pin:
        return jammy_deb_urls(DATA["dx_jammy"]["version"], pin["pool"], pin["deb"])[0]
    if path.startswith("dx_android/"):
        return DEFAULT_MIRROR + "/" + path.split("/")[-1]
    if "/portable_ruby/" in path:
        return _PORTABLE_RUBY_URL.format(name = path.split("/")[-1], version = pin["version"])
    return ""

def linux_archives(tables):
    """Returns the Linux archives in nested pin tables by sha256, and the names of those without a URL."""
    archives = {}
    without_url = []
    stack = [(name, value) for table in tables for name, value in table.items()]
    for _ in range(_WALK_LIMIT):
        if not stack:
            return struct(archives = archives, without_url = sorted(without_url))
        path, node = stack.pop()
        if type(node) == "list":
            stack.extend([("{}/{}".format(path, i), item) for i, item in enumerate(node)])
        if type(node) != "dict":
            continue
        sha256 = node.get("sha256")
        if type(sha256) == "dict":
            stack.extend([("{}/{}".format(path, name), node | {"sha256": digest}) for name, digest in sha256.items()])
            continue
        stack.extend([(path + "/" + key, item) for key, item in node.items()])
        url = _url(path, node) if sha256 else ""
        text = (path + " " + url).lower()
        if not sha256 or not _is_linux_archive(text):
            continue
        if not url:
            without_url.append(path)
            continue
        optional = {key: node[key] for key in ["floor"] if key in node}
        if "dropped" in node:
            root = node["strip_prefix"] + "/" if node.get("strip_prefix") else ""
            optional["dropped"] = [root + name for name in node["dropped"]]
        archives[sha256] = {
            "name": path,
            "platform": _platform(text),
            "tools": _JAMMY_TOOLS.get(sha256, [_tool(path)]),
            "url": url,
        } | optional
    fail("more than {} nested pins".format(_WALK_LIMIT))

def _pins():
    linux = linux_archives([ARCHIVES, PINS, DATA, _qt_pins()])
    if linux.without_url:
        fail("no URL to measure the Linux pins {}".format(", ".join(linux.without_url)))
    return {"archives": linux.archives, "floor": HOST_GLIBC_FLOOR}

PINS_JSON = json.encode_indent(_pins(), indent = "  ")
