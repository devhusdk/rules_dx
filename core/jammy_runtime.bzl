"""Ubuntu 22.04 runtime packages shared by toolchains that unpack the glibc, zlib and OpenSSL closure."""

visibility("//...")

JAMMY_POOL_MIRRORS = {
    "amd64": "https://archive.ubuntu.com/ubuntu/pool",
    "arm64": "https://ports.ubuntu.com/ubuntu-ports/pool",
}

JAMMY_SNAPSHOT_POOL = "https://snapshot.ubuntu.com/ubuntu/20261125T000000Z/pool"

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
            deb = "libtinfo6_6.3-2ubuntu0.3_amd64.deb",
            pool = "main/n/ncurses",
            libraries = {"libtinfo.so.6": "lib/x86_64-linux-gnu/libtinfo.so.6"},
            license = "X11",
            copyright = "usr/share/doc/libtinfo6/copyright",
            package = "libtinfo6",
            sha256 = "3b8dff43a31168f5020928f2ab9a97324c5b47ae708311781f6bd01306c96214",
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
            deb = "gcc-12-base_12.3.0-1ubuntu1~22.04.3_amd64.deb",
            pool = "main/g/gcc-12",
            libraries = {},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            package = "gcc-12-base",
            sha256 = "7f9253b7e0976f0526fc21346c73ee006e185a7b2f2f865048ea78a2af55bc8d",
        ),
        struct(
            deb = "libgcc-s1_12.3.0-1ubuntu1~22.04.3_amd64.deb",
            pool = "main/g/gcc-12",
            libraries = {"libgcc_s.so.1": "lib/x86_64-linux-gnu/libgcc_s.so.1"},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            copyright = None,
            package = "libgcc-s1",
            sha256 = "d383e642d83263147f7b4b69fb92cf1036e5246c6be3accf10b77f986684589a",
        ),
        struct(
            deb = "libstdc++6_12.3.0-1ubuntu1~22.04.3_amd64.deb",
            pool = "main/g/gcc-12",
            libraries = {"libstdc++.so.6": "usr/lib/x86_64-linux-gnu/libstdc++.so.6"},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            copyright = None,
            package = "libstdc++6",
            sha256 = "29ef3d289b272704b75141906c8f683db0f2bdb0942061366691333bfb289bdc",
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
            deb = "libtinfo6_6.3-2ubuntu0.3_arm64.deb",
            pool = "main/n/ncurses",
            libraries = {"libtinfo.so.6": "lib/aarch64-linux-gnu/libtinfo.so.6"},
            license = "X11",
            copyright = "usr/share/doc/libtinfo6/copyright",
            package = "libtinfo6",
            sha256 = "971b5fd1cf8f7d68ba00f40d8eec6474fae6a6adbe19883aa42dd2b74c672e4a",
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
            deb = "gcc-12-base_12.3.0-1ubuntu1~22.04.3_arm64.deb",
            pool = "main/g/gcc-12",
            libraries = {},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            package = "gcc-12-base",
            sha256 = "b2bc566681989941dd059d6391b01c41854857f26d83c53358287d620dfb0fd4",
        ),
        struct(
            deb = "libgcc-s1_12.3.0-1ubuntu1~22.04.3_arm64.deb",
            pool = "main/g/gcc-12",
            libraries = {"libgcc_s.so.1": "lib/aarch64-linux-gnu/libgcc_s.so.1"},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            copyright = None,
            package = "libgcc-s1",
            sha256 = "46626e1af6b159061e055f843654ee1f0f1e65fa280331ed47ee76ba1b1f6045",
        ),
        struct(
            deb = "libstdc++6_12.3.0-1ubuntu1~22.04.3_arm64.deb",
            pool = "main/g/gcc-12",
            libraries = {"libstdc++.so.6": "usr/lib/aarch64-linux-gnu/libstdc++.so.6"},
            license = "GPL-3.0-or-later WITH GCC-exception-3.1",
            copyright = None,
            package = "libstdc++6",
            sha256 = "59d244119e6129c7e9c0897491c0e210e925d15881b2dedcf8965ceb4fbf1aa3",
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
