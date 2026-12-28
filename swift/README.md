# Swift

This directory helps you build, run and test Swift code with rules_dx.
The [Swift page](https://devhusdk.github.io/rules_dx/docs/languages/swift.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Swift packages

List your packages in `Package.swift`. Then:

1. In `MODULE.bazel`, declare the lock that step 2 writes:

   ```starlark
   swiftpm = use_extension("@rules_dx//swift:extensions.bzl", "swiftpm")
   swiftpm.lock(
       name = "swiftpkg",
       lock = "//:swiftpm.lock.json",
   )
   use_repo(swiftpm, "swiftpkg")
   ```

   `@swiftpkg` is a hub: one Bazel repository that holds a target for every
   locked package.

2. Run `dx update --apply swiftpkg` on Linux or macOS. It picks the versions and
   writes `swiftpm.lock.json` and `Package.resolved` beside `Package.swift`.
3. Put a product in `deps` as `@swiftpkg//<package>:<product>`, for example
   `@swiftpkg//swift-argument-parser:ArgumentParser`.

To add another package, run
`dx add --apply swiftpkg:github.com/apple/swift-collections`. It edits
`Package.swift` and writes both files again. When you edit `Package.swift`
yourself, run step 2 again. When `swiftpm.lock.json` is missing, `dx init --apply`
and `dx generate --apply` add the stanza of step 1 and write both files. They keep
the pins of `Package.resolved` that meet `Package.swift`.

A package must be on github.com. The packages it depends on are locked with it.
A trait that one package asks of another is not turned on: add the other package to
your own `Package.swift` with that trait. A product that needs a macro, a plugin or
a binary target is left out.

A package compiles with the Swift settings its `Package.swift` declares: language
mode (4, 4.2, 5 or 6), upcoming and experimental features, default isolation, C++
interoperability, strict memory safety, defines, unsafe flags, and linked libraries
and frameworks. The C and C++ language standards it declares apply to its C and C++
targets, and the C++ one also to Swift targets with C++ interoperability. With
`--@rules_dx//cc:compiler=msvc`, a standard older than C11 or C++14 has no effect,
because `cl` has no option for it, and a GNU standard has no GNU extensions. A
setting with a condition applies on the platforms, in the
configuration (`release` is `-c opt`) and with the traits it names. Settings that
only change warnings have no effect.

A package gets its default traits, or the `traits:` that your `Package.swift`
asks for. Each enabled trait is also a define, as in SwiftPM.

`dx generate` fails and names the target for a setting or language mode it does not
know. The defaults below apply only to your own targets.

## Compiler defaults

Every target of yours compiles in Swift 6 mode with `-warnings-as-errors`,
`-strict-concurrency=complete` and these upcoming features: `ExistentialAny`,
`ImmutableWeakCaptures`, `InferIsolatedConformances`, `InternalImportsByDefault`,
`MemberImportVisibility` and `NonisolatedNonsendingByDefault`. They also get
`-strict-memory-safety` and the `ExplicitSendable` warnings.
`warnings_as_errors = False` keeps them as warnings. Turn a language feature off
on a single target:

```python
swift_library(
    name = "legacy",
    srcs = ["legacy.swift"],
    features = [
        "-swift.enable_v6",
        "-swift.upcoming.ExistentialAny",
    ],
    warnings_as_errors = False,
)
```

### Ignore one warning

Put `@diagnose` on the declaration that raises the warning. The group is the
name after `#` in the message:

```swift
@diagnose(ExplicitSendable, as: ignored, reason: "stays on the main actor")
public struct Point {}
```

This works for warnings such as `DeprecatedDeclaration`, `ExistentialAny`,
`ExplicitSendable`, `NoUsage`, `StrictMemorySafety` and `VariableNeverMutated`.
These are errors of Swift 6 itself, so `@diagnose` does not silence them:

| Error                                                 | Fix                                           |
| ----------------------------------------------------- | --------------------------------------------- |
| `MutableGlobalVariable`                               | Use `let`, an actor or `nonisolated(unsafe)`. |
| `SendingRisksDataRace`, `SendingClosureRisksDataRace` | Stop using the value after you send it.       |
| A public declaration uses an internal type            | Write `public import` for the module.         |
| A member comes from a module the file does not import | Import that module.                           |

## Tests

A `swift_test` that ends the process before its XCTest and Swift Testing tests
have run fails, also with `exit(0)`. A test with its own `main`
(`discover_tests = False`) keeps its exit code.

## Quality

### Format and lint

`swift_format` formats and `swift_lint` lints Swift sources with `swift-format`
from the pinned toolchain. Both are on by default and enable every
`swift-format` rule in both tools, including `AllPublicDeclarationsHaveDocumentation`
and `OmitExplicitReturns`. `swiftlint` is on by default too and reports likely
bugs that `swift-format` and the compiler miss.
`dx generate` adds a `swift_files` target for the Swift files that nothing
compiles, such as `Package.swift` and plugin files, so `dx format` and `dx lint`
cover them too.

To choose your own rules or layout, put a `.swift-format` in the workspace root.
See [configs you copy](../docs/cli/commands/config.md#configs-you-copy).

To turn the tools off, edit `MODULE.bazel`:

```starlark
dx = use_extension("@rules_dx//core:extensions.bzl", "dx")
dx.tools(
    language = "swift",
    format = ["-swift_format"],
    lint = ["-swift_lint", "-swiftlint"],
)
```

Then run them:

```sh
dx format --apply
dx lint
```

### Typecheck

`swiftc` typechecks Swift. `dx typecheck` replays the `SwiftCompile` action of each
`swift_library`, `swift_binary` and `swift_test` with `-typecheck`. It keeps
the module, search paths and `-D` flags and drops every output flag. It runs
the compiler the rule already uses and downloads nothing. Diagnostics point at
their source position. A `swiftc` failure without a parsed error fails the
run. Params files are rejected.

### Run or turn off one check

To run one check of one target, name both:

```sh
dx lint //app:greet
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each Swift target that takes sources also declares its checks as targets: `<name>.format`,
`<name>.lint` and `<name>.typecheck`. For `swift_fuzz_test` and `swift_bench`, they start
with `<name>_bin` instead of `<name>`. These names are reserved. If your `BUILD` file
already has a target with one of them, Bazel stops with an error that the name is already
used. Rename your target, or turn that check off with its tag.

### iOS-only libraries

A library that uses UIKit builds only for iOS. Say so in its `target_compatible_with`:

```python
swift_library(
    name = "phone",
    srcs = ["PhoneApp.swift"],
    target_compatible_with = ["@platforms//os:ios"],
)
```

On a Mac, `dx check` then checks it for the arm64 iOS simulator and the oldest iOS that
rules_dx supports. Set `min_os` on the library if it needs a newer iOS. A `select` in
`target_compatible_with` does not count as iOS-only: the check follows the platform of the
build. Linux and Windows have no iOS SDK, so dx says there that it did not check the library.

## Bench and fuzz

`swift_fuzz_test` builds a libFuzzer binary with AddressSanitizer and defines
`<name>_run` for `dx fuzz`. It runs on Linux only.

```python
load("@rules_dx//swift:defs.bzl", "swift_fuzz_test")

swift_fuzz_test(
    name = "parse_fuzz",
    srcs = ["parse.swift"],
)
```

Export `LLVMFuzzerTestOneInput` from the source with `@_cdecl`. The test
links the libFuzzer from the Swift toolchain.

`swift_bench` builds a `swift_binary` that times a loop with `dxBench` and
writes `dx-bench.json` for `dx bench`. It downloads no package-benchmark.
Put top-level code in a `main.swift`:

```python
load("@rules_dx//swift:defs.bzl", "swift_bench")

swift_bench(
    name = "parse_bench",
    srcs = ["main.swift"],
)
```

## API docs

`dx docs` documents every `swift_library` in scope. It reads the symbol graph
that `swift-symbolgraph-extract` from the Swift toolchain writes for the
public declarations, and the library's own `.swift` files. You install
nothing. Members that an extension adds to a
type from another module are not documented.

Build the API reference of one library:

```sh
bazel build :shapes.docs
```

Set these options on the `swift_library` to change it:

- `docs_package` is the package name in the API reference. It defaults to the
  library name.
- `docs_config` is an extra configuration name recorded on every symbol.

## Toolchain

### Writing targets

`swift_library`, `swift_binary` and `swift_test` build for Linux with no
`--platforms` or `--extra_execution_platforms` flags. To build for another
platform, list [platform names](../platforms/README.md) or the label of your own
platform in `platforms`:

```starlark
swift_binary(
    name = "tool",
    srcs = ["main.swift"],
    platforms = ["linux_arm64"],
)
```

### Programs with more than one file

Each target is its own module. `dx generate` puts `main.swift` in a `swift_binary` and the
other files of the folder in a `swift_library`. So `import` that library in `main.swift`,
and mark what you use from it `public`.

### Module names

You import a `swift_library` by its module name, which is the target name. Each
run of characters other than ASCII letters, digits and `_` becomes one `_`, or
nothing at the start and the end. A name that starts with a digit gets a `_` in
front, and so does `Swift` and a Swift keyword that `import` does not accept:

| Target name      | Module name      |
| ---------------- | ---------------- |
| `greeter`        | `greeter`        |
| `http-client.v2` | `http_client_v2` |
| `2fast`          | `_2fast`         |
| `default`        | `_default`       |

Set `module_name` to use another name:

```starlark
swift_library(
    name = "greeter",
    srcs = ["greeter.swift"],
    module_name = "Greeter",
)
```

The module of a `swift_binary` or `swift_test` is named after its package and
target: `//tools/greet:cli` gets `tools_greet_cli_upstream`. Set `module_name`
to use another name.

A build fails when a target and everything it links define one module name twice.
A C module, named with `swift_interop_hint`, counts too. The C part that a Swift
module takes in with `-import-underlying-module` in `copts` does not.
The error names both targets; set a different `module_name` on one of them.
`dx generate` keeps the `module_name` you wrote. It writes one only for the
`swift_binary` of a `Package.swift` target, and for a library of such a target
whose name differs from the name of its folder.

A `swift_test` can import the module of a `swift_binary`, as SwiftPM allows, but
a library cannot. `dx generate` adds the binary to the `deps` of a test that has
`@testable import App` when the `module_name` of the binary is `App`:

```starlark
swift_binary(
    name = "app",
    srcs = ["main.swift"],
    module_name = "App",
)

swift_test(
    name = "app_tests",
    srcs = ["AppTests.swift"],
    deps = [":app"],
)
```

`dx generate` also adds the `cc_library` that provides an imported C module,
when the library lists a `swift_interop_hint` of the same package with that
`module_name` in `aspect_hints`.

### Index store

Builds write no index store; build with
`--features=swift.index_while_building` to get one for your editor.

### Linux

- The compiler is the Swift 6.4.2 Ubuntu 22.04 archive from swift.org.
- Headers and C libraries come from a locked Ubuntu 22.04 package set.
- Libraries `swiftc` needs on the build host, such as `libncurses`, come from
  the same package set.
- LLDB, `sourcekit-lsp` and the Embedded Swift modules for systems other than
  Linux are left out of the unpacked toolchain. The Swift REPL needs LLDB, so
  it does not run.
- C++ resolution stays with `@llvm`.
- C++ code that a Swift program links compiles with libstdc++ 11.5, the C++ library
  of the Swift runtime. `-lz` links the zlib of the package set statically.

A Linux build host needs glibc 2.35 or newer. The Swift tools run on the host CPU
and build for `aarch64` and `x86_64` Linux alike. Binaries and tests link the
Swift runtime statically and need only the system C library.

### macOS arm64

On macOS, the rules build macOS and iOS targets with the Swift 6.4.2 macOS
package from swift.org, pinned by sha256. The first Swift build downloads about
1.6 GB and unpacks 2.7 GB. The build host needs macOS 13 or newer.

The SDKs, the linker and the C/C++ toolchain come from the Xcode installed on
the host, so install Xcode first. Your `MODULE.bazel` needs no edits. Binaries
link the Swift runtime of the operating system dynamically.

- macOS tests use the Swift Testing library of the Swift package. They need a
  macOS deployment target of 14 or newer.
- iOS tests use the Swift Testing library and macros of Xcode, because swift.org
  ships none for iOS.
- With Xcode 16, a binary that uses `Span` needs macOS 26 or iOS 26 to start.
- LLDB, `sourcekit-lsp`, `clangd`, `lld`, most LLVM tools and the Embedded Swift
  modules are left out of the unpacked toolchain. The Swift REPL needs LLDB, so
  it does not run.

```sh
dx build //app:hello
dx test //app:tests
```

Intel Macs are not supported.

A macOS arm64 host also builds binaries for `aarch64` and `x86_64` Linux: list
the platform in `platforms`, as [Writing targets](#writing-targets) shows. The
first Linux build also downloads the Linux archive for the target CPU from
swift.org. These builds need macOS 15 or newer,
and the macros of Foundation, such as `#Predicate`, do not compile in them.

### Windows x86_64

On a Windows x86_64 host, the rules build with the Swift 6.4.2 Windows
installer from swift.org, pinned by sha256. The first Swift build downloads
the 2 GB installer, and rules_swift's `standalone_toolchain` unpacks it with
its pinned PowerShell and 7-Zip.
Nothing is installed on the host and no host program runs. The toolchain is
the `Asserts` one from the installer. The fetch fails unless `swiftc.exe` and
`swiftCore.dll` are PE images for the host architecture. The SDK files of
other CPUs and the tools for systems other than Windows are left out of the
unpacked toolchain.

Swift targets link with MSVC, so accept the Visual Studio Build Tools
license, as the [C and C++ README](https://github.com/devhusdk/rules_dx/blob/main/cc/README.md#msvc) shows. Binaries link the Swift runtime dynamically and
always link the dynamic CRT, also as `rust_test` data. The Swift runtime,
XCTest and Swift Testing DLLs sit next to each executable, so Swift binaries
and tests run as `sh_test` or `rust_test` data.

### Windows arm64

A Windows arm64 host uses the Swift 6.4.2 `windows10-arm64` installer, pinned
by sha256 and unpacked the same way.

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).
