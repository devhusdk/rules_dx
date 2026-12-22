"""Ubuntu 22.04 library closure the Chromium headless shell loads on Linux."""

load("//core:jammy_runtime.bzl", "jammy_packages")

visibility(["//..."])

CLOSURE_DIR = "closure"

_PACKAGES = [
    "gcc-12-base",
    "libasound2",
    "libatk-bridge2.0-0",
    "libatk1.0-0",
    "libatspi2.0-0",
    "libblkid1",
    "libbsd0",
    "libcap2",
    "libdbus-1-3",
    "libdrm2",
    "libexpat1",
    "libffi8",
    "libgbm1",
    "libgcc-s1",
    "libgcrypt20",
    "libglib2.0-0",
    "libgpg-error0",
    "liblz4-1",
    "liblzma5",
    "libmd0",
    "libmount1",
    "libnspr4",
    "libnss3",
    "libpcre2-8-0",
    "libpcre3",
    "libselinux1",
    "libsqlite3-0",
    "libsystemd0",
    "libudev1",
    "libwayland-server0",
    "libx11-6",
    "libxau6",
    "libxcb-randr0",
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

def chromium_closure(platform):
    """Returns the .deb packages of one platform's Chromium closure, none outside Linux."""
    return jammy_packages(platform, _PACKAGES if platform.startswith("linux_") else [])
