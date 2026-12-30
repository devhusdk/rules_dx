"""The browsers that the playwright-core of a project's pnpm lock downloads."""

visibility(["//..."])

_HEADLESS_SHELL = "chromium-headless-shell"
_FIRST_HEADLESS_SHELL = [1, 49]
_REGISTRY = "https://registry.npmjs.org/playwright-core/-/playwright-core-%s.tgz"
_CDNS = ["https://cdn.playwright.dev/dbazure/download/playwright", "https://playwright.download.prss.microsoft.com/dbazure/download/playwright"]
_CHROME_FOR_TESTING = "https://storage.googleapis.com/chrome-for-testing-public/%s/%s/chrome-headless-shell-%s.zip"

_PLATFORMS = {
    "linux_arm64": struct(chrome = "linux-arm64", playwright = "linux-arm64", chrome_since = [1, 63], firefox = "ubuntu-22.04-arm64", webkit = "ubuntu-22.04-arm64"),
    "linux_x86_64": struct(chrome = "linux64", playwright = "linux", chrome_since = [1, 58], firefox = "ubuntu-22.04", webkit = "ubuntu-22.04"),
    "macos_arm64": struct(chrome = "mac-arm64", playwright = "mac-arm64", chrome_since = [1, 58], firefox = None, webkit = None),
    "windows_x86_64": struct(chrome = "win64", playwright = "win64", chrome_since = [1, 58], firefox = "win64", webkit = "win64"),
}

def _numbers(version):
    return [int(part) for part in version.split("-")[0].split(".")]

def locked_playwright(lock):
    """Returns the newest playwright-core of a pnpm lock text as struct(version, integrity, url), or None."""
    found = {}
    current = None
    for line in lock.split("\n"):
        line = line.rstrip("\r")
        key = line.strip().strip("'").removeprefix("/")
        if line.startswith("  ") and not line.startswith("   "):
            current = None
            if key.startswith("playwright-core@") and key.endswith(":"):
                current = key.removeprefix("playwright-core@").removesuffix(":").removesuffix("'").split("(")[0]
        elif current and line.startswith("    resolution:"):
            fields = {}
            for field in line.partition("{")[2].rpartition("}")[0].split(", "):
                name, _, value = field.partition(": ")
                fields[name] = value
            if "integrity" in fields:
                found[current] = struct(version = current, integrity = fields["integrity"], url = fields.get("tarball") or _REGISTRY % current)
    if not found:
        return None
    return found[sorted(found.keys(), key = _numbers)[-1]]

def headless_shell(browsers_json):
    """Returns the revision and Chrome version of the headless shell that a browsers.json of playwright-core names, or None."""
    for browser in json.decode(browsers_json)["browsers"]:
        if browser["name"] == _HEADLESS_SHELL:
            return struct(revision = browser["revision"], browser_version = browser["browserVersion"])
    return None

def engine_revision(browsers_json, engine):
    """Returns the revision of the Firefox or WebKit that a browsers.json of playwright-core names, or None."""
    for browser in json.decode(browsers_json)["browsers"]:
        if browser["name"] == engine:
            return browser["revision"]
    return None

def engine_urls(engine, revision, platform):
    """Returns the URLs of one Firefox or WebKit revision on platform, or None where rules_dx pins none."""
    archive = getattr(_PLATFORMS[platform], engine)
    if archive == None:
        return None
    return ["%s/builds/%s/%s/%s-%s.zip" % (cdn, engine, revision, engine, archive) for cdn in _CDNS]

def supported_rejection(version):
    """Returns why a playwright-core version has no headless shell to download, or None."""
    if _numbers(version) < _FIRST_HEADLESS_SHELL:
        return "playwright-core %s has no Chromium headless shell; use %s or newer" % (version, ".".join([str(part) for part in _FIRST_HEADLESS_SHELL]))
    return None

def download_urls(version, shell, platform):
    """Returns the URLs of the headless shell that playwright-core version downloads on platform."""
    names = _PLATFORMS[platform]
    if _numbers(version) >= names.chrome_since:
        return [_CHROME_FOR_TESTING % (shell.browser_version, names.chrome, names.chrome)]
    path = "builds/chromium/%s/chromium-headless-shell-%s.zip" % (shell.revision, names.playwright)
    return [cdn + "/" + path for cdn in _CDNS]
