# Use your own C/C++ toolchain

This page helps you build C and C++ with your own compiler instead of the LLVM
and GCC that rules_dx brings. A toolchain tells Bazel how to run a compiler and
linker.

## Register any cc_toolchain

Register it in your root `MODULE.bazel`. It wins over the rules_dx toolchains,
and `dx init` doesn't treat it as a conflict. For example, to use the compiler
installed on your machine:

```python
cc_configure = use_extension("@rules_cc//cc:extensions.bzl", "cc_configure_extension")
use_repo(cc_configure, "local_config_cc", "local_config_cc_toolchains")
register_toolchains("@local_config_cc_toolchains//:all")
```

`toolchains_llvm` or a hand-written `cc_toolchain` work the same way. You own
its correctness and licences.

## Use a GCC build from your own URL

To replace the GCC rules_dx brings for Linux, give a URL and sha256:

```python
cc = use_extension("@rules_dx//cc:extensions.bzl", "cc")
cc.gcc(
    url = "https://example.com/gcc-toolchain-15.2.0-x86_64.tar.xz",
    sha256 = "<sha256 of the archive>",
    version = "15.2.0",
)
```

Choose GCC in `.bazelrc`, or pass the flag to one build:

```text
common --@rules_dx//cc:compiler=gcc
```

The archive needs the layout of the
[gcc-builds releases](https://github.com/f0rmiga/gcc-builds/releases): `bin/`
with prefixed tools and a `sysroot/` with glibc.

| Attribute       | What it sets                                                          | Default                 |
| --------------- | --------------------------------------------------------------------- | ----------------------- |
| `url`           | Where to download the archive                                         | required                |
| `sha256`        | The sha256 of the archive                                             | required                |
| `version`       | The GCC version in the archive                                        | required                |
| `platform`      | The platform the compiler builds for: `linux_x86_64` or `linux_arm64` | `linux_x86_64`          |
| `exec_platform` | The platform the compiler runs on, for a cross compiler               | the value of `platform` |
| `glibc`         | The glibc version in the sysroot                                      | `2.28`                  |

Write one `cc.gcc` tag per platform you replace.

For coverage with GCC, pass `--compiler=gcc` (or
`--@rules_dx//cc:compiler=gcc`) along with `--collect_code_coverage`, or the
build stops and tells you. With GCC, `cc_test` sets
`ASAN_OPTIONS=verify_asan_link_order=0` for you.

## Which toolchain wins

Bazel picks the first match from:

1. `--extra_toolchains` on the command line.
2. `register_toolchains` in your root module, in order.
3. The toolchains rules_dx registers.

`--@rules_dx//cc:compiler` only switches between rules_dx's toolchains
(your `cc.gcc` build included), not ones you registered.

## Private download sources

Use a Bazel credential helper, a script that returns the login for a host:

```text
common --credential_helper=<host>=<path to helper>
```

`~/.netrc` works too, also for `cc.gcc`. Keep secrets out of `MODULE.bazel`.
