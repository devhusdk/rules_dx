# Qt

This directory helps you build Qt apps with a pinned Qt SDK with rules_dx.
The [Qt page](https://devhusdk.github.io/rules_dx/docs/languages/qt.html) shows setup, every rule and the tools dx runs.

## Quality

`dx format` formats your QML files with the pinned `qmlformat`. `dx check` lints and
typechecks them with the pinned `qmllint`. To choose your own layout or rules, put a
`.qmlformat.ini` or `.qmllint.ini` in the workspace root. See
[configs you copy](../docs/cli/commands/config.md#configs-you-copy).

The JavaScript tools of dx check the `.js` and `.mjs` files in `qml_srcs`. Biome runs there
without `noUndeclaredVariables` and `noUnusedVariables`: it does not know globals such as
`Qt` and `qsTr`, and QML files use the functions of a script. A script that starts with
`.pragma` or `.import` is not JavaScript, so Biome and ESLint cannot read it. dx reports
`qml-script-directive` for it as an info finding, and the text checks still run. `dx generate` makes no
`javascript_library` for these files.

`dx check` lints Qt targets with the strict clang-tidy config plus a Qt profile.
The profile accepts Qt's own `q*.h` headers and cxx-qt generated headers in
`misc-include-cleaner`, and `qt_cc_test` and QtTest targets skip
`readability-convert-member-functions-to-static`. A `dx_tool_config(tool = "clang_tidy")` you bind
replaces the profile.

To run one check of one target, name both:

```sh
dx lint //app:app
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Qt target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

## Packaging

Ship a Qt app as an archive. `qt_bundle` collects what a `qt_cc_binary`
needs at run time, and `qt_consumer_archive` packs it with the app.
`qt_consumer_archive` and `qt_bundle_runtime` load from
`@rules_dx//deploy:defs.bzl`:

```python
load("@rules_dx//deploy:defs.bzl", "qt_bundle_runtime", "qt_consumer_archive")
load("@rules_dx//qt:defs.bzl", "qt_bundle")

qt_bundle(
    name = "runtime",
    binary = ":app",
    plugins = ["imageformats"],
)

qt_bundle_runtime(
    name = "runtime_runtime",
    bundle = ":runtime",
)

qt_consumer_archive(
    name = "app_release",
    app = ":app",
    notice = "NOTICE",
    resources = [":runtime"],
    runtime = [":runtime_runtime"],
)
```

`qt_bundle` stages:

- under `lib/`: the libraries the binary links, the libraries those
  need, and the ones the shipped QML plugins need;
- under `fonts/`: the fonts. To use them, your app must point
  `FONTCONFIG_FILE` at `fonts/fonts.conf` itself;
- under `plugins/platforms/`: the platform plugins, when the binary
  links `gui`;
- under `plugins/<type>/`: the `plugins` types;
- under `qml/`: the QML import modules;
- under `licenses/`: the Qt, ICU and closure license texts.

`qt_bundle` is skipped on cells without a needs table, such as the
Windows cells. A cell is one platform's Qt archives and runtime closure.
On macOS, any non-empty `display` ships the `cocoa` platform plugin.

`qt_bundle` takes:

- `binary`: the `qt_cc_binary`.
- `qml_modules`: import modules to ship, none by default. A module missing from the import tree fails analysis.
- `display`: display platforms to ship, `xcb` and `wayland`. Each adds its
  platform plugin and the libraries it needs. `xcb` also ships the
  `glx` and `egl` GL integration plugins that Qt Quick loads for an OpenGL
  context. `wayland` likewise ships the `wayland-egl` graphics integration
  plugin and `libwayland-egl`. Defaults to none.
- `plugins`: plugin types to ship, `imageformats`, `platformthemes` and `tls`.
  Each adds its plugins and the libraries they need. Defaults to none. The
  `tls` OpenSSL backend loads the host's OpenSSL 3 `libssl.so.3` at run time.
- `licenses`: extra license texts to ship, such as `fmt/LICENSE` for a
  bundled library. Each path needs a `licenses/<name>/` directory and
  lands under `licenses/<name>/`.
- `qt`: the Qt SDK repository. Leave it out to use the Qt SDK rules_dx pins.

`qt_bundle_runtime` holds the Windows DLLs of a `qt_bundle` and a
`qt.conf` that points Qt at `resources/`, so `consumer_archive` puts them
next to the executable. It ships nothing on cells without DLLs.

`qt_consumer_archive` takes the arguments of `consumer_archive`. It
records the os and cpu of the target platform, and `runtime` gains the
OS runtime of the targeted cell. `min_runtime` defaults to the minimum
runtime of the targeted cell: `glibc-2.34` on `linux_x86_64`,
`glibc-2.39` on `linux_arm64` and `macos-14.4` on `macos_arm64`.

`qt_cc_binary` links with RPATH `$ORIGIN/resources/lib`, so the extracted
archive finds its libraries from any directory, with no environment
variables set. Qt finds
`resources/qml` from the location of `libQt6Core`. A `qt.conf` beside the
binary overrides these paths.

## Toolchain

### Setup

Adding `rules_dx` is all you need. Every Qt module (`qtbase`,
`qtdeclarative`, `qttools`) is declared, and Bazel fetches nothing until a
target needs it. `qttools` carries only `lrelease`. To download from a
mirror, call `toolchain` in your root `MODULE.bazel`:

```python
qt = use_extension("@rules_dx//qt:extensions.bzl", "qt")
qt.toolchain(
    mirror = "https://mirror.example/qtsdkrepository",
)
```

`toolchain` takes:

- `mirror`: an https mirror of `download.qt.io/online/qtsdkrepository`.
- `runtime_mirror`: an https mirror of `vault.almalinux.org`, with its
  `9.6/` and `10.1/` `BaseOS/` and `AppStream/` trees.

`toolchain` is optional. Only the one tag of the root module counts. The
`toolchain` and `cell` tags of a dependency are ignored.

Qt tools start through a small native launcher, the pinned rules_dx
launcher for the host. To build it from source instead, which needs Rust
and C toolchains, add this to the `.bazelrc`:

```text
common --@rules_dx//config:prebuilt=false
```

That builds every prebuilt rules_dx tool from source.

### Your own cell

Declare your own cell with `qt.cell` in your root `MODULE.bazel`:

```python
qt.cell(
    name = "custom_x86_64",
    constraints = [
        "@platforms//os:linux",
        "@platforms//cpu:x86_64",
        "//platforms:custom",
    ],
    spec = "//third_party/qt:custom_x86_64.json",
)
```

`cell` takes:

- `name`: lowercase letters, digits and `_`. Each Qt module of the cell
  (`qtbase`, `qtdeclarative`, `qttools`) is fetched into
  `@dx_qt_<name>_<module>` when a target needs it, and `@dx_qt//:core` and
  the other targets route to the module that owns them.
  A pinned cell of the same name (`linux_x86_64`, `linux_arm64`,
  `macos_arm64`, `windows_arm64`, `windows_x86_64`) is replaced.
- `constraints`: the platform constraints the cell serves. They must differ
  from every other cell's.
- `layout`: the file layout of the archives. Only `linux` (the default).
- `spec`: a `.json` file with `archives`, `directory`, `release` and
  `runtime`, and optionally `needs`: the `library`, `plugin` and
  `runtime_plugin` tables of what each shared object needs at run time.

Start from a pinned spec. This copies the `linux_x86_64` spec into your
repo:

```sh
bazel build @rules_dx//qt:linux_x86_64_cell
cp "$(bazel cquery --output=files @rules_dx//qt:linux_x86_64_cell)" third_party/qt/custom_x86_64.json
```

The spec is checked like the pinned cells. Every archive and runtime package
needs a sha256. Archives come from `mirror` (or `download.qt.io`) under
`directory`. Runtime packages come from `runtime_mirror` (or
`vault.almalinux.org`). The Qt release must be 6.12.0. Unknown keys fail.

Only the cells of the root module count. `qt_bundle` packages a cell only
when its spec carries `needs`, and those tables must match its archives.
Without them, `@dx_qt//:needs` fails analysis, the step where Bazel reads
BUILD files before it runs anything, and says why.

### Targets

| Target                                | Module          | What it is                                                                                    |
| ------------------------------------- | --------------- | --------------------------------------------------------------------------------------------- |
| `@dx_qt//:core`                       | `qtbase`        | QtCore headers and library                                                                    |
| `@dx_qt//:network`                    | `qtbase`        | QtNetwork headers and library                                                                 |
| `@dx_qt//:gui`                        | `qtbase`        | QtGui headers and library                                                                     |
| `@dx_qt//:widgets`                    | `qtbase`        | QtWidgets headers and library                                                                 |
| `@dx_qt//:test`                       | `qtbase`        | QtTest headers and library                                                                    |
| `@dx_qt//:test_private_headers`       | `qtbase`        | Private QtCore and QtTest headers that `count_tests` compiles against                         |
| `@dx_qt//:count_tests`                | `qtbase`        | Fails a QtTest program without a test function; `qt_cc_test` links it                         |
| `@dx_qt//:quick_test_private_headers` | `qtdeclarative` | Private QtQuickTest headers that `quick_test` compiles its test counter against               |
| `@dx_qt//:fonts`                      | `qtbase`        | `fonts.conf` and the DejaVu Sans fonts                                                        |
| `@dx_qt//:platforms`                  | `qtbase`        | `minimal` and `offscreen` platform plugins                                                    |
| `@dx_qt//:display_cocoa`              | `qtbase`        | `cocoa` platform plugin, macOS only                                                           |
| `@dx_qt//:display_wayland`            | `qtbase`        | `wayland` platform plugin, `xdg-shell`, `bradient` and `wayland-egl` plugins                  |
| `@dx_qt//:display_xcb`                | `qtbase`        | `xcb` platform plugin and its `glx` and `egl` GL integration plugins                          |
| `@dx_qt//:plugins_imageformats`       | `qtbase`        | `gif`, `ico` and `jpeg` image format plugins                                                  |
| `@dx_qt//:plugins_platformthemes`     | `qtbase`        | `xdgdesktopportal` platform theme plugin                                                      |
| `@dx_qt//:plugins_tls`                | `qtbase`        | `certonly` and `openssl` TLS backend plugins                                                  |
| `@dx_qt//:metatypes`                  | `qtdeclarative` | Qt module metatypes JSON                                                                      |
| `@dx_qt//:moc`                        | `qtbase`        | `moc` launcher                                                                                |
| `@dx_qt//:rcc`                        | `qtbase`        | `rcc` launcher                                                                                |
| `@dx_qt//:uic`                        | `qtbase`        | `uic` launcher                                                                                |
| `@dx_qt//:qml`                        | `qtdeclarative` | QtQml headers and library                                                                     |
| `@dx_qt//:quick`                      | `qtdeclarative` | QtQuick headers and library                                                                   |
| `@dx_qt//:quick_test`                 | `qtdeclarative` | QtQuickTest headers and library. Fails a program whose Qt Quick Test run has no test function |
| `@dx_qt//:qml_imports`                | `qtdeclarative` | QML import tree                                                                               |
| `@dx_qt//:qml_meta`                   | `qtdeclarative` | QtQmlMeta headers and library, which the QtQml import plugin loads                            |
| `@dx_qt//:qtqml_qmldir`               | `qtdeclarative` | `qml/QtQml/qmldir`, two levels below the import root                                          |
| `@dx_qt//:qmlformat`                  | `qtdeclarative` | `qmlformat` launcher                                                                          |
| `@dx_qt//:qmllint`                    | `qtdeclarative` | `qmllint` launcher                                                                            |
| `@dx_qt//:qmlformat_tool`             | `qtdeclarative` | `qmlformat` for `dx format`; skipped with a note on hosts with no Qt cell                     |
| `@dx_qt//:qmllint_tool`               | `qtdeclarative` | `qmllint` for `dx check`; skipped with a note on hosts with no Qt cell                        |
| `@dx_qt//:qmltyperegistrar`           | `qtdeclarative` | `qmltyperegistrar` launcher                                                                   |
| `@dx_qt//:lrelease`                   | `qttools`       | `lrelease` launcher                                                                           |
| `@dx_qt//:runtime`                    | every module    | Qt, ICU, closure and graphics stack shared libraries                                          |
| `@dx_qt//:licenses`                   | every module    | Qt, ICU and closure license texts                                                             |
| `@dx_qt//:sbom`                       | every module    | Qt SPDX documents                                                                             |
| `@dx_qt//:cxx_qt`                     | `qtbase`        | CXX-Qt 0.10.0 C++ runtime for `qt_rust_library`                                               |

A target fetches the repository of the module that owns it, and of the
modules that module requires. A module repository holds a copy of the
libraries, plugins and QML imports of the modules it requires.

### Gui, Widgets and Quick

A `qt_cc_binary` or `qt_cc_test` that links `gui` runs with the pinned
fonts and platform plugins: `bazel run` and `bazel test` set
`FONTCONFIG_PATH` and `QT_QPA_PLATFORM_PLUGIN_PATH`. Tests also set
`QT_QPA_PLATFORM=offscreen` and `QT_QUICK_BACKEND=software`, so they need no
display or GPU. For `bazel run`, pick the plugin yourself:

```sh
QT_QPA_PLATFORM=offscreen bazel run //app:viewer
```

`bazel run` and `bazel test` carry only the `minimal` and `offscreen`
platform plugins. Any other platform plugin fails with
`Could not find the Qt platform plugin`. `qt_bundle` ships `xcb` and
`wayland` through `display`.

They carry no image format, TLS or theme plugins either. To ship them,
list `imageformats`, `platformthemes` or `tls` in `plugins` on
`qt_cc_binary`, `qt_cc_test` or `qt_bundle`. On `qt_cc_binary` and
`qt_cc_test`, this also puts them on `QT_PLUGIN_PATH`. The target's `env`
overrides these variables.

Run Qt Quick Test suites through `quick_test_main`, and pass the `tst_*.qml`
files as `data`:

```python
qt_cc_test(
    name = "tally_quick_test",
    srcs = ["tally_quick_test.cc"],
    data = ["tst_tally.qml"],
    modules = ["quick_test"],
)
```

```cpp
#include <QtQuickTest/quicktest.h>

int main(int argc, char **argv) {
    return quick_test_main(argc, argv, "tally", "app");
}
```

The last argument is the test directory, relative to the workspace root.

A `qt_cc_test` with `test` or `quick_test` in `modules` fails when it has no
test function. `initTestCase` and `cleanupTestCase` do not count. Tests that
are skipped do count. A program that gets Qt Quick Test through a dependency
fails in the same way.

`dx lint` and `dx format` see only the hand-written C, C++ and QML files.
Generated `moc`, `uic`, `rcc` and registration sources are never checked.

### A test in one source file

A Qt test often holds its class, `QTEST_MAIN` and the include of its own `.moc`
file in one source:

```cpp
#include <QObject>
#include <QTest>

namespace {
class TestSum : public QObject {
  Q_OBJECT

private slots:
  void adds() { QCOMPARE(1 + 1, 2); }
};
} // namespace

QTEST_MAIN(TestSum)

#include "tst_sum.moc"
```

Write its target by hand, and list the source in both `srcs` and `moc_srcs`:

```python
load("@rules_dx//qt:defs.bzl", "qt_cc_test")

# gazelle:dx_ignore_import cc tst_sum.moc

qt_cc_test(
    name = "tst_sum",
    srcs = ["tst_sum.cpp"],
    moc_srcs = ["tst_sum.cpp"],
)
```

`moc` writes `<name>.moc` for each source in `moc_srcs`. Include it by that
name, without a folder. `dx generate` does not know the file, so without the
`dx_ignore_import` line it stops with `unresolved import "tst_sum.moc"`. With
the line, it keeps your target.

`qt_cc_library`, `qt_cc_binary` and `qt_qml_module` take `moc_srcs` too. Two
sources with the same file name, such as `a/tst_sum.cpp` and `b/tst_sum.cpp`,
need a target each. Put a class with `QML_ELEMENT` in a header in `moc_hdrs`:
`moc_srcs` registers no QML types.

### API docs

`dx docs` documents the `hdrs` and `moc_hdrs` of each `qt_cc_library` and
`qt_qml_module`, with the properties, signals and slots of each class. A
`qt_rust_library` gets the docs of its Rust crate. To build the docs of one
library, run `bazel build //path:lib.docs`.

### Rust

`qt_rust_library` builds a Rust crate with CXX-Qt bridges and the Qt C++
library generated from them. Load it from `@rules_dx//qt:defs.bzl`:

```python
load("@rules_dx//qt:rust.bzl", "qt_rust_library")

qt_rust_library(
    name = "model",
    srcs = ["lib.rs"],
    bridges = ["ledger_model.rs"],
    crate_root = "lib.rs",
    uri = "Ledger.Model",
    deps = ["//ledger"],
)
```

Each bridge file holds one `#[cxx_qt::bridge]` module. `dx qt_rust_bridge`,
built from CXX-Qt 0.10.0 and cxx 1.0.205, writes, per bridge,
`<name>.cxxqt.h`, `<name>.cxxqt.cpp`, `<name>.cxx.h` and `<name>.cxx.cpp`
next to the bridge. Include the QObject header as
`"<package>/<name>.cxxqt.h"`. `moc` and `qmltyperegistrar` run on it, so a
`#[qml_element]` type joins the `uri` module.

Attributes:

- `bridges`: one or more `.rs` files with one bridge each. They must sit in
  the target's package directory, not a subdirectory.
- `srcs`, `crate_root`, `crate_name`, `crate_features`, `rustc_flags`, `deps`:
  the Rust crate. It builds as `<name>_rust`, a `rust_static_library` with the
  `cxx` and `cxx-qt` crates added and `allow_unsafe_code = True`.
- `cxx`, `cxx_qt`: the `cxx` and `cxx-qt` crate targets. They default to the
  pinned crates; point them at your own to build against another version.
- `generator`: the bridge generator executable for `cxx_qt`. It defaults to
  `dx qt_rust_bridge`, built from cxx 1.0.205.
- `cc_deps`: C++ dependencies of the generated library.
- `uri`, `version`, `qml_srcs`, `qml_depends`, `modules`, `qt`, `copts`: as on
  `qt_qml_module`. `modules` defaults to `["qml"]` with a `uri`, else `["core"]`.

`qt_rust_cc_library` from `@rules_dx//qt:defs.bzl` builds only the C++
side for an existing Rust static library, passed as `rust`.

Rules for bridges:

- Link one `qt_rust_library` per binary, since each carries the Rust
  standard library. Put all bridges of an app in it.
- CXX-Qt types from `cxx-qt-lib`, such as `QString`, are not available.
  Use `bool`, integer and float properties and arguments.
- Integer properties reach QML as `int`, `uint`, `short`, `ushort`,
  `qint8`, `quint8`, `qlonglong` or `qulonglong`.
- Mark properties that Rust owns `READ, NOTIFY`. QML writes to them then
  fail.
- A bridge error, such as a `NOTIFY` signal that does not exist, fails
  the `QtRustBridge` action with `<file>:<line>:<column>`.

The generated C++ and `@dx_qt//:cxx_qt` call `cxxbridge1$205$...` symbols, so
the Rust crate must link `cxx` 1.0.205. Another `cxx` version fails at link
time unless you also pass a matching `generator`.

Builds that use no `qt_rust_library` fetch none of the CXX-Qt crates.

### Linking Qt

Build Qt code for a Qt platform, or for a platform with the same `@llvm`
constraints:

| Platform                        | `@llvm` constraints            |
| ------------------------------- | ------------------------------ |
| `@rules_dx//qt:qt_linux_x86_64` | `libstdcxx.11.5.0`, `gnu.2.34` |
| `@rules_dx//qt:qt_linux_arm64`  | `libstdcxx.14.3.0`, `gnu.2.39` |

To use plain `cc_binary` instead of the `qt_` rules, compile with
`-fPIC` and link dynamically:

```python
cc_binary(
    name = "app",
    srcs = ["main.cc"],
    copts = ["-fPIC"],
    linkstatic = False,
    deps = ["@dx_qt//:qml"],
)
```

The launchers set `LD_LIBRARY_PATH` to the pinned closure and drop
`QT_PLUGIN_PATH`, `QML_IMPORT_PATH`, `QML2_IMPORT_PATH`, `QT_CONF_PATH`
and `QT_QPA_PLATFORM_PLUGIN_PATH`. Only glibc comes from the host: 2.34 or
newer on x86_64, 2.39 or newer on arm64.

### Toolchain

rules_dx declares the Qt SDK and registers its toolchains. You add no
`register_toolchains` line. The tags you may add are `qt.toolchain`
and `qt.cell`.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).

`qt_cc_binary`, `qt_cc_test` and `qt_bundle` take one platform in
`platforms`, such as `["linux_arm64"]`. Without it, on a host build,
they build for the Qt platform of the host, with MSVC on Windows. Other
Qt targets on Windows need `--//cc:compiler=msvc`. Without it, they are
incompatible and skipped. Other platforms fail analysis and list the
supported cells.

On a host build, `dx check`, `dx format`, `dx lint` and `dx typecheck` check
every Qt target for the Qt platform of the host. You need no `--platforms`,
also for a library.

A real display and GPU rendering are not supported. Fetching needs a
Linux x86_64 or Linux arm64 host.
