"""Ubuntu 22.04 runtime packages shared by toolchains that unpack the glibc, zlib and OpenSSL closure."""

visibility("//...")

JAMMY_POOL_MIRRORS = {
    "amd64": "https://archive.ubuntu.com/ubuntu/pool",
    "arm64": "https://ports.ubuntu.com/ubuntu-ports/pool",
}

JAMMY_SNAPSHOT_POOL = "https://snapshot.ubuntu.com/ubuntu/20261221T000000Z/pool"

JAMMY_LAUNCHPAD = "https://launchpad.net/ubuntu/+archive/primary/+files"

def jammy_deb_urls(package):
    """Returns the mirror URLs of one pinned .deb, fastest first: the Ubuntu pool, the dated snapshot, then launchpad."""
    arch = package.deb.removesuffix(".deb").rpartition("_")[2]
    return [
        JAMMY_POOL_MIRRORS[arch] + "/" + package.pool + "/" + package.deb,
        JAMMY_SNAPSHOT_POOL + "/" + package.pool + "/" + package.deb,
        JAMMY_LAUNCHPAD + "/" + package.deb,
    ]

def jammy_closure(packages):
    """Returns what a repository rule needs to fetch the pinned .debs without loading their pins."""
    return [
        struct(
            copyright = package.copyright,
            deb = package.deb,
            libraries = package.libraries,
            package = package.package,
            sha256 = package.sha256,
            urls = jammy_deb_urls(package),
        )
        for package in packages
    ]

JAMMY_RUNTIME = {
    "linux_x86_64": [
        struct(
            deb = "libtinfo6_6.3-2ubuntu0.4_amd64.deb",
            pool = "main/n/ncurses",
            libraries = {"libtinfo.so.6": "lib/x86_64-linux-gnu/libtinfo.so.6"},
            license = "X11",
            copyright = "usr/share/doc/libtinfo6/copyright",
            package = "libtinfo6",
            sha256 = "6f838f7a505210f1e7dfb779714aecbed5e14a1855aebe3e10ad8ed3077f883d",
        ),
        struct(
            deb = "zlib1g_1.2.11.dfsg-2ubuntu9.2_amd64.deb",
            pool = "main/z/zlib",
            libraries = {"libz.so.1": "lib/x86_64-linux-gnu/libz.so.1"},
            license = "Zlib",
            copyright = "usr/share/doc/zlib1g/copyright",
            package = "zlib1g",
            sha256 = "9dc17e51a1be2d9ed63b7b84ef0e4e29c5abe6f1bc62cb03e7181483cce8a2f2",
        ),
        struct(
            copyright = "usr/share/doc/gcc-12-base/copyright",
            deb = "gcc-12-base_12.3.0-1ubuntu1~22.04.5_amd64.deb",
            pool = "main/g/gcc-12",
            libraries = {},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            package = "gcc-12-base",
            sha256 = "9635868a03bc5bf8bd575f0b4563ea2e1203a2e325c30cfe8abe6eef1c9dcd7a",
        ),
        struct(
            deb = "libgcc-s1_12.3.0-1ubuntu1~22.04.5_amd64.deb",
            pool = "main/g/gcc-12",
            libraries = {"libgcc_s.so.1": "lib/x86_64-linux-gnu/libgcc_s.so.1"},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            copyright = None,
            package = "libgcc-s1",
            sha256 = "16e4a9793366f7167d7ffcb48045a65e976b4107a6393900d5a9bcdee97509b6",
        ),
        struct(
            deb = "libstdc++6_12.3.0-1ubuntu1~22.04.5_amd64.deb",
            pool = "main/g/gcc-12",
            libraries = {"libstdc++.so.6": "usr/lib/x86_64-linux-gnu/libstdc++.so.6"},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            copyright = None,
            package = "libstdc++6",
            sha256 = "56e588bb53564be62797ea22b8376abf69413bf736b6161f5fc69df291da8932",
        ),
        struct(
            deb = "libssl3_3.0.2-0ubuntu1.31_amd64.deb",
            pool = "main/o/openssl",
            libraries = {"libcrypto.so.3": "usr/lib/x86_64-linux-gnu/libcrypto.so.3"},
            license = "Apache-2.0",
            copyright = "usr/share/doc/libssl3/copyright",
            package = "libssl3",
            sha256 = "b8ace115e360edf9e1da646a5a3c8f5fa8f721b9db613081a81634039b7a868e",
        ),
    ],
    "linux_arm64": [
        struct(
            deb = "libtinfo6_6.3-2ubuntu0.4_arm64.deb",
            pool = "main/n/ncurses",
            libraries = {"libtinfo.so.6": "lib/aarch64-linux-gnu/libtinfo.so.6"},
            license = "X11",
            copyright = "usr/share/doc/libtinfo6/copyright",
            package = "libtinfo6",
            sha256 = "c185acb1646c7252e169dcac213fd52f3418f079e6c56ad8f1d36a5fcbe4d786",
        ),
        struct(
            deb = "zlib1g_1.2.11.dfsg-2ubuntu9.2_arm64.deb",
            pool = "main/z/zlib",
            libraries = {"libz.so.1": "lib/aarch64-linux-gnu/libz.so.1"},
            license = "Zlib",
            copyright = "usr/share/doc/zlib1g/copyright",
            package = "zlib1g",
            sha256 = "cfd99d1ca41e710fdd3f68bfdc4d36dd24e14377656764f00b215b89cf6976e8",
        ),
        struct(
            copyright = "usr/share/doc/gcc-12-base/copyright",
            deb = "gcc-12-base_12.3.0-1ubuntu1~22.04.5_arm64.deb",
            pool = "main/g/gcc-12",
            libraries = {},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            package = "gcc-12-base",
            sha256 = "b62d6be1745da92da6c7f553f4b839f0da71fa1cd5e30621772e690e30e154e9",
        ),
        struct(
            deb = "libgcc-s1_12.3.0-1ubuntu1~22.04.5_arm64.deb",
            pool = "main/g/gcc-12",
            libraries = {"libgcc_s.so.1": "lib/aarch64-linux-gnu/libgcc_s.so.1"},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            copyright = None,
            package = "libgcc-s1",
            sha256 = "9cdefb2e2bce06a41cc7a0daa3e61cef289d45218d8b0a95e4dded4a7f33a1cf",
        ),
        struct(
            deb = "libstdc++6_12.3.0-1ubuntu1~22.04.5_arm64.deb",
            pool = "main/g/gcc-12",
            libraries = {"libstdc++.so.6": "usr/lib/aarch64-linux-gnu/libstdc++.so.6"},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            copyright = None,
            package = "libstdc++6",
            sha256 = "411d9c59eff02773197a03e17966e9db0f257339d4a459e1a6cab0838277a3f8",
        ),
        struct(
            deb = "libssl3_3.0.2-0ubuntu1.31_arm64.deb",
            pool = "main/o/openssl",
            libraries = {"libcrypto.so.3": "usr/lib/aarch64-linux-gnu/libcrypto.so.3"},
            license = "Apache-2.0",
            copyright = "usr/share/doc/libssl3/copyright",
            package = "libssl3",
            sha256 = "2d22fbeab7d42b8d1b380359d861f0fb5041978e1756c6fe3a2345c2b1c34b51",
        ),
    ],
}
