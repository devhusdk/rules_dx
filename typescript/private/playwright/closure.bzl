"""Ubuntu 22.04 library closures the Playwright browsers load on Linux."""

load("//core:jammy_runtime.bzl", "jammy_packages")

visibility(["//..."])

_SHARED = [
    "libasound2",
    "libatk-bridge2.0-0",
    "libatk1.0-0",
    "libatspi2.0-0",
    "libblkid1",
    "libbsd0",
    "libcap2",
    "libdbus-1-3",
    "libexpat1",
    "libffi8",
    "libgcc-s1",
    "libgcrypt20",
    "libglib2.0-0",
    "libgpg-error0",
    "liblz4-1",
    "liblzma5",
    "libmd0",
    "libmount1",
    "libpcre2-8-0",
    "libpcre3",
    "libselinux1",
    "libsystemd0",
    "libx11-6",
    "libxau6",
    "libxcb1",
    "libxcomposite1",
    "libxdamage1",
    "libxdmcp6",
    "libxext6",
    "libxfixes3",
    "libxi6",
    "libxkbcommon0",
    "libxrandr2",
    "libxrender1",
    "libzstd1",
    "zlib1g",
]

_CHROMIUM_ONLY = [
    "gcc-12-base",
    "libdrm2",
    "libgbm1",
    "libnspr4",
    "libnss3",
    "libsqlite3-0",
    "libudev1",
    "libwayland-server0",
    "libxcb-randr0",
]

_FIREFOX_ONLY = [
    "libbrotli1",
    "libcairo-gobject2",
    "libcairo2",
    "libdatrie1",
    "libdbus-glib-1-2",
    "libepoxy0",
    "libfontconfig1",
    "libfreetype6",
    "libfribidi0",
    "libgdk-pixbuf-2.0-0",
    "libgraphite2-3",
    "libgtk-3-0",
    "libharfbuzz0b",
    "libjpeg-turbo8",
    "libpango-1.0-0",
    "libpangocairo-1.0-0",
    "libpangoft2-1.0-0",
    "libpixman-1-0",
    "libpng16-16",
    "libstdc++6",
    "libthai0",
    "libuuid1",
    "libwayland-client0",
    "libwayland-cursor0",
    "libwayland-egl1",
    "libx11-xcb1",
    "libxcb-render0",
    "libxcb-shm0",
    "libxcursor1",
    "libxinerama1",
    "libxtst6",
]

_PACKAGES = {
    "chromium": _SHARED + _CHROMIUM_ONLY,
    "firefox": _SHARED + _FIREFOX_ONLY,
}

def browser_closure(engine, platform):
    """Returns the .deb packages of one browser's closure on one platform, none outside Linux."""
    return jammy_packages(platform, _PACKAGES[engine] if platform.startswith("linux_") else [])
