"""Generated from every dx_pins tag by //core/modules:pins_data; refresh with dx run //core/modules:update_pins_data."""

visibility("//...")

def quality_data():
    """Returns the decoded pins.json of every dx_quality_* data tag by tag name."""
    return json.decode(r"""
{
  "dx_quality_pins": {
    "sources": {
      "avro_tools": {
        "downloaded_file_path": "avro-tools.jar",
        "kind": "file",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/apache/avro/blob/HEAD/LICENSE.txt"
          }
        ],
        "repo": "jvm_avro_tools",
        "sha256": "6220e8bc089aaf917cdad4cd358bd651fc0394c0e5ddb8b36da402012c294a68",
        "tool": "avro_tools",
        "urls": [
          "https://repo1.maven.org/maven2/org/apache/avro/avro-tools/{version}/avro-tools-{version}.jar"
        ],
        "version": "1.12.2"
      },
      "bisect_ppx": {
        "kind": "duniverse",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/aantron/bisect_ppx/blob/{version}/LICENSE.md"
          }
        ],
        "tool": "bisect_ppx",
        "version": "2.8.3"
      },
      "detekt": {
        "downloaded_file_path": "detekt.jar",
        "kind": "file",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/detekt/detekt/blob/HEAD/LICENSE"
          }
        ],
        "repo": "jvm_detekt",
        "sha256": "3afe89a11120303c73c9bdda3d8fe558dd9070a6937d27819ddc04b275381245",
        "tool": "detekt",
        "urls": [
          "https://repo1.maven.org/maven2/io/gitlab/arturbosch/detekt/detekt-cli/{version}/detekt-cli-{version}-all.jar"
        ],
        "version": "1.23.8"
      },
      "google_java_format": {
        "downloaded_file_path": "google-java-format.jar",
        "kind": "file",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/google-java-format/blob/HEAD/LICENSE"
          }
        ],
        "repo": "jvm_google_java_format",
        "sha256": "bfb7f9ead6cd328389bc2da53860443bc0e805dfd08cc889bfdf43b26cb2a6e8",
        "tool": "google_java_format",
        "urls": [
          "https://repo1.maven.org/maven2/com/google/googlejavaformat/google-java-format/{version}/google-java-format-{version}-all-deps.jar",
          "https://maven-central.storage-download.googleapis.com/maven2/com/google/googlejavaformat/google-java-format/{version}/google-java-format-{version}-all-deps.jar"
        ],
        "version": "1.35.0"
      },
      "ktfmt": {
        "downloaded_file_path": "ktfmt.jar",
        "kind": "file",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/facebook/ktfmt/blob/HEAD/LICENSE"
          }
        ],
        "repo": "jvm_ktfmt",
        "sha256": "a015521ddb1c7a80c41edb56b91b4a231439592ffd2e85ac866ff8134c37c112",
        "tool": "ktfmt",
        "urls": [
          "https://repo1.maven.org/maven2/com/facebook/ktfmt/{version}/ktfmt-{version}-with-dependencies.jar",
          "https://maven-central.storage-download.googleapis.com/maven2/com/facebook/ktfmt/{version}/ktfmt-{version}-with-dependencies.jar"
        ],
        "version": "0.63"
      },
      "odoc": {
        "kind": "duniverse",
        "licenses": [
          {
            "name": "ISC",
            "source": "https://github.com/ocaml/odoc/blob/{version}/LICENSE"
          }
        ],
        "tool": "odoc",
        "version": "3.2.2"
      },
      "pkl_lsp": {
        "downloaded_file_path": "pkl-lsp.jar",
        "kind": "file",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/apple/pkl-lsp/blob/{version}/LICENSE.txt"
          }
        ],
        "repo": "jvm_pkl_lsp",
        "sha256": "41d74d907520d0a5051aea128b145e3c39695cf83a384e46d98c74eee2d39592",
        "tool": "pkl-lsp",
        "urls": [
          "https://github.com/apple/pkl-lsp/releases/download/{version}/pkl-lsp-{version}.jar"
        ],
        "version": "0.9.0"
      },
      "spotbugs": {
        "build_file": "//java/private:spotbugs_dist.BUILD.bazel",
        "kind": "archive",
        "licenses": [
          {
            "name": "LGPL-2.1-only",
            "source": "https://github.com/spotbugs/spotbugs/blob/HEAD/spotbugs/licenses/LICENSE.txt"
          }
        ],
        "repo": "jvm_spotbugs_dist",
        "sha256": "cce3244900cc215ccd9f5a8db29ed9468fc47824faf662f4fad005343d96007e",
        "strip_prefix": "spotbugs-{version}",
        "tool": "spotbugs",
        "urls": [
          "https://github.com/spotbugs/spotbugs/releases/download/{version}/spotbugs-{version}.tgz"
        ],
        "version": "4.10.5"
      },
      "tree_sitter": {
        "build_file": "//java/private:tree_sitter.BUILD.bazel",
        "kind": "archive",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tree-sitter/tree-sitter/blob/v{version}/LICENSE"
          }
        ],
        "repo": "jvm_tree_sitter",
        "sha256": "e6826b7533ec3a885aba598377a6d20b5a6321ff3db76968e960c2352d3a5077",
        "strip_prefix": "tree-sitter-{version}",
        "tool": "tree-sitter",
        "urls": [
          "https://github.com/tree-sitter/tree-sitter/archive/refs/tags/v{version}.tar.gz"
        ],
        "version": "0.26.8"
      },
      "tree_sitter_pkl": {
        "build_file": "//java/private:tree_sitter_pkl.BUILD.bazel",
        "kind": "archive",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/apple/tree-sitter-pkl/blob/v{version}/LICENSE.txt"
          }
        ],
        "patches": [
          "//patches/tree_sitter_pkl:unused_clang_cl.patch"
        ],
        "repo": "jvm_tree_sitter_pkl",
        "sha256": "28e2ba932d889997488ab15635039b5f016292c12872a1f717f4ff11c4176ef8",
        "strip_prefix": "tree-sitter-pkl-{version}",
        "tool": "tree-sitter-pkl",
        "urls": [
          "https://github.com/apple/tree-sitter-pkl/archive/refs/tags/v{version}.tar.gz"
        ],
        "version": "0.22.0"
      },
      "write_good": {
        "build_file": "//core/quality/artifacts:write_good.BUILD.bazel",
        "kind": "archive",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/errata-ai/write-good/blob/v{version}/LICENSE"
          }
        ],
        "repo": "dx_vale_write_good",
        "sha256": "2960ef10861ddc7dc76292a4967eb3789bf05ca24f862042f6d15f53332887f0",
        "strip_prefix": "write-good",
        "tool": "write-good",
        "urls": [
          "https://github.com/errata-ai/write-good/releases/download/v{version}/write-good.zip"
        ],
        "version": "0.4.1"
      },
      "zanuda": {
        "kind": "duniverse",
        "licenses": [
          {
            "name": "LGPL-3.0-only",
            "source": "https://github.com/Kakadu/zanuda/blob/HEAD/LICENSE"
          }
        ],
        "ocaml_ranges": [
          [
            "4.14.2",
            "5.0.0"
          ],
          [
            "5.3.0",
            "5.4.0"
          ],
          [
            "5.5.0",
            "5.6.0"
          ]
        ],
        "tool": "zanuda",
        "version": "2.1.0"
      }
    },
    "tools": {
      "actionlint": {
        "cells": {
          "linux_arm64": {
            "asset": "actionlint_{version}_linux_arm64.tar.gz",
            "checksums_url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "actionlint",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_linux_arm64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "actionlint_{version}_linux_amd64.tar.gz",
            "checksums_url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "actionlint",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_linux_amd64.tar.gz"
          },
          "macos_arm64": {
            "asset": "actionlint_{version}_darwin_arm64.tar.gz",
            "checksums_url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "actionlint",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_darwin_arm64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "actionlint_{version}_darwin_amd64.tar.gz",
            "checksums_url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "actionlint",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_darwin_amd64.tar.gz"
          },
          "windows_arm64": {
            "asset": "actionlint_{version}_windows_arm64.zip",
            "checksums_url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "actionlint.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_windows_arm64.zip"
          },
          "windows_x86_64": {
            "asset": "actionlint_{version}_windows_amd64.zip",
            "checksums_url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "actionlint.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/rhysd/actionlint/releases/download/v{version}/actionlint_{version}_windows_amd64.zip"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/rhysd/actionlint/blob/v{version}/LICENSE.txt"
          }
        ],
        "release_page": "https://github.com/rhysd/actionlint/releases/tag/v{version}",
        "version": "1.7.12"
      },
      "ast_grep": {
        "cells": {
          "linux_arm64": {
            "asset": "app-aarch64-unknown-linux-gnu.zip",
            "cpu": "arm64",
            "executable": "ast-grep",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/ast-grep/ast-grep/releases/download/{version}/app-aarch64-unknown-linux-gnu.zip"
          },
          "linux_x86_64": {
            "asset": "app-x86_64-unknown-linux-gnu.zip",
            "cpu": "x86_64",
            "executable": "ast-grep",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/ast-grep/ast-grep/releases/download/{version}/app-x86_64-unknown-linux-gnu.zip"
          },
          "macos_arm64": {
            "asset": "app-aarch64-apple-darwin.zip",
            "cpu": "arm64",
            "executable": "ast-grep",
            "kind": "zip",
            "os": "macos",
            "url": "https://github.com/ast-grep/ast-grep/releases/download/{version}/app-aarch64-apple-darwin.zip"
          },
          "macos_x86_64": {
            "asset": "app-x86_64-apple-darwin.zip",
            "cpu": "x86_64",
            "executable": "ast-grep",
            "kind": "zip",
            "os": "macos",
            "url": "https://github.com/ast-grep/ast-grep/releases/download/{version}/app-x86_64-apple-darwin.zip"
          },
          "windows_arm64": {
            "asset": "app-aarch64-pc-windows-msvc.zip",
            "cpu": "arm64",
            "executable": "ast-grep.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/ast-grep/ast-grep/releases/download/{version}/app-aarch64-pc-windows-msvc.zip"
          },
          "windows_x86_64": {
            "asset": "app-x86_64-pc-windows-msvc.zip",
            "cpu": "x86_64",
            "executable": "ast-grep.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/ast-grep/ast-grep/releases/download/{version}/app-x86_64-pc-windows-msvc.zip"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/ast-grep/ast-grep/blob/{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/ast-grep/ast-grep/releases/tag/{version}",
        "version": "0.51.4"
      },
      "bicep": {
        "cells": {
          "linux_arm64": {
            "asset": "bicep-linux-arm64",
            "cpu": "arm64",
            "executable": "bicep-linux-arm64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/Azure/bicep/releases/download/v{version}/bicep-linux-arm64"
          },
          "linux_x86_64": {
            "asset": "bicep-linux-x64",
            "cpu": "x86_64",
            "executable": "bicep-linux-x64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/Azure/bicep/releases/download/v{version}/bicep-linux-x64"
          },
          "macos_arm64": {
            "asset": "bicep-osx-arm64",
            "cpu": "arm64",
            "executable": "bicep-osx-arm64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/Azure/bicep/releases/download/v{version}/bicep-osx-arm64"
          },
          "macos_x86_64": {
            "asset": "bicep-osx-x64",
            "cpu": "x86_64",
            "executable": "bicep-osx-x64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/Azure/bicep/releases/download/v{version}/bicep-osx-x64"
          },
          "windows_arm64": {
            "asset": "bicep-win-arm64.exe",
            "cpu": "arm64",
            "executable": "bicep-win-arm64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/Azure/bicep/releases/download/v{version}/bicep-win-arm64.exe"
          },
          "windows_x86_64": {
            "asset": "bicep-win-x64.exe",
            "cpu": "x86_64",
            "executable": "bicep-win-x64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/Azure/bicep/releases/download/v{version}/bicep-win-x64.exe"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/Azure/bicep/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/Azure/bicep/releases/tag/v{version}",
        "version": "0.49.2"
      },
      "biome": {
        "cells": {
          "linux_arm64": {
            "asset": "cli-linux-arm64-{version}.tgz",
            "cpu": "arm64",
            "executable": "package/biome",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://registry.npmjs.org/@biomejs/cli-linux-arm64/-/cli-linux-arm64-{version}.tgz"
          },
          "linux_x86_64": {
            "asset": "cli-linux-x64-{version}.tgz",
            "cpu": "x86_64",
            "executable": "package/biome",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://registry.npmjs.org/@biomejs/cli-linux-x64/-/cli-linux-x64-{version}.tgz"
          },
          "macos_arm64": {
            "asset": "cli-darwin-arm64-{version}.tgz",
            "cpu": "arm64",
            "executable": "package/biome",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://registry.npmjs.org/@biomejs/cli-darwin-arm64/-/cli-darwin-arm64-{version}.tgz"
          },
          "macos_x86_64": {
            "asset": "cli-darwin-x64-{version}.tgz",
            "cpu": "x86_64",
            "executable": "package/biome",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://registry.npmjs.org/@biomejs/cli-darwin-x64/-/cli-darwin-x64-{version}.tgz"
          },
          "windows_arm64": {
            "asset": "cli-win32-arm64-{version}.tgz",
            "cpu": "arm64",
            "executable": "package/biome.exe",
            "kind": "tar.gz",
            "os": "windows",
            "url": "https://registry.npmjs.org/@biomejs/cli-win32-arm64/-/cli-win32-arm64-{version}.tgz"
          },
          "windows_x86_64": {
            "asset": "cli-win32-x64-{version}.tgz",
            "cpu": "x86_64",
            "executable": "package/biome.exe",
            "kind": "tar.gz",
            "os": "windows",
            "url": "https://registry.npmjs.org/@biomejs/cli-win32-x64/-/cli-win32-x64-{version}.tgz"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-APACHE"
          }
        ],
        "release_page": "https://github.com/biomejs/biome/releases/tag/@biomejs/biome@{version}",
        "version": "2.6.6"
      },
      "buf": {
        "cells": {
          "linux_arm64": {
            "asset": "buf-Linux-aarch64",
            "checksums_url": "https://github.com/bufbuild/buf/releases/download/v{version}/sha256.txt",
            "cpu": "arm64",
            "executable": "buf-Linux-aarch64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/bufbuild/buf/releases/download/v{version}/buf-Linux-aarch64"
          },
          "linux_x86_64": {
            "asset": "buf-Linux-x86_64",
            "checksums_url": "https://github.com/bufbuild/buf/releases/download/v{version}/sha256.txt",
            "cpu": "x86_64",
            "executable": "buf-Linux-x86_64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/bufbuild/buf/releases/download/v{version}/buf-Linux-x86_64"
          },
          "macos_arm64": {
            "asset": "buf-Darwin-arm64",
            "checksums_url": "https://github.com/bufbuild/buf/releases/download/v{version}/sha256.txt",
            "cpu": "arm64",
            "executable": "buf-Darwin-arm64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/bufbuild/buf/releases/download/v{version}/buf-Darwin-arm64"
          },
          "macos_x86_64": {
            "asset": "buf-Darwin-x86_64",
            "checksums_url": "https://github.com/bufbuild/buf/releases/download/v{version}/sha256.txt",
            "cpu": "x86_64",
            "executable": "buf-Darwin-x86_64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/bufbuild/buf/releases/download/v{version}/buf-Darwin-x86_64"
          },
          "windows_arm64": {
            "asset": "buf-Windows-arm64.exe",
            "checksums_url": "https://github.com/bufbuild/buf/releases/download/v{version}/sha256.txt",
            "cpu": "arm64",
            "executable": "buf-Windows-arm64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/bufbuild/buf/releases/download/v{version}/buf-Windows-arm64.exe"
          },
          "windows_x86_64": {
            "asset": "buf-Windows-x86_64.exe",
            "checksums_url": "https://github.com/bufbuild/buf/releases/download/v{version}/sha256.txt",
            "cpu": "x86_64",
            "executable": "buf-Windows-x86_64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/bufbuild/buf/releases/download/v{version}/buf-Windows-x86_64.exe"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bufbuild/buf/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/bufbuild/buf/releases/tag/v{version}",
        "version": "1.75.0"
      },
      "buildifier": {
        "cells": {
          "linux_arm64": {
            "asset": "buildifier-linux-arm64",
            "cpu": "arm64",
            "executable": "buildifier-linux-arm64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/bazel-contrib/buildtools/releases/download/v{version}/buildifier-linux-arm64"
          },
          "linux_x86_64": {
            "asset": "buildifier-linux-amd64",
            "cpu": "x86_64",
            "executable": "buildifier-linux-amd64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/bazel-contrib/buildtools/releases/download/v{version}/buildifier-linux-amd64"
          },
          "macos_arm64": {
            "asset": "buildifier-darwin-arm64",
            "cpu": "arm64",
            "executable": "buildifier-darwin-arm64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/bazel-contrib/buildtools/releases/download/v{version}/buildifier-darwin-arm64"
          },
          "macos_x86_64": {
            "asset": "buildifier-darwin-amd64",
            "cpu": "x86_64",
            "executable": "buildifier-darwin-amd64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/bazel-contrib/buildtools/releases/download/v{version}/buildifier-darwin-amd64"
          },
          "windows_arm64": {
            "asset": "buildifier-windows-arm64.exe",
            "cpu": "arm64",
            "executable": "buildifier-windows-arm64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/bazel-contrib/buildtools/releases/download/v{version}/buildifier-windows-arm64.exe"
          },
          "windows_x86_64": {
            "asset": "buildifier-windows-amd64.exe",
            "cpu": "x86_64",
            "executable": "buildifier-windows-amd64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/bazel-contrib/buildtools/releases/download/v{version}/buildifier-windows-amd64.exe"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bazel-contrib/buildtools/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/bazel-contrib/buildtools/releases/tag/v{version}",
        "version": "10.2.0"
      },
      "cargo_deny": {
        "cells": {
          "linux_arm64": {
            "asset": "cargo-deny-{version}-aarch64-unknown-linux-musl.tar.gz",
            "checksums_url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/{version}/cargo-deny-{version}-aarch64-unknown-linux-musl.tar.gz.sha256",
            "cpu": "arm64",
            "executable": "cargo-deny-{version}-aarch64-unknown-linux-musl/cargo-deny",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/{version}/cargo-deny-{version}-aarch64-unknown-linux-musl.tar.gz"
          },
          "linux_x86_64": {
            "asset": "cargo-deny-{version}-x86_64-unknown-linux-musl.tar.gz",
            "checksums_url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/{version}/cargo-deny-{version}-x86_64-unknown-linux-musl.tar.gz.sha256",
            "cpu": "x86_64",
            "executable": "cargo-deny-{version}-x86_64-unknown-linux-musl/cargo-deny",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/{version}/cargo-deny-{version}-x86_64-unknown-linux-musl.tar.gz"
          },
          "macos_arm64": {
            "asset": "cargo-deny-{version}-aarch64-apple-darwin.tar.gz",
            "checksums_url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/{version}/cargo-deny-{version}-aarch64-apple-darwin.tar.gz.sha256",
            "cpu": "arm64",
            "executable": "cargo-deny-{version}-aarch64-apple-darwin/cargo-deny",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/{version}/cargo-deny-{version}-aarch64-apple-darwin.tar.gz"
          },
          "windows_x86_64": {
            "asset": "cargo-deny-{version}-x86_64-pc-windows-msvc.tar.gz",
            "checksums_url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/{version}/cargo-deny-{version}-x86_64-pc-windows-msvc.tar.gz.sha256",
            "cpu": "x86_64",
            "executable": "cargo-deny-{version}-x86_64-pc-windows-msvc/cargo-deny.exe",
            "kind": "tar.gz",
            "os": "windows",
            "url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/{version}/cargo-deny-{version}-x86_64-pc-windows-msvc.tar.gz"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/EmbarkStudios/cargo-deny/blob/{version}/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/EmbarkStudios/cargo-deny/blob/{version}/LICENSE-APACHE"
          }
        ],
        "release_page": "https://github.com/EmbarkStudios/cargo-deny/releases/tag/{version}",
        "version": "0.22.2"
      },
      "checkmake": {
        "cells": {
          "linux_arm64": {
            "asset": "checkmake-v{version}.linux.arm64",
            "checksums_url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "checkmake-v{version}.linux.arm64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checkmake-v{version}.linux.arm64"
          },
          "linux_x86_64": {
            "asset": "checkmake-v{version}.linux.amd64",
            "checksums_url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "checkmake-v{version}.linux.amd64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checkmake-v{version}.linux.amd64"
          },
          "macos_arm64": {
            "asset": "checkmake-v{version}.darwin.arm64",
            "checksums_url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "checkmake-v{version}.darwin.arm64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checkmake-v{version}.darwin.arm64"
          },
          "macos_x86_64": {
            "asset": "checkmake-v{version}.darwin.amd64",
            "checksums_url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "checkmake-v{version}.darwin.amd64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checkmake-v{version}.darwin.amd64"
          },
          "windows_arm64": {
            "asset": "checkmake-v{version}.windows.arm64.exe",
            "checksums_url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "checkmake-v{version}.windows.arm64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checkmake-v{version}.windows.arm64.exe"
          },
          "windows_x86_64": {
            "asset": "checkmake-v{version}.windows.amd64.exe",
            "checksums_url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "checkmake-v{version}.windows.amd64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/checkmake/checkmake/releases/download/v{version}/checkmake-v{version}.windows.amd64.exe"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/checkmake/checkmake/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/checkmake/checkmake/releases/tag/v{version}",
        "version": "0.3.2"
      },
      "chktex": {
        "cells": {
          "linux_arm64": {
            "asset": "chktex.aarch64-linux.tar.xz",
            "cpu": "arm64",
            "executable": "bin/aarch64-linux/chktex",
            "kind": "tar.xz",
            "links": "skip",
            "os": "linux",
            "runtime": [
              {
                "asset": "chktex.tar.xz",
                "kind": "tar.xz",
                "member": "texmf-dist/chktex/chktexrc",
                "path": "texmf-dist/chktex/chktexrc",
                "tlpdb": "chktex",
                "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/chktex.tar.xz"
              },
              {
                "content": "TEXMFMAIN = $SELFAUTOPARENT/texmf-dist\n",
                "path": "texmf-dist/web2c/texmf.cnf"
              }
            ],
            "tlpdb": "chktex.aarch64-linux",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/chktex.aarch64-linux.tar.xz"
          },
          "linux_x86_64": {
            "asset": "chktex.x86_64-linux.tar.xz",
            "cpu": "x86_64",
            "executable": "bin/x86_64-linux/chktex",
            "kind": "tar.xz",
            "links": "skip",
            "os": "linux",
            "runtime": [
              {
                "asset": "chktex.tar.xz",
                "kind": "tar.xz",
                "member": "texmf-dist/chktex/chktexrc",
                "path": "texmf-dist/chktex/chktexrc",
                "tlpdb": "chktex",
                "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/chktex.tar.xz"
              },
              {
                "content": "TEXMFMAIN = $SELFAUTOPARENT/texmf-dist\n",
                "path": "texmf-dist/web2c/texmf.cnf"
              }
            ],
            "tlpdb": "chktex.x86_64-linux",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/chktex.x86_64-linux.tar.xz"
          },
          "macos_arm64": {
            "asset": "chktex.universal-darwin.tar.xz",
            "cpu": "arm64",
            "executable": "bin/universal-darwin/chktex",
            "kind": "tar.xz",
            "links": "skip",
            "os": "macos",
            "runtime": [
              {
                "asset": "chktex.tar.xz",
                "kind": "tar.xz",
                "member": "texmf-dist/chktex/chktexrc",
                "path": "texmf-dist/chktex/chktexrc",
                "tlpdb": "chktex",
                "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/chktex.tar.xz"
              },
              {
                "content": "TEXMFMAIN = $SELFAUTOPARENT/texmf-dist\n",
                "path": "texmf-dist/web2c/texmf.cnf"
              }
            ],
            "tlpdb": "chktex.universal-darwin",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/chktex.universal-darwin.tar.xz"
          },
          "macos_x86_64": {
            "asset": "chktex.universal-darwin.tar.xz",
            "cpu": "x86_64",
            "executable": "bin/universal-darwin/chktex",
            "kind": "tar.xz",
            "links": "skip",
            "os": "macos",
            "runtime": [
              {
                "asset": "chktex.tar.xz",
                "kind": "tar.xz",
                "member": "texmf-dist/chktex/chktexrc",
                "path": "texmf-dist/chktex/chktexrc",
                "tlpdb": "chktex",
                "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/chktex.tar.xz"
              },
              {
                "content": "TEXMFMAIN = $SELFAUTOPARENT/texmf-dist\n",
                "path": "texmf-dist/web2c/texmf.cnf"
              }
            ],
            "tlpdb": "chktex.universal-darwin",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/chktex.universal-darwin.tar.xz"
          },
          "windows_x86_64": {
            "asset": "chktex.windows.tar.xz",
            "cpu": "x86_64",
            "executable": "bin/windows/chktex.exe",
            "kind": "tar.xz",
            "links": "skip",
            "os": "windows",
            "runtime": [
              {
                "asset": "chktex.tar.xz",
                "kind": "tar.xz",
                "member": "texmf-dist/chktex/chktexrc",
                "path": "texmf-dist/chktex/chktexrc",
                "tlpdb": "chktex",
                "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/chktex.tar.xz"
              },
              {
                "content": "TEXMFMAIN = $SELFAUTOPARENT/texmf-dist\n",
                "path": "texmf-dist/web2c/texmf.cnf"
              },
              {
                "asset": "kpathsea.windows.tar.xz",
                "kind": "tar.xz",
                "member": "bin/windows/kpathsealibw64.dll",
                "path": "bin/windows/kpathsealibw64.dll",
                "tlpdb": "kpathsea.windows",
                "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/kpathsea.windows.tar.xz"
              },
              {
                "asset": "kpathsea.windows.tar.xz",
                "kind": "tar.xz",
                "member": "bin/windows/msvcr100.dll",
                "path": "bin/windows/msvcr100.dll",
                "tlpdb": "kpathsea.windows",
                "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/kpathsea.windows.tar.xz"
              }
            ],
            "tlpdb": "chktex.windows",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/{version}/tlnet-final/archive/chktex.windows.tar.xz"
          }
        },
        "licenses": [
          {
            "name": "GPL-2.0-or-later",
            "source": "https://www.nongnu.org/chktex/"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://tug.org/texlive/LICENSE.TL"
          }
        ],
        "release_page": "https://tug.org/texlive/",
        "version": "2025"
      },
      "container_structure_test": {
        "cells": {
          "linux_arm64": {
            "asset": "container-structure-test-linux-arm64",
            "checksums_url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "container-structure-test-linux-arm64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v{version}/container-structure-test-linux-arm64"
          },
          "linux_x86_64": {
            "asset": "container-structure-test-linux-amd64",
            "checksums_url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "container-structure-test-linux-amd64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v{version}/container-structure-test-linux-amd64"
          },
          "macos_arm64": {
            "asset": "container-structure-test-darwin-arm64",
            "checksums_url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "container-structure-test-darwin-arm64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v{version}/container-structure-test-darwin-arm64"
          },
          "macos_x86_64": {
            "asset": "container-structure-test-darwin-amd64",
            "checksums_url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "container-structure-test-darwin-amd64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v{version}/container-structure-test-darwin-amd64"
          },
          "windows_x86_64": {
            "asset": "container-structure-test-windows-amd64.exe",
            "checksums_url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "container-structure-test-windows-amd64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v{version}/container-structure-test-windows-amd64.exe"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/GoogleContainerTools/container-structure-test/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/GoogleContainerTools/container-structure-test/releases/tag/v{version}",
        "version": "1.22.1"
      },
      "cue": {
        "cells": {
          "linux_arm64": {
            "asset": "cue_v{version}_linux_arm64.tar.gz",
            "cpu": "arm64",
            "executable": "cue",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/cue-lang/cue/releases/download/v{version}/cue_v{version}_linux_arm64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "cue_v{version}_linux_amd64.tar.gz",
            "cpu": "x86_64",
            "executable": "cue",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/cue-lang/cue/releases/download/v{version}/cue_v{version}_linux_amd64.tar.gz"
          },
          "macos_arm64": {
            "asset": "cue_v{version}_darwin_arm64.tar.gz",
            "cpu": "arm64",
            "executable": "cue",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/cue-lang/cue/releases/download/v{version}/cue_v{version}_darwin_arm64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "cue_v{version}_darwin_amd64.tar.gz",
            "cpu": "x86_64",
            "executable": "cue",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/cue-lang/cue/releases/download/v{version}/cue_v{version}_darwin_amd64.tar.gz"
          },
          "windows_arm64": {
            "asset": "cue_v{version}_windows_arm64.zip",
            "cpu": "arm64",
            "executable": "cue.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/cue-lang/cue/releases/download/v{version}/cue_v{version}_windows_arm64.zip"
          },
          "windows_x86_64": {
            "asset": "cue_v{version}_windows_amd64.zip",
            "cpu": "x86_64",
            "executable": "cue.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/cue-lang/cue/releases/download/v{version}/cue_v{version}_windows_amd64.zip"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/cue-lang/cue/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/cue-lang/cue/releases/tag/v{version}",
        "version": "0.17.1"
      },
      "fortitude": {
        "cells": {
          "linux_arm64": {
            "asset": "fortitude_lint-{version}-py3-none-musllinux_1_2_aarch64.whl",
            "cpu": "arm64",
            "executable": "fortitude_lint-{version}.data/scripts/fortitude",
            "kind": "zip",
            "os": "linux",
            "pypi": {
              "filename": "fortitude_lint-{version}-py3-none-musllinux_1_2_aarch64.whl",
              "project": "fortitude-lint"
            },
            "url": "https://files.pythonhosted.org/packages/bc/c5/f3cbff834bf246a6eaaf8892135d0257473fca9d4e3fea8af13499041035/fortitude_lint-{version}-py3-none-musllinux_1_2_aarch64.whl"
          },
          "linux_x86_64": {
            "asset": "fortitude_lint-{version}-py3-none-musllinux_1_2_x86_64.whl",
            "cpu": "x86_64",
            "executable": "fortitude_lint-{version}.data/scripts/fortitude",
            "kind": "zip",
            "os": "linux",
            "pypi": {
              "filename": "fortitude_lint-{version}-py3-none-musllinux_1_2_x86_64.whl",
              "project": "fortitude-lint"
            },
            "url": "https://files.pythonhosted.org/packages/80/b1/527658ebd840377919ad063b233f9efe24cc86a8d319f6197ac82ac8109e/fortitude_lint-{version}-py3-none-musllinux_1_2_x86_64.whl"
          },
          "macos_arm64": {
            "asset": "fortitude_lint-{version}-py3-none-macosx_11_0_arm64.whl",
            "cpu": "arm64",
            "executable": "fortitude_lint-{version}.data/scripts/fortitude",
            "kind": "zip",
            "os": "macos",
            "pypi": {
              "filename": "fortitude_lint-{version}-py3-none-macosx_11_0_arm64.whl",
              "project": "fortitude-lint"
            },
            "url": "https://files.pythonhosted.org/packages/e1/a7/f1c29f0f6bfb8889c54d1037926616d4ede731c5def3ebce57f0a49efdd9/fortitude_lint-{version}-py3-none-macosx_11_0_arm64.whl"
          },
          "macos_x86_64": {
            "asset": "fortitude_lint-{version}-py3-none-macosx_10_12_x86_64.whl",
            "cpu": "x86_64",
            "executable": "fortitude_lint-{version}.data/scripts/fortitude",
            "kind": "zip",
            "os": "macos",
            "pypi": {
              "filename": "fortitude_lint-{version}-py3-none-macosx_10_12_x86_64.whl",
              "project": "fortitude-lint"
            },
            "url": "https://files.pythonhosted.org/packages/92/61/927c0fe812db8fa294d676938a51c106b6d468bcbe65889c35152ccbeedf/fortitude_lint-{version}-py3-none-macosx_10_12_x86_64.whl"
          },
          "windows_arm64": {
            "asset": "fortitude_lint-{version}-py3-none-win_arm64.whl",
            "cpu": "arm64",
            "executable": "fortitude_lint-{version}.data/scripts/fortitude.exe",
            "kind": "zip",
            "os": "windows",
            "pypi": {
              "filename": "fortitude_lint-{version}-py3-none-win_arm64.whl",
              "project": "fortitude-lint"
            },
            "url": "https://files.pythonhosted.org/packages/95/bf/290dda560d5d8abf50f6af9f2a40df10aa6dfff21aae445c83da649e5323/fortitude_lint-{version}-py3-none-win_arm64.whl"
          },
          "windows_x86_64": {
            "asset": "fortitude_lint-{version}-py3-none-win_amd64.whl",
            "cpu": "x86_64",
            "executable": "fortitude_lint-{version}.data/scripts/fortitude.exe",
            "kind": "zip",
            "os": "windows",
            "pypi": {
              "filename": "fortitude_lint-{version}-py3-none-win_amd64.whl",
              "project": "fortitude-lint"
            },
            "url": "https://files.pythonhosted.org/packages/32/fb/13b5e4c3bea4367cf998238e7a49546d662e5ca725616b1f80acd63b9ad3/fortitude_lint-{version}-py3-none-win_amd64.whl"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/PlasmaFAIR/fortitude/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://pypi.org/project/fortitude-lint/{version}/",
        "version": "0.10.1"
      },
      "gersemi": {
        "cells": {
          "linux_arm64": {
            "asset": "gersemi-linux-arm",
            "cpu": "arm64",
            "executable": "gersemi-linux-arm",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/BlankSpruce/gersemi/releases/download/{version}/gersemi-linux-arm"
          },
          "linux_x86_64": {
            "asset": "gersemi-linux",
            "cpu": "x86_64",
            "executable": "gersemi-linux",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/BlankSpruce/gersemi/releases/download/{version}/gersemi-linux"
          },
          "macos_arm64": {
            "asset": "gersemi-macos-arm",
            "cpu": "arm64",
            "executable": "gersemi-macos-arm",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/BlankSpruce/gersemi/releases/download/{version}/gersemi-macos-arm"
          },
          "macos_x86_64": {
            "asset": "gersemi-macos",
            "cpu": "x86_64",
            "executable": "gersemi-macos",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/BlankSpruce/gersemi/releases/download/{version}/gersemi-macos"
          },
          "windows_arm64": {
            "asset": "gersemi-windows-arm.exe",
            "cpu": "arm64",
            "executable": "gersemi-windows-arm.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/BlankSpruce/gersemi/releases/download/{version}/gersemi-windows-arm.exe"
          },
          "windows_x86_64": {
            "asset": "gersemi-windows.exe",
            "cpu": "x86_64",
            "executable": "gersemi-windows.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/BlankSpruce/gersemi/releases/download/{version}/gersemi-windows.exe"
          }
        },
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/BlankSpruce/gersemi/blob/{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/BlankSpruce/gersemi/releases/tag/{version}",
        "version": "0.29.2"
      },
      "gitleaks": {
        "cells": {
          "linux_arm64": {
            "asset": "gitleaks_{version}_linux_arm64.tar.gz",
            "checksums_url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "gitleaks",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_linux_arm64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "gitleaks_{version}_linux_x64.tar.gz",
            "checksums_url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "gitleaks",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_linux_x64.tar.gz"
          },
          "macos_arm64": {
            "asset": "gitleaks_{version}_darwin_arm64.tar.gz",
            "checksums_url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "gitleaks",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_darwin_arm64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "gitleaks_{version}_darwin_x64.tar.gz",
            "checksums_url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "gitleaks",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_darwin_x64.tar.gz"
          },
          "windows_arm64": {
            "asset": "gitleaks_{version}_windows_arm64.zip",
            "checksums_url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "gitleaks.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_windows_arm64.zip"
          },
          "windows_x86_64": {
            "asset": "gitleaks_{version}_windows_x64.zip",
            "checksums_url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "gitleaks.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/gitleaks/gitleaks/releases/download/v{version}/gitleaks_{version}_windows_x64.zip"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/gitleaks/gitleaks/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/gitleaks/gitleaks/releases/tag/v{version}",
        "version": "8.30.1"
      },
      "hadolint": {
        "cells": {
          "linux_arm64": {
            "asset": "hadolint-linux-arm64",
            "checksums_url": "https://github.com/hadolint/hadolint/releases/download/v{version}/checksums.sha256",
            "cpu": "arm64",
            "executable": "hadolint-linux-arm64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/hadolint/hadolint/releases/download/v{version}/hadolint-linux-arm64"
          },
          "linux_x86_64": {
            "asset": "hadolint-linux-x86_64",
            "checksums_url": "https://github.com/hadolint/hadolint/releases/download/v{version}/checksums.sha256",
            "cpu": "x86_64",
            "executable": "hadolint-linux-x86_64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/hadolint/hadolint/releases/download/v{version}/hadolint-linux-x86_64"
          },
          "macos_arm64": {
            "asset": "hadolint-macos-arm64",
            "checksums_url": "https://github.com/hadolint/hadolint/releases/download/v{version}/checksums.sha256",
            "cpu": "arm64",
            "executable": "hadolint-macos-arm64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/hadolint/hadolint/releases/download/v{version}/hadolint-macos-arm64"
          },
          "macos_x86_64": {
            "asset": "hadolint-macos-x86_64",
            "checksums_url": "https://github.com/hadolint/hadolint/releases/download/v{version}/checksums.sha256",
            "cpu": "x86_64",
            "executable": "hadolint-macos-x86_64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/hadolint/hadolint/releases/download/v{version}/hadolint-macos-x86_64"
          },
          "windows_x86_64": {
            "asset": "hadolint-windows-x86_64.exe",
            "checksums_url": "https://github.com/hadolint/hadolint/releases/download/v{version}/checksums.sha256",
            "cpu": "x86_64",
            "executable": "hadolint-windows-x86_64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/hadolint/hadolint/releases/download/v{version}/hadolint-windows-x86_64.exe"
          }
        },
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/hadolint/hadolint/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/hadolint/hadolint/releases/tag/v{version}",
        "version": "2.15.1"
      },
      "helm": {
        "cells": {
          "linux_arm64": {
            "asset": "helm-v{version}-linux-arm64.tar.gz",
            "checksums_url": "https://get.helm.sh/helm-v{version}-linux-arm64.tar.gz.sha256sum",
            "cpu": "arm64",
            "executable": "linux-arm64/helm",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://get.helm.sh/helm-v{version}-linux-arm64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "helm-v{version}-linux-amd64.tar.gz",
            "checksums_url": "https://get.helm.sh/helm-v{version}-linux-amd64.tar.gz.sha256sum",
            "cpu": "x86_64",
            "executable": "linux-amd64/helm",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://get.helm.sh/helm-v{version}-linux-amd64.tar.gz"
          },
          "macos_arm64": {
            "asset": "helm-v{version}-darwin-arm64.tar.gz",
            "checksums_url": "https://get.helm.sh/helm-v{version}-darwin-arm64.tar.gz.sha256sum",
            "cpu": "arm64",
            "executable": "darwin-arm64/helm",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://get.helm.sh/helm-v{version}-darwin-arm64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "helm-v{version}-darwin-amd64.tar.gz",
            "checksums_url": "https://get.helm.sh/helm-v{version}-darwin-amd64.tar.gz.sha256sum",
            "cpu": "x86_64",
            "executable": "darwin-amd64/helm",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://get.helm.sh/helm-v{version}-darwin-amd64.tar.gz"
          },
          "windows_arm64": {
            "asset": "helm-v{version}-windows-arm64.zip",
            "checksums_url": "https://get.helm.sh/helm-v{version}-windows-arm64.zip.sha256sum",
            "cpu": "arm64",
            "executable": "windows-arm64/helm.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://get.helm.sh/helm-v{version}-windows-arm64.zip"
          },
          "windows_x86_64": {
            "asset": "helm-v{version}-windows-amd64.zip",
            "checksums_url": "https://get.helm.sh/helm-v{version}-windows-amd64.zip.sha256sum",
            "cpu": "x86_64",
            "executable": "windows-amd64/helm.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://get.helm.sh/helm-v{version}-windows-amd64.zip"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/helm/helm/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/helm/helm/releases/tag/v{version}",
        "version": "4.3.3"
      },
      "hlint": {
        "cells": {
          "linux_x86_64": {
            "asset": "hlint-{version}-x86_64-linux.tar.gz",
            "cpu": "x86_64",
            "executable": "hlint-{version}/hlint",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/ndmitchell/hlint/releases/download/v{version}/hlint-{version}-x86_64-linux.tar.gz"
          },
          "windows_x86_64": {
            "asset": "hlint-{version}-x86_64-windows.zip",
            "cpu": "x86_64",
            "executable": "hlint-{version}/hlint.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/ndmitchell/hlint/releases/download/v{version}/hlint-{version}-x86_64-windows.zip"
          }
        },
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/ndmitchell/hlint/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/ndmitchell/hlint/releases/tag/v{version}",
        "version": "3.10"
      },
      "jsonnet_lint": {
        "cells": {
          "linux_arm64": {
            "asset": "go-jsonnet_{version}_linux_arm64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "jsonnet-lint",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_linux_arm64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "go-jsonnet_{version}_linux_amd64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "jsonnet-lint",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_linux_amd64.tar.gz"
          },
          "macos_arm64": {
            "asset": "go-jsonnet_{version}_darwin_arm64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "jsonnet-lint",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_darwin_arm64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "go-jsonnet_{version}_darwin_amd64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "jsonnet-lint",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_darwin_amd64.tar.gz"
          },
          "windows_arm64": {
            "asset": "go-jsonnet_{version}_windows_arm64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "jsonnet-lint.exe",
            "kind": "tar.gz",
            "os": "windows",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_windows_arm64.tar.gz"
          },
          "windows_x86_64": {
            "asset": "go-jsonnet_{version}_windows_amd64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "jsonnet-lint.exe",
            "kind": "tar.gz",
            "os": "windows",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_windows_amd64.tar.gz"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/google/go-jsonnet/releases/tag/v{version}",
        "version": "0.22.0"
      },
      "jsonnetfmt": {
        "cells": {
          "linux_arm64": {
            "asset": "go-jsonnet_{version}_linux_arm64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "jsonnetfmt",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_linux_arm64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "go-jsonnet_{version}_linux_amd64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "jsonnetfmt",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_linux_amd64.tar.gz"
          },
          "macos_arm64": {
            "asset": "go-jsonnet_{version}_darwin_arm64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "jsonnetfmt",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_darwin_arm64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "go-jsonnet_{version}_darwin_amd64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "jsonnetfmt",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_darwin_amd64.tar.gz"
          },
          "windows_arm64": {
            "asset": "go-jsonnet_{version}_windows_arm64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "jsonnetfmt.exe",
            "kind": "tar.gz",
            "os": "windows",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_windows_arm64.tar.gz"
          },
          "windows_x86_64": {
            "asset": "go-jsonnet_{version}_windows_amd64.tar.gz",
            "checksums_url": "https://github.com/google/go-jsonnet/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "jsonnetfmt.exe",
            "kind": "tar.gz",
            "os": "windows",
            "url": "https://github.com/google/go-jsonnet/releases/download/v{version}/go-jsonnet_{version}_windows_amd64.tar.gz"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/google/go-jsonnet/releases/tag/v{version}",
        "version": "0.22.0"
      },
      "keep_sorted": {
        "cells": {
          "linux_arm64": {
            "asset": "keep-sorted_linux_arm64",
            "cpu": "arm64",
            "executable": "keep-sorted_linux_arm64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/google/keep-sorted/releases/download/v{version}/keep-sorted_linux_arm64"
          },
          "linux_x86_64": {
            "asset": "keep-sorted_linux_amd64",
            "cpu": "x86_64",
            "executable": "keep-sorted_linux_amd64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/google/keep-sorted/releases/download/v{version}/keep-sorted_linux_amd64"
          },
          "macos_arm64": {
            "asset": "keep-sorted_darwin_arm64",
            "cpu": "arm64",
            "executable": "keep-sorted_darwin_arm64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/google/keep-sorted/releases/download/v{version}/keep-sorted_darwin_arm64"
          },
          "macos_x86_64": {
            "asset": "keep-sorted_darwin_amd64",
            "cpu": "x86_64",
            "executable": "keep-sorted_darwin_amd64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/google/keep-sorted/releases/download/v{version}/keep-sorted_darwin_amd64"
          },
          "windows_x86_64": {
            "asset": "keep-sorted_windows_amd64.exe",
            "cpu": "x86_64",
            "executable": "keep-sorted_windows_amd64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/google/keep-sorted/releases/download/v{version}/keep-sorted_windows_amd64.exe"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/keep-sorted/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/google/keep-sorted/releases/tag/v{version}",
        "version": "0.10.0"
      },
      "kubeconform": {
        "cells": {
          "linux_arm64": {
            "asset": "kubeconform-linux-arm64.tar.gz",
            "checksums_url": "https://github.com/yannh/kubeconform/releases/download/v{version}/CHECKSUMS",
            "cpu": "arm64",
            "executable": "kubeconform",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/yannh/kubeconform/releases/download/v{version}/kubeconform-linux-arm64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "kubeconform-linux-amd64.tar.gz",
            "checksums_url": "https://github.com/yannh/kubeconform/releases/download/v{version}/CHECKSUMS",
            "cpu": "x86_64",
            "executable": "kubeconform",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/yannh/kubeconform/releases/download/v{version}/kubeconform-linux-amd64.tar.gz"
          },
          "macos_arm64": {
            "asset": "kubeconform-darwin-arm64.tar.gz",
            "checksums_url": "https://github.com/yannh/kubeconform/releases/download/v{version}/CHECKSUMS",
            "cpu": "arm64",
            "executable": "kubeconform",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/yannh/kubeconform/releases/download/v{version}/kubeconform-darwin-arm64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "kubeconform-darwin-amd64.tar.gz",
            "checksums_url": "https://github.com/yannh/kubeconform/releases/download/v{version}/CHECKSUMS",
            "cpu": "x86_64",
            "executable": "kubeconform",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/yannh/kubeconform/releases/download/v{version}/kubeconform-darwin-amd64.tar.gz"
          },
          "windows_arm64": {
            "asset": "kubeconform-windows-arm64.zip",
            "checksums_url": "https://github.com/yannh/kubeconform/releases/download/v{version}/CHECKSUMS",
            "cpu": "arm64",
            "executable": "kubeconform.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/yannh/kubeconform/releases/download/v{version}/kubeconform-windows-arm64.zip"
          },
          "windows_x86_64": {
            "asset": "kubeconform-windows-amd64.zip",
            "checksums_url": "https://github.com/yannh/kubeconform/releases/download/v{version}/CHECKSUMS",
            "cpu": "x86_64",
            "executable": "kubeconform.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/yannh/kubeconform/releases/download/v{version}/kubeconform-windows-amd64.zip"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/yannh/kubeconform/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/yannh/kubeconform/releases/tag/v{version}",
        "version": "0.8.0"
      },
      "latexindent": {
        "cells": {
          "linux_arm64": {
            "asset": "latexindent-linux-arm64",
            "cpu": "arm64",
            "executable": "latexindent-linux-arm64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/cmhughes/latexindent.pl/releases/download/V{version}/latexindent-linux-arm64"
          },
          "linux_x86_64": {
            "asset": "latexindent-linux",
            "cpu": "x86_64",
            "executable": "latexindent-linux",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/cmhughes/latexindent.pl/releases/download/V{version}/latexindent-linux"
          },
          "macos_arm64": {
            "asset": "latexindent-macos",
            "cpu": "arm64",
            "executable": "latexindent-macos",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/cmhughes/latexindent.pl/releases/download/V{version}/latexindent-macos"
          },
          "windows_x86_64": {
            "asset": "latexindent.exe",
            "cpu": "x86_64",
            "executable": "latexindent.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/cmhughes/latexindent.pl/releases/download/V{version}/latexindent.exe"
          }
        },
        "licenses": [
          {
            "name": "GPL-3.0-only",
            "source": "https://github.com/cmhughes/latexindent.pl/blob/V{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/cmhughes/latexindent.pl/releases/tag/V{version}",
        "version": "4.0.3"
      },
      "lychee": {
        "cells": {
          "linux_arm64": {
            "asset": "lychee-aarch64-unknown-linux-musl.tar.gz",
            "checksums_url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v{version}/lychee-aarch64-unknown-linux-musl.tar.gz.sha256",
            "cpu": "arm64",
            "executable": "lychee-aarch64-unknown-linux-musl/lychee",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v{version}/lychee-aarch64-unknown-linux-musl.tar.gz"
          },
          "linux_x86_64": {
            "asset": "lychee-x86_64-unknown-linux-musl.tar.gz",
            "checksums_url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v{version}/lychee-x86_64-unknown-linux-musl.tar.gz.sha256",
            "cpu": "x86_64",
            "executable": "lychee-x86_64-unknown-linux-musl/lychee",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v{version}/lychee-x86_64-unknown-linux-musl.tar.gz"
          },
          "macos_arm64": {
            "asset": "lychee-aarch64-apple-darwin.tar.gz",
            "checksums_url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v{version}/lychee-aarch64-apple-darwin.tar.gz.sha256",
            "cpu": "arm64",
            "executable": "lychee-aarch64-apple-darwin/lychee",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v{version}/lychee-aarch64-apple-darwin.tar.gz"
          },
          "macos_x86_64": {
            "asset": "lychee-x86_64-apple-darwin.tar.gz",
            "checksums_url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v{version}/lychee-x86_64-apple-darwin.tar.gz.sha256",
            "cpu": "x86_64",
            "executable": "lychee-x86_64-apple-darwin/lychee",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v{version}/lychee-x86_64-apple-darwin.tar.gz"
          },
          "windows_x86_64": {
            "asset": "lychee-x86_64-pc-windows-msvc.zip",
            "cpu": "x86_64",
            "executable": "lychee-x86_64-pc-windows-msvc/lychee.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v{version}/lychee-x86_64-pc-windows-msvc.zip"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v{version}/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v{version}/LICENSE-MIT"
          }
        ],
        "release_page": "https://github.com/lycheeverse/lychee/releases/tag/lychee-v{version}",
        "version": "0.24.2"
      },
      "mdbook": {
        "cells": {
          "linux_arm64": {
            "asset": "mdbook-v{version}-aarch64-unknown-linux-musl.tar.gz",
            "cpu": "arm64",
            "executable": "mdbook",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/rust-lang/mdBook/releases/download/v{version}/mdbook-v{version}-aarch64-unknown-linux-musl.tar.gz"
          },
          "linux_x86_64": {
            "asset": "mdbook-v{version}-x86_64-unknown-linux-gnu.tar.gz",
            "cpu": "x86_64",
            "executable": "mdbook",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/rust-lang/mdBook/releases/download/v{version}/mdbook-v{version}-x86_64-unknown-linux-gnu.tar.gz"
          },
          "macos_arm64": {
            "asset": "mdbook-v{version}-aarch64-apple-darwin.tar.gz",
            "cpu": "arm64",
            "executable": "mdbook",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/rust-lang/mdBook/releases/download/v{version}/mdbook-v{version}-aarch64-apple-darwin.tar.gz"
          },
          "macos_x86_64": {
            "asset": "mdbook-v{version}-x86_64-apple-darwin.tar.gz",
            "cpu": "x86_64",
            "executable": "mdbook",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/rust-lang/mdBook/releases/download/v{version}/mdbook-v{version}-x86_64-apple-darwin.tar.gz"
          },
          "windows_x86_64": {
            "asset": "mdbook-v{version}-x86_64-pc-windows-msvc.zip",
            "cpu": "x86_64",
            "executable": "mdbook.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/rust-lang/mdBook/releases/download/v{version}/mdbook-v{version}-x86_64-pc-windows-msvc.zip"
          }
        },
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/rust-lang/mdBook/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/rust-lang/mdBook/releases/tag/v{version}",
        "version": "0.5.4"
      },
      "nixfmt": {
        "cells": {
          "linux_x86_64": {
            "asset": "nixfmt",
            "cpu": "x86_64",
            "executable": "nixfmt",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/NixOS/nixfmt/releases/download/v{version}/nixfmt"
          }
        },
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/NixOS/nixfmt/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/NixOS/nixfmt/releases/tag/v{version}",
        "version": "1.5.0"
      },
      "opa": {
        "cells": {
          "linux_arm64": {
            "asset": "opa_linux_arm64_static",
            "checksums_url": "https://github.com/open-policy-agent/opa/releases/download/v{version}/opa_linux_arm64_static.sha256",
            "cpu": "arm64",
            "executable": "opa_linux_arm64_static",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/open-policy-agent/opa/releases/download/v{version}/opa_linux_arm64_static"
          },
          "linux_x86_64": {
            "asset": "opa_linux_amd64_static",
            "checksums_url": "https://github.com/open-policy-agent/opa/releases/download/v{version}/opa_linux_amd64_static.sha256",
            "cpu": "x86_64",
            "executable": "opa_linux_amd64_static",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/open-policy-agent/opa/releases/download/v{version}/opa_linux_amd64_static"
          },
          "macos_arm64": {
            "asset": "opa_darwin_arm64_static",
            "checksums_url": "https://github.com/open-policy-agent/opa/releases/download/v{version}/opa_darwin_arm64_static.sha256",
            "cpu": "arm64",
            "executable": "opa_darwin_arm64_static",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/open-policy-agent/opa/releases/download/v{version}/opa_darwin_arm64_static"
          },
          "macos_x86_64": {
            "asset": "opa_darwin_amd64",
            "checksums_url": "https://github.com/open-policy-agent/opa/releases/download/v{version}/opa_darwin_amd64.sha256",
            "cpu": "x86_64",
            "executable": "opa_darwin_amd64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/open-policy-agent/opa/releases/download/v{version}/opa_darwin_amd64"
          },
          "windows_x86_64": {
            "asset": "opa_windows_amd64.exe",
            "checksums_url": "https://github.com/open-policy-agent/opa/releases/download/v{version}/opa_windows_amd64.exe.sha256",
            "cpu": "x86_64",
            "executable": "opa_windows_amd64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/open-policy-agent/opa/releases/download/v{version}/opa_windows_amd64.exe"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/open-policy-agent/opa/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/open-policy-agent/opa/releases/tag/v{version}",
        "version": "1.23.3"
      },
      "ormolu": {
        "cells": {
          "linux_x86_64": {
            "asset": "ormolu-x86_64-linux.zip",
            "cpu": "x86_64",
            "executable": "ormolu",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-x86_64-linux.zip"
          },
          "macos_arm64": {
            "asset": "ormolu-aarch64-darwin.zip",
            "cpu": "arm64",
            "executable": "ormolu",
            "kind": "zip",
            "os": "macos",
            "runtime": [
              {
                "asset": "ormolu-aarch64-darwin.zip",
                "kind": "zip",
                "member": "libcharset.1.dylib",
                "path": "libcharset.1.dylib",
                "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-aarch64-darwin.zip"
              },
              {
                "asset": "ormolu-aarch64-darwin.zip",
                "kind": "zip",
                "member": "libffi.7.dylib",
                "path": "libffi.7.dylib",
                "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-aarch64-darwin.zip"
              },
              {
                "asset": "ormolu-aarch64-darwin.zip",
                "kind": "zip",
                "member": "libgmp.10.dylib",
                "path": "libgmp.10.dylib",
                "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-aarch64-darwin.zip"
              },
              {
                "asset": "ormolu-aarch64-darwin.zip",
                "kind": "zip",
                "member": "libiconv.2.dylib",
                "path": "libiconv.2.dylib",
                "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-aarch64-darwin.zip"
              }
            ],
            "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-aarch64-darwin.zip"
          },
          "macos_x86_64": {
            "asset": "ormolu-x86_64-darwin.zip",
            "cpu": "x86_64",
            "executable": "ormolu",
            "kind": "zip",
            "os": "macos",
            "runtime": [
              {
                "asset": "ormolu-x86_64-darwin.zip",
                "kind": "zip",
                "member": "libcharset.1.dylib",
                "path": "libcharset.1.dylib",
                "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-x86_64-darwin.zip"
              },
              {
                "asset": "ormolu-x86_64-darwin.zip",
                "kind": "zip",
                "member": "libffi.7.dylib",
                "path": "libffi.7.dylib",
                "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-x86_64-darwin.zip"
              },
              {
                "asset": "ormolu-x86_64-darwin.zip",
                "kind": "zip",
                "member": "libgmp.10.dylib",
                "path": "libgmp.10.dylib",
                "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-x86_64-darwin.zip"
              },
              {
                "asset": "ormolu-x86_64-darwin.zip",
                "kind": "zip",
                "member": "libiconv.2.dylib",
                "path": "libiconv.2.dylib",
                "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-x86_64-darwin.zip"
              }
            ],
            "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-x86_64-darwin.zip"
          },
          "windows_x86_64": {
            "asset": "ormolu-x86_64-windows.zip",
            "cpu": "x86_64",
            "executable": "ormolu.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/tweag/ormolu/releases/download/{version}/ormolu-x86_64-windows.zip"
          }
        },
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/tweag/ormolu/blob/{version}/LICENSE.md"
          },
          {
            "name": "LGPL-3.0-or-later OR GPL-2.0-or-later",
            "source": "https://gmplib.org/"
          },
          {
            "name": "MIT",
            "source": "https://github.com/libffi/libffi/blob/master/LICENSE"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://www.gnu.org/software/libiconv/"
          }
        ],
        "release_page": "https://github.com/tweag/ormolu/releases/tag/{version}",
        "version": "0.9.0.0"
      },
      "pkl": {
        "cells": {
          "linux_arm64": {
            "asset": "pkl-linux-aarch64",
            "cpu": "arm64",
            "executable": "pkl-linux-aarch64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/apple/pkl/releases/download/{version}/pkl-linux-aarch64"
          },
          "linux_x86_64": {
            "asset": "pkl-alpine-linux-amd64",
            "cpu": "x86_64",
            "executable": "pkl-alpine-linux-amd64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/apple/pkl/releases/download/{version}/pkl-alpine-linux-amd64"
          },
          "macos_arm64": {
            "asset": "pkl-macos-aarch64",
            "cpu": "arm64",
            "executable": "pkl-macos-aarch64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/apple/pkl/releases/download/{version}/pkl-macos-aarch64"
          },
          "windows_x86_64": {
            "asset": "pkl-windows-amd64.exe",
            "cpu": "x86_64",
            "executable": "pkl-windows-amd64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/apple/pkl/releases/download/{version}/pkl-windows-amd64.exe"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/apple/pkl/blob/{version}/LICENSE.txt"
          }
        ],
        "release_page": "https://github.com/apple/pkl/releases/tag/{version}",
        "version": "0.33.0"
      },
      "regal": {
        "cells": {
          "linux_arm64": {
            "asset": "regal_Linux_arm64",
            "checksums_url": "https://github.com/StyraInc/regal/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "regal_Linux_arm64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/StyraInc/regal/releases/download/v{version}/regal_Linux_arm64"
          },
          "linux_x86_64": {
            "asset": "regal_Linux_x86_64",
            "checksums_url": "https://github.com/StyraInc/regal/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "regal_Linux_x86_64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/StyraInc/regal/releases/download/v{version}/regal_Linux_x86_64"
          },
          "macos_arm64": {
            "asset": "regal_Darwin_arm64",
            "checksums_url": "https://github.com/StyraInc/regal/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "regal_Darwin_arm64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/StyraInc/regal/releases/download/v{version}/regal_Darwin_arm64"
          },
          "macos_x86_64": {
            "asset": "regal_Darwin_x86_64",
            "checksums_url": "https://github.com/StyraInc/regal/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "regal_Darwin_x86_64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/StyraInc/regal/releases/download/v{version}/regal_Darwin_x86_64"
          },
          "windows_x86_64": {
            "asset": "regal_Windows_x86_64.exe",
            "checksums_url": "https://github.com/StyraInc/regal/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "regal_Windows_x86_64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/StyraInc/regal/releases/download/v{version}/regal_Windows_x86_64.exe"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/StyraInc/regal/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/StyraInc/regal/releases/tag/v{version}",
        "version": "0.43.0"
      },
      "ruff": {
        "cells": {
          "linux_arm64": {
            "asset": "ruff-{version}-py3-none-manylinux_2_17_aarch64.manylinux2014_aarch64.whl",
            "cpu": "arm64",
            "executable": "ruff-{version}.data/scripts/ruff",
            "kind": "zip",
            "os": "linux",
            "pypi": {
              "filename": "ruff-{version}-py3-none-manylinux_2_17_aarch64.manylinux2014_aarch64.whl",
              "project": "ruff"
            },
            "url": "https://files.pythonhosted.org/packages/58/de/a392dc38b215798ae72e639d228b7f6c02d826a95d1c0ad7c4c0ee49ef5b/ruff-{version}-py3-none-manylinux_2_17_aarch64.manylinux2014_aarch64.whl"
          },
          "linux_x86_64": {
            "asset": "ruff-{version}-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl",
            "cpu": "x86_64",
            "executable": "ruff-{version}.data/scripts/ruff",
            "kind": "zip",
            "os": "linux",
            "pypi": {
              "filename": "ruff-{version}-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl",
              "project": "ruff"
            },
            "url": "https://files.pythonhosted.org/packages/af/1b/62874f14c7873f27c7887d2b1ea41de990e14ba9518801ffe8eacb5d51a6/ruff-{version}-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl"
          },
          "macos_arm64": {
            "asset": "ruff-{version}-py3-none-macosx_11_0_arm64.whl",
            "cpu": "arm64",
            "executable": "ruff-{version}.data/scripts/ruff",
            "kind": "zip",
            "os": "macos",
            "pypi": {
              "filename": "ruff-{version}-py3-none-macosx_11_0_arm64.whl",
              "project": "ruff"
            },
            "url": "https://files.pythonhosted.org/packages/28/32/89a94a8eb11fd505a381ae6f04e190d038d9958695209dc1786ce5cfcda3/ruff-{version}-py3-none-macosx_11_0_arm64.whl"
          },
          "macos_x86_64": {
            "asset": "ruff-{version}-py3-none-macosx_10_12_x86_64.whl",
            "cpu": "x86_64",
            "executable": "ruff-{version}.data/scripts/ruff",
            "kind": "zip",
            "os": "macos",
            "pypi": {
              "filename": "ruff-{version}-py3-none-macosx_10_12_x86_64.whl",
              "project": "ruff"
            },
            "url": "https://files.pythonhosted.org/packages/0a/12/dd158708378866e8b53e145a465dbc51a7cccb9fa197a74d67eaedde7234/ruff-{version}-py3-none-macosx_10_12_x86_64.whl"
          },
          "windows_arm64": {
            "asset": "ruff-{version}-py3-none-win_arm64.whl",
            "cpu": "arm64",
            "executable": "ruff-{version}.data/scripts/ruff.exe",
            "kind": "zip",
            "os": "windows",
            "pypi": {
              "filename": "ruff-{version}-py3-none-win_arm64.whl",
              "project": "ruff"
            },
            "url": "https://files.pythonhosted.org/packages/68/9e/f1dbffcfb8ff25dadbc21f87a8b73c3848abe4abada9d4b08ccef8bec40c/ruff-{version}-py3-none-win_arm64.whl"
          },
          "windows_x86_64": {
            "asset": "ruff-{version}-py3-none-win_amd64.whl",
            "cpu": "x86_64",
            "executable": "ruff-{version}.data/scripts/ruff.exe",
            "kind": "zip",
            "os": "windows",
            "pypi": {
              "filename": "ruff-{version}-py3-none-win_amd64.whl",
              "project": "ruff"
            },
            "url": "https://files.pythonhosted.org/packages/bd/15/42af8a72d8946e3c9efd2bbf6641e462b6832783b0d043d63ef5b280ba7f/ruff-{version}-py3-none-win_amd64.whl"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ruff/blob/{version}/LICENSE"
          }
        ],
        "release_page": "https://pypi.org/project/ruff/{version}/",
        "version": "0.17.4"
      },
      "scalafmt": {
        "cells": {
          "linux_arm64": {
            "asset": "scalafmt-aarch64-pc-linux.zip",
            "cpu": "arm64",
            "executable": "scalafmt",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/scalameta/scalafmt/releases/download/v{version}/scalafmt-aarch64-pc-linux.zip"
          },
          "linux_x86_64": {
            "asset": "scalafmt-x86_64-pc-linux.zip",
            "cpu": "x86_64",
            "executable": "scalafmt",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/scalameta/scalafmt/releases/download/v{version}/scalafmt-x86_64-pc-linux.zip"
          },
          "macos_arm64": {
            "asset": "scalafmt-aarch64-apple-darwin.zip",
            "cpu": "arm64",
            "executable": "scalafmt",
            "kind": "zip",
            "os": "macos",
            "url": "https://github.com/scalameta/scalafmt/releases/download/v{version}/scalafmt-aarch64-apple-darwin.zip"
          },
          "macos_x86_64": {
            "asset": "scalafmt-x86_64-apple-darwin.zip",
            "cpu": "x86_64",
            "executable": "scalafmt",
            "kind": "zip",
            "os": "macos",
            "url": "https://github.com/scalameta/scalafmt/releases/download/v{version}/scalafmt-x86_64-apple-darwin.zip"
          },
          "windows_x86_64": {
            "asset": "scalafmt-x86_64-pc-win32.zip",
            "cpu": "x86_64",
            "executable": "scalafmt.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/scalameta/scalafmt/releases/download/v{version}/scalafmt-x86_64-pc-win32.zip"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/scalameta/scalafmt/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/scalameta/scalafmt/releases/tag/v{version}",
        "version": "3.11.5"
      },
      "shellcheck": {
        "cells": {
          "linux_arm64": {
            "asset": "shellcheck-v{version}.linux.aarch64.tar.gz",
            "cpu": "arm64",
            "executable": "shellcheck-v{version}/shellcheck",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/koalaman/shellcheck/releases/download/v{version}/shellcheck-v{version}.linux.aarch64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "shellcheck-v{version}.linux.x86_64.tar.gz",
            "cpu": "x86_64",
            "executable": "shellcheck-v{version}/shellcheck",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/koalaman/shellcheck/releases/download/v{version}/shellcheck-v{version}.linux.x86_64.tar.gz"
          },
          "macos_arm64": {
            "asset": "shellcheck-v{version}.darwin.aarch64.tar.gz",
            "cpu": "arm64",
            "executable": "shellcheck-v{version}/shellcheck",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/koalaman/shellcheck/releases/download/v{version}/shellcheck-v{version}.darwin.aarch64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "shellcheck-v{version}.darwin.x86_64.tar.gz",
            "cpu": "x86_64",
            "executable": "shellcheck-v{version}/shellcheck",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/koalaman/shellcheck/releases/download/v{version}/shellcheck-v{version}.darwin.x86_64.tar.gz"
          },
          "windows_x86_64": {
            "asset": "shellcheck-v{version}.zip",
            "cpu": "x86_64",
            "executable": "shellcheck.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/koalaman/shellcheck/releases/download/v{version}/shellcheck-v{version}.zip"
          }
        },
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/koalaman/shellcheck/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/koalaman/shellcheck/releases/tag/v{version}",
        "version": "0.11.0"
      },
      "shfmt": {
        "cells": {
          "linux_arm64": {
            "asset": "shfmt_v{version}_linux_arm64",
            "cpu": "arm64",
            "executable": "shfmt_v{version}_linux_arm64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/mvdan/sh/releases/download/v{version}/shfmt_v{version}_linux_arm64"
          },
          "linux_x86_64": {
            "asset": "shfmt_v{version}_linux_amd64",
            "cpu": "x86_64",
            "executable": "shfmt_v{version}_linux_amd64",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/mvdan/sh/releases/download/v{version}/shfmt_v{version}_linux_amd64"
          },
          "macos_arm64": {
            "asset": "shfmt_v{version}_darwin_arm64",
            "cpu": "arm64",
            "executable": "shfmt_v{version}_darwin_arm64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/mvdan/sh/releases/download/v{version}/shfmt_v{version}_darwin_arm64"
          },
          "macos_x86_64": {
            "asset": "shfmt_v{version}_darwin_amd64",
            "cpu": "x86_64",
            "executable": "shfmt_v{version}_darwin_amd64",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/mvdan/sh/releases/download/v{version}/shfmt_v{version}_darwin_amd64"
          },
          "windows_x86_64": {
            "asset": "shfmt_v{version}_windows_amd64.exe",
            "cpu": "x86_64",
            "executable": "shfmt_v{version}_windows_amd64.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/mvdan/sh/releases/download/v{version}/shfmt_v{version}_windows_amd64.exe"
          }
        },
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/mvdan/sh/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/mvdan/sh/releases/tag/v{version}",
        "version": "3.14.1"
      },
      "stylua": {
        "cells": {
          "linux_arm64": {
            "asset": "stylua-linux-aarch64-musl.zip",
            "cpu": "arm64",
            "executable": "stylua",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/JohnnyMorganz/StyLua/releases/download/v{version}/stylua-linux-aarch64-musl.zip"
          },
          "linux_x86_64": {
            "asset": "stylua-linux-x86_64-musl.zip",
            "cpu": "x86_64",
            "executable": "stylua",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/JohnnyMorganz/StyLua/releases/download/v{version}/stylua-linux-x86_64-musl.zip"
          },
          "macos_arm64": {
            "asset": "stylua-macos-aarch64.zip",
            "cpu": "arm64",
            "executable": "stylua",
            "kind": "zip",
            "os": "macos",
            "url": "https://github.com/JohnnyMorganz/StyLua/releases/download/v{version}/stylua-macos-aarch64.zip"
          },
          "macos_x86_64": {
            "asset": "stylua-macos-x86_64.zip",
            "cpu": "x86_64",
            "executable": "stylua",
            "kind": "zip",
            "os": "macos",
            "url": "https://github.com/JohnnyMorganz/StyLua/releases/download/v{version}/stylua-macos-x86_64.zip"
          },
          "windows_x86_64": {
            "asset": "stylua-windows-x86_64.zip",
            "cpu": "x86_64",
            "executable": "stylua.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/JohnnyMorganz/StyLua/releases/download/v{version}/stylua-windows-x86_64.zip"
          }
        },
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/JohnnyMorganz/StyLua/blob/v{version}/LICENSE.md"
          }
        ],
        "release_page": "https://github.com/JohnnyMorganz/StyLua/releases/tag/v{version}",
        "version": "2.6.0"
      },
      "swiftlint": {
        "cells": {
          "linux_arm64": {
            "asset": "swiftlint_linux_arm64.zip",
            "cpu": "arm64",
            "executable": "swiftlint-static",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/realm/SwiftLint/releases/download/{version}/swiftlint_linux_arm64.zip"
          },
          "linux_x86_64": {
            "asset": "swiftlint_linux_amd64.zip",
            "cpu": "x86_64",
            "executable": "swiftlint-static",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/realm/SwiftLint/releases/download/{version}/swiftlint_linux_amd64.zip"
          },
          "macos_arm64": {
            "asset": "portable_swiftlint.zip",
            "cpu": "arm64",
            "executable": "swiftlint",
            "kind": "zip",
            "os": "macos",
            "url": "https://github.com/realm/SwiftLint/releases/download/{version}/portable_swiftlint.zip"
          },
          "macos_x86_64": {
            "asset": "portable_swiftlint.zip",
            "cpu": "x86_64",
            "executable": "swiftlint",
            "kind": "zip",
            "os": "macos",
            "url": "https://github.com/realm/SwiftLint/releases/download/{version}/portable_swiftlint.zip"
          },
          "windows_arm64": {
            "asset": "SwiftLint.arm64.zip",
            "cpu": "arm64",
            "executable": "swiftlint.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/realm/SwiftLint/releases/download/{version}/SwiftLint.arm64.zip"
          },
          "windows_x86_64": {
            "asset": "SwiftLint.amd64.zip",
            "cpu": "x86_64",
            "executable": "swiftlint.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/realm/SwiftLint/releases/download/{version}/SwiftLint.amd64.zip"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/realm/SwiftLint/blob/{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/realm/SwiftLint/releases/tag/{version}",
        "version": "0.65.1"
      },
      "taplo": {
        "cells": {
          "linux_arm64": {
            "asset": "taplo-linux-aarch64.gz",
            "cpu": "arm64",
            "executable": "taplo-aarch64",
            "kind": "gzip",
            "os": "linux",
            "url": "https://github.com/tamasfe/taplo/releases/download/{version}/taplo-linux-aarch64.gz"
          },
          "linux_x86_64": {
            "asset": "taplo-linux-x86_64.gz",
            "cpu": "x86_64",
            "executable": "taplo-x86_64",
            "kind": "gzip",
            "os": "linux",
            "url": "https://github.com/tamasfe/taplo/releases/download/{version}/taplo-linux-x86_64.gz"
          },
          "macos_arm64": {
            "asset": "taplo-darwin-aarch64.gz",
            "cpu": "arm64",
            "executable": "taplo",
            "kind": "gzip",
            "os": "macos",
            "url": "https://github.com/tamasfe/taplo/releases/download/{version}/taplo-darwin-aarch64.gz"
          },
          "macos_x86_64": {
            "asset": "taplo-darwin-x86_64.gz",
            "cpu": "x86_64",
            "executable": "taplo",
            "kind": "gzip",
            "os": "macos",
            "url": "https://github.com/tamasfe/taplo/releases/download/{version}/taplo-darwin-x86_64.gz"
          },
          "windows_arm64": {
            "asset": "taplo-windows-aarch64.zip",
            "cpu": "arm64",
            "executable": "taplo.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/tamasfe/taplo/releases/download/{version}/taplo-windows-aarch64.zip"
          },
          "windows_x86_64": {
            "asset": "taplo-windows-x86_64.zip",
            "cpu": "x86_64",
            "executable": "taplo.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/tamasfe/taplo/releases/download/{version}/taplo-windows-x86_64.zip"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tamasfe/taplo/blob/{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/tamasfe/taplo/releases/tag/{version}",
        "version": "0.10.0"
      },
      "terraform": {
        "cells": {
          "linux_arm64": {
            "asset": "terraform_{version}_linux_arm64.zip",
            "checksums_url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_SHA256SUMS",
            "cpu": "arm64",
            "executable": "terraform",
            "kind": "zip",
            "os": "linux",
            "url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_linux_arm64.zip"
          },
          "linux_x86_64": {
            "asset": "terraform_{version}_linux_amd64.zip",
            "checksums_url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_SHA256SUMS",
            "cpu": "x86_64",
            "executable": "terraform",
            "kind": "zip",
            "os": "linux",
            "url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_linux_amd64.zip"
          },
          "macos_arm64": {
            "asset": "terraform_{version}_darwin_arm64.zip",
            "checksums_url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_SHA256SUMS",
            "cpu": "arm64",
            "executable": "terraform",
            "kind": "zip",
            "os": "macos",
            "url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_darwin_arm64.zip"
          },
          "macos_x86_64": {
            "asset": "terraform_{version}_darwin_amd64.zip",
            "checksums_url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_SHA256SUMS",
            "cpu": "x86_64",
            "executable": "terraform",
            "kind": "zip",
            "os": "macos",
            "url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_darwin_amd64.zip"
          },
          "windows_arm64": {
            "asset": "terraform_{version}_windows_arm64.zip",
            "checksums_url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_SHA256SUMS",
            "cpu": "arm64",
            "executable": "terraform.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_windows_arm64.zip"
          },
          "windows_x86_64": {
            "asset": "terraform_{version}_windows_amd64.zip",
            "checksums_url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_SHA256SUMS",
            "cpu": "x86_64",
            "executable": "terraform.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://releases.hashicorp.com/terraform/{version}/terraform_{version}_windows_amd64.zip"
          }
        },
        "licenses": [
          {
            "name": "BUSL-1.1",
            "source": "https://github.com/hashicorp/terraform/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://releases.hashicorp.com/terraform/{version}/",
        "version": "1.17.1"
      },
      "tflint": {
        "cells": {
          "linux_arm64": {
            "asset": "tflint_linux_arm64.zip",
            "checksums_url": "https://github.com/terraform-linters/tflint/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "tflint",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/terraform-linters/tflint/releases/download/v{version}/tflint_linux_arm64.zip"
          },
          "linux_x86_64": {
            "asset": "tflint_linux_amd64.zip",
            "checksums_url": "https://github.com/terraform-linters/tflint/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "tflint",
            "kind": "zip",
            "os": "linux",
            "url": "https://github.com/terraform-linters/tflint/releases/download/v{version}/tflint_linux_amd64.zip"
          },
          "macos_arm64": {
            "asset": "tflint_darwin_arm64.zip",
            "checksums_url": "https://github.com/terraform-linters/tflint/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "tflint",
            "kind": "zip",
            "os": "macos",
            "url": "https://github.com/terraform-linters/tflint/releases/download/v{version}/tflint_darwin_arm64.zip"
          },
          "macos_x86_64": {
            "asset": "tflint_darwin_amd64.zip",
            "checksums_url": "https://github.com/terraform-linters/tflint/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "tflint",
            "kind": "zip",
            "os": "macos",
            "url": "https://github.com/terraform-linters/tflint/releases/download/v{version}/tflint_darwin_amd64.zip"
          },
          "windows_x86_64": {
            "asset": "tflint_windows_amd64.zip",
            "checksums_url": "https://github.com/terraform-linters/tflint/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "tflint.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/terraform-linters/tflint/releases/download/v{version}/tflint_windows_amd64.zip"
          }
        },
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/terraform-linters/tflint/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/terraform-linters/tflint/releases/tag/v{version}",
        "version": "0.66.0"
      },
      "tinymist": {
        "cells": {
          "linux_arm64": {
            "asset": "tinymist-aarch64-unknown-linux-musl.tar.gz",
            "checksums_url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-aarch64-unknown-linux-musl.tar.gz.sha256",
            "cpu": "arm64",
            "executable": "tinymist-aarch64-unknown-linux-musl/tinymist",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-aarch64-unknown-linux-musl.tar.gz"
          },
          "linux_x86_64": {
            "asset": "tinymist-x86_64-unknown-linux-musl.tar.gz",
            "checksums_url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-x86_64-unknown-linux-musl.tar.gz.sha256",
            "cpu": "x86_64",
            "executable": "tinymist-x86_64-unknown-linux-musl/tinymist",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-x86_64-unknown-linux-musl.tar.gz"
          },
          "macos_arm64": {
            "asset": "tinymist-aarch64-apple-darwin.tar.gz",
            "checksums_url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-aarch64-apple-darwin.tar.gz.sha256",
            "cpu": "arm64",
            "executable": "tinymist-aarch64-apple-darwin/tinymist",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-aarch64-apple-darwin.tar.gz"
          },
          "macos_x86_64": {
            "asset": "tinymist-x86_64-apple-darwin.tar.gz",
            "checksums_url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-x86_64-apple-darwin.tar.gz.sha256",
            "cpu": "x86_64",
            "executable": "tinymist-x86_64-apple-darwin/tinymist",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-x86_64-apple-darwin.tar.gz"
          },
          "windows_arm64": {
            "asset": "tinymist-aarch64-pc-windows-msvc.zip",
            "checksums_url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-aarch64-pc-windows-msvc.zip.sha256",
            "cpu": "arm64",
            "executable": "tinymist.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-aarch64-pc-windows-msvc.zip"
          },
          "windows_x86_64": {
            "asset": "tinymist-x86_64-pc-windows-msvc.zip",
            "checksums_url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-x86_64-pc-windows-msvc.zip.sha256",
            "cpu": "x86_64",
            "executable": "tinymist.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v{version}/tinymist-x86_64-pc-windows-msvc.zip"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/Myriad-Dreamin/tinymist/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/Myriad-Dreamin/tinymist/releases/tag/v{version}",
        "version": "0.15.12"
      },
      "tombi": {
        "cells": {
          "linux_arm64": {
            "asset": "tombi-cli-{version}-aarch64-unknown-linux-musl.tar.gz",
            "cpu": "arm64",
            "executable": "tombi-cli-{version}-aarch64-unknown-linux-musl/tombi",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/tombi-toml/tombi/releases/download/v{version}/tombi-cli-{version}-aarch64-unknown-linux-musl.tar.gz"
          },
          "linux_x86_64": {
            "asset": "tombi-cli-{version}-x86_64-unknown-linux-musl.tar.gz",
            "cpu": "x86_64",
            "executable": "tombi-cli-{version}-x86_64-unknown-linux-musl/tombi",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/tombi-toml/tombi/releases/download/v{version}/tombi-cli-{version}-x86_64-unknown-linux-musl.tar.gz"
          },
          "macos_arm64": {
            "asset": "tombi-cli-{version}-aarch64-apple-darwin.tar.gz",
            "cpu": "arm64",
            "executable": "tombi-cli-{version}-aarch64-apple-darwin/tombi",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/tombi-toml/tombi/releases/download/v{version}/tombi-cli-{version}-aarch64-apple-darwin.tar.gz"
          },
          "macos_x86_64": {
            "asset": "tombi-cli-{version}-x86_64-apple-darwin.tar.gz",
            "cpu": "x86_64",
            "executable": "tombi-cli-{version}-x86_64-apple-darwin/tombi",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/tombi-toml/tombi/releases/download/v{version}/tombi-cli-{version}-x86_64-apple-darwin.tar.gz"
          },
          "windows_arm64": {
            "asset": "tombi-cli-{version}-aarch64-pc-windows-msvc.zip",
            "cpu": "arm64",
            "executable": "tombi.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/tombi-toml/tombi/releases/download/v{version}/tombi-cli-{version}-aarch64-pc-windows-msvc.zip"
          },
          "windows_x86_64": {
            "asset": "tombi-cli-{version}-x86_64-pc-windows-msvc.zip",
            "cpu": "x86_64",
            "executable": "tombi.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/tombi-toml/tombi/releases/download/v{version}/tombi-cli-{version}-x86_64-pc-windows-msvc.zip"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tombi-toml/tombi/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/tombi-toml/tombi/releases/tag/v{version}",
        "version": "1.11.3"
      },
      "trivy": {
        "cells": {
          "linux_arm64": {
            "asset": "trivy_{version}_Linux-ARM64.tar.gz",
            "checksums_url": "https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "trivy",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_Linux-ARM64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "trivy_{version}_Linux-64bit.tar.gz",
            "checksums_url": "https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "trivy",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_Linux-64bit.tar.gz"
          },
          "macos_arm64": {
            "asset": "trivy_{version}_macOS-ARM64.tar.gz",
            "checksums_url": "https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "trivy",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_macOS-ARM64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "trivy_{version}_macOS-64bit.tar.gz",
            "checksums_url": "https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "trivy",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_macOS-64bit.tar.gz"
          },
          "windows_x86_64": {
            "asset": "trivy_{version}_windows-64bit.zip",
            "checksums_url": "https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "trivy.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/aquasecurity/trivy/releases/download/v{version}/trivy_{version}_windows-64bit.zip"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/aquasecurity/trivy/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/aquasecurity/trivy/releases/tag/v{version}",
        "version": "0.76.2"
      },
      "ty": {
        "cells": {
          "linux_arm64": {
            "asset": "ty-{version}-py3-none-manylinux_2_17_aarch64.manylinux2014_aarch64.whl",
            "cpu": "arm64",
            "executable": "ty-{version}.data/scripts/ty",
            "kind": "zip",
            "os": "linux",
            "pypi": {
              "filename": "ty-{version}-py3-none-manylinux_2_17_aarch64.manylinux2014_aarch64.whl",
              "project": "ty"
            },
            "url": "https://files.pythonhosted.org/packages/4b/45/ad4c8b88eacdb0e09590dbb90ca15b3eeebdaf91bfbfae265a00cad6608c/ty-{version}-py3-none-manylinux_2_17_aarch64.manylinux2014_aarch64.whl"
          },
          "linux_x86_64": {
            "asset": "ty-{version}-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl",
            "cpu": "x86_64",
            "executable": "ty-{version}.data/scripts/ty",
            "kind": "zip",
            "os": "linux",
            "pypi": {
              "filename": "ty-{version}-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl",
              "project": "ty"
            },
            "url": "https://files.pythonhosted.org/packages/b8/56/02b46b2a5f78f6edbd29afde54fce4461dd6462f901974deac0c9c1a987b/ty-{version}-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl"
          },
          "macos_arm64": {
            "asset": "ty-{version}-py3-none-macosx_11_0_arm64.whl",
            "cpu": "arm64",
            "executable": "ty-{version}.data/scripts/ty",
            "kind": "zip",
            "os": "macos",
            "pypi": {
              "filename": "ty-{version}-py3-none-macosx_11_0_arm64.whl",
              "project": "ty"
            },
            "url": "https://files.pythonhosted.org/packages/57/3f/7a6790546398fdf4d2dcd2c496a9f229c018f9a72f8e95120432ee85609c/ty-{version}-py3-none-macosx_11_0_arm64.whl"
          },
          "macos_x86_64": {
            "asset": "ty-{version}-py3-none-macosx_10_12_x86_64.whl",
            "cpu": "x86_64",
            "executable": "ty-{version}.data/scripts/ty",
            "kind": "zip",
            "os": "macos",
            "pypi": {
              "filename": "ty-{version}-py3-none-macosx_10_12_x86_64.whl",
              "project": "ty"
            },
            "url": "https://files.pythonhosted.org/packages/c5/a1/9bb8d1c79d46257289299d42c5e1719527eb99624bd1ce07ebb775f78e6a/ty-{version}-py3-none-macosx_10_12_x86_64.whl"
          },
          "windows_arm64": {
            "asset": "ty-{version}-py3-none-win_arm64.whl",
            "cpu": "arm64",
            "executable": "ty-{version}.data/scripts/ty.exe",
            "kind": "zip",
            "os": "windows",
            "pypi": {
              "filename": "ty-{version}-py3-none-win_arm64.whl",
              "project": "ty"
            },
            "url": "https://files.pythonhosted.org/packages/5f/d5/5c46cefc47f3c18c09caf5a370eb9a70945d9f86fd79ac6e0a5e40180fe4/ty-{version}-py3-none-win_arm64.whl"
          },
          "windows_x86_64": {
            "asset": "ty-{version}-py3-none-win_amd64.whl",
            "cpu": "x86_64",
            "executable": "ty-{version}.data/scripts/ty.exe",
            "kind": "zip",
            "os": "windows",
            "pypi": {
              "filename": "ty-{version}-py3-none-win_amd64.whl",
              "project": "ty"
            },
            "url": "https://files.pythonhosted.org/packages/3b/35/2becc700b2384a2d0b373626ed59c6706d2089888a14721199dba1aa3094/ty-{version}-py3-none-win_amd64.whl"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ty/blob/{version}/LICENSE"
          }
        ],
        "release_page": "https://pypi.org/project/ty/{version}/",
        "version": "0.0.100"
      },
      "typos": {
        "cells": {
          "linux_arm64": {
            "asset": "typos-v{version}-aarch64-unknown-linux-musl.tar.gz",
            "cpu": "arm64",
            "executable": "typos",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/crate-ci/typos/releases/download/v{version}/typos-v{version}-aarch64-unknown-linux-musl.tar.gz"
          },
          "linux_x86_64": {
            "asset": "typos-v{version}-x86_64-unknown-linux-musl.tar.gz",
            "cpu": "x86_64",
            "executable": "typos",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/crate-ci/typos/releases/download/v{version}/typos-v{version}-x86_64-unknown-linux-musl.tar.gz"
          },
          "macos_arm64": {
            "asset": "typos-v{version}-aarch64-apple-darwin.tar.gz",
            "cpu": "arm64",
            "executable": "typos",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/crate-ci/typos/releases/download/v{version}/typos-v{version}-aarch64-apple-darwin.tar.gz"
          },
          "macos_x86_64": {
            "asset": "typos-v{version}-x86_64-apple-darwin.tar.gz",
            "cpu": "x86_64",
            "executable": "typos",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/crate-ci/typos/releases/download/v{version}/typos-v{version}-x86_64-apple-darwin.tar.gz"
          },
          "windows_arm64": {
            "asset": "typos-v{version}-aarch64-pc-windows-msvc.zip",
            "cpu": "arm64",
            "executable": "typos.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/crate-ci/typos/releases/download/v{version}/typos-v{version}-aarch64-pc-windows-msvc.zip"
          },
          "windows_x86_64": {
            "asset": "typos-v{version}-x86_64-pc-windows-msvc.zip",
            "cpu": "x86_64",
            "executable": "typos.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/crate-ci/typos/releases/download/v{version}/typos-v{version}-x86_64-pc-windows-msvc.zip"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/crate-ci/typos/blob/v{version}/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/crate-ci/typos/blob/v{version}/LICENSE-MIT"
          }
        ],
        "release_page": "https://github.com/crate-ci/typos/releases/tag/v{version}",
        "version": "1.52.1"
      },
      "typstyle": {
        "cells": {
          "linux_arm64": {
            "asset": "typstyle-aarch64-unknown-linux-gnu",
            "cpu": "arm64",
            "executable": "typstyle-aarch64-unknown-linux-gnu",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/typstyle-rs/typstyle/releases/download/v{version}/typstyle-aarch64-unknown-linux-gnu"
          },
          "linux_x86_64": {
            "asset": "typstyle-x86_64-unknown-linux-gnu",
            "cpu": "x86_64",
            "executable": "typstyle-x86_64-unknown-linux-gnu",
            "kind": "raw",
            "os": "linux",
            "url": "https://github.com/typstyle-rs/typstyle/releases/download/v{version}/typstyle-x86_64-unknown-linux-gnu"
          },
          "macos_arm64": {
            "asset": "typstyle-aarch64-apple-darwin",
            "cpu": "arm64",
            "executable": "typstyle-aarch64-apple-darwin",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/typstyle-rs/typstyle/releases/download/v{version}/typstyle-aarch64-apple-darwin"
          },
          "macos_x86_64": {
            "asset": "typstyle-x86_64-apple-darwin",
            "cpu": "x86_64",
            "executable": "typstyle-x86_64-apple-darwin",
            "kind": "raw",
            "os": "macos",
            "url": "https://github.com/typstyle-rs/typstyle/releases/download/v{version}/typstyle-x86_64-apple-darwin"
          },
          "windows_arm64": {
            "asset": "typstyle-aarch64-pc-windows-msvc.exe",
            "cpu": "arm64",
            "executable": "typstyle-aarch64-pc-windows-msvc.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/typstyle-rs/typstyle/releases/download/v{version}/typstyle-aarch64-pc-windows-msvc.exe"
          },
          "windows_x86_64": {
            "asset": "typstyle-x86_64-pc-windows-msvc.exe",
            "cpu": "x86_64",
            "executable": "typstyle-x86_64-pc-windows-msvc.exe",
            "kind": "raw",
            "os": "windows",
            "url": "https://github.com/typstyle-rs/typstyle/releases/download/v{version}/typstyle-x86_64-pc-windows-msvc.exe"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/typstyle-rs/typstyle/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/typstyle-rs/typstyle/releases/tag/v{version}",
        "version": "0.15.2"
      },
      "uv": {
        "cells": {
          "linux_arm64": {
            "asset": "uv-aarch64-unknown-linux-gnu.tar.gz",
            "checksums_url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-aarch64-unknown-linux-gnu.tar.gz.sha256",
            "cpu": "arm64",
            "executable": "uv-aarch64-unknown-linux-gnu/uv",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-aarch64-unknown-linux-gnu.tar.gz"
          },
          "linux_x86_64": {
            "asset": "uv-x86_64-unknown-linux-gnu.tar.gz",
            "checksums_url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-x86_64-unknown-linux-gnu.tar.gz.sha256",
            "cpu": "x86_64",
            "executable": "uv-x86_64-unknown-linux-gnu/uv",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-x86_64-unknown-linux-gnu.tar.gz"
          },
          "macos_arm64": {
            "asset": "uv-aarch64-apple-darwin.tar.gz",
            "checksums_url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-aarch64-apple-darwin.tar.gz.sha256",
            "cpu": "arm64",
            "executable": "uv-aarch64-apple-darwin/uv",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-aarch64-apple-darwin.tar.gz"
          },
          "macos_x86_64": {
            "asset": "uv-x86_64-apple-darwin.tar.gz",
            "checksums_url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-x86_64-apple-darwin.tar.gz.sha256",
            "cpu": "x86_64",
            "executable": "uv-x86_64-apple-darwin/uv",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-x86_64-apple-darwin.tar.gz"
          },
          "windows_arm64": {
            "asset": "uv-aarch64-pc-windows-msvc.zip",
            "checksums_url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-aarch64-pc-windows-msvc.zip.sha256",
            "cpu": "arm64",
            "executable": "uv.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-aarch64-pc-windows-msvc.zip"
          },
          "windows_x86_64": {
            "asset": "uv-x86_64-pc-windows-msvc.zip",
            "checksums_url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-x86_64-pc-windows-msvc.zip.sha256",
            "cpu": "x86_64",
            "executable": "uv.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/astral-sh/uv/releases/download/{version}/uv-x86_64-pc-windows-msvc.zip"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/uv/blob/{version}/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/astral-sh/uv/blob/{version}/LICENSE-APACHE"
          }
        ],
        "release_page": "https://github.com/astral-sh/uv/releases/tag/{version}",
        "version": "0.13.7"
      },
      "vale": {
        "cells": {
          "linux_arm64": {
            "asset": "vale_{version}_Linux_arm64.tar.gz",
            "checksums_url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "vale",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_Linux_arm64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "vale_{version}_Linux_64-bit.tar.gz",
            "checksums_url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "vale",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_Linux_64-bit.tar.gz"
          },
          "macos_arm64": {
            "asset": "vale_{version}_macOS_arm64.tar.gz",
            "checksums_url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "vale",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_macOS_arm64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "vale_{version}_macOS_64-bit.tar.gz",
            "checksums_url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "vale",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_macOS_64-bit.tar.gz"
          },
          "windows_arm64": {
            "asset": "vale_{version}_Windows_arm64.zip",
            "checksums_url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_checksums.txt",
            "cpu": "arm64",
            "executable": "vale.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_Windows_arm64.zip"
          },
          "windows_x86_64": {
            "asset": "vale_{version}_Windows_64-bit.zip",
            "checksums_url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_checksums.txt",
            "cpu": "x86_64",
            "executable": "vale.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/vale-cli/vale/releases/download/v{version}/vale_{version}_Windows_64-bit.zip"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/vale-cli/vale/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/vale-cli/vale/releases/tag/v{version}",
        "version": "3.26.0"
      },
      "wasmtime": {
        "cells": {
          "linux_arm64": {
            "asset": "wasmtime-v{version}-aarch64-linux.tar.xz",
            "cpu": "arm64",
            "executable": "wasmtime-v{version}-aarch64-linux/wasmtime",
            "kind": "tar.xz",
            "os": "linux",
            "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v{version}/wasmtime-v{version}-aarch64-linux.tar.xz"
          },
          "linux_x86_64": {
            "asset": "wasmtime-v{version}-x86_64-linux.tar.xz",
            "cpu": "x86_64",
            "executable": "wasmtime-v{version}-x86_64-linux/wasmtime",
            "kind": "tar.xz",
            "os": "linux",
            "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v{version}/wasmtime-v{version}-x86_64-linux.tar.xz"
          },
          "macos_arm64": {
            "asset": "wasmtime-v{version}-aarch64-macos.tar.xz",
            "cpu": "arm64",
            "executable": "wasmtime-v{version}-aarch64-macos/wasmtime",
            "kind": "tar.xz",
            "os": "macos",
            "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v{version}/wasmtime-v{version}-aarch64-macos.tar.xz"
          },
          "macos_x86_64": {
            "asset": "wasmtime-v{version}-x86_64-macos.tar.xz",
            "cpu": "x86_64",
            "executable": "wasmtime-v{version}-x86_64-macos/wasmtime",
            "kind": "tar.xz",
            "os": "macos",
            "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v{version}/wasmtime-v{version}-x86_64-macos.tar.xz"
          },
          "windows_arm64": {
            "asset": "wasmtime-v{version}-aarch64-windows.zip",
            "cpu": "arm64",
            "executable": "wasmtime-v{version}-aarch64-windows/wasmtime.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v{version}/wasmtime-v{version}-aarch64-windows.zip"
          },
          "windows_x86_64": {
            "asset": "wasmtime-v{version}-x86_64-windows.zip",
            "cpu": "x86_64",
            "executable": "wasmtime-v{version}-x86_64-windows/wasmtime.exe",
            "kind": "zip",
            "os": "windows",
            "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v{version}/wasmtime-v{version}-x86_64-windows.zip"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0 WITH LLVM-exception",
            "source": "https://github.com/bytecodealliance/wasmtime/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/bytecodealliance/wasmtime/releases/tag/v{version}",
        "version": "50.0.5"
      },
      "yamlfmt": {
        "cells": {
          "linux_arm64": {
            "asset": "yamlfmt_{version}_Linux_arm64.tar.gz",
            "checksums_url": "https://github.com/google/yamlfmt/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "yamlfmt",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/google/yamlfmt/releases/download/v{version}/yamlfmt_{version}_Linux_arm64.tar.gz"
          },
          "linux_x86_64": {
            "asset": "yamlfmt_{version}_Linux_x86_64.tar.gz",
            "checksums_url": "https://github.com/google/yamlfmt/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "yamlfmt",
            "kind": "tar.gz",
            "os": "linux",
            "url": "https://github.com/google/yamlfmt/releases/download/v{version}/yamlfmt_{version}_Linux_x86_64.tar.gz"
          },
          "macos_arm64": {
            "asset": "yamlfmt_{version}_Darwin_arm64.tar.gz",
            "checksums_url": "https://github.com/google/yamlfmt/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "yamlfmt",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/google/yamlfmt/releases/download/v{version}/yamlfmt_{version}_Darwin_arm64.tar.gz"
          },
          "macos_x86_64": {
            "asset": "yamlfmt_{version}_Darwin_x86_64.tar.gz",
            "checksums_url": "https://github.com/google/yamlfmt/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "yamlfmt",
            "kind": "tar.gz",
            "os": "macos",
            "url": "https://github.com/google/yamlfmt/releases/download/v{version}/yamlfmt_{version}_Darwin_x86_64.tar.gz"
          },
          "windows_arm64": {
            "asset": "yamlfmt_{version}_Windows_arm64.tar.gz",
            "checksums_url": "https://github.com/google/yamlfmt/releases/download/v{version}/checksums.txt",
            "cpu": "arm64",
            "executable": "yamlfmt.exe",
            "kind": "tar.gz",
            "os": "windows",
            "url": "https://github.com/google/yamlfmt/releases/download/v{version}/yamlfmt_{version}_Windows_arm64.tar.gz"
          },
          "windows_x86_64": {
            "asset": "yamlfmt_{version}_Windows_x86_64.tar.gz",
            "checksums_url": "https://github.com/google/yamlfmt/releases/download/v{version}/checksums.txt",
            "cpu": "x86_64",
            "executable": "yamlfmt.exe",
            "kind": "tar.gz",
            "os": "windows",
            "url": "https://github.com/google/yamlfmt/releases/download/v{version}/yamlfmt_{version}_Windows_x86_64.tar.gz"
          }
        },
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/yamlfmt/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://github.com/google/yamlfmt/releases/tag/v{version}",
        "version": "0.21.0"
      },
      "zizmor": {
        "cells": {
          "linux_arm64": {
            "asset": "zizmor-{version}-py3-none-manylinux_2_24_aarch64.whl",
            "cpu": "arm64",
            "executable": "zizmor-{version}.data/scripts/zizmor",
            "kind": "zip",
            "os": "linux",
            "pypi": {
              "filename": "zizmor-{version}-py3-none-manylinux_2_24_aarch64.whl",
              "project": "zizmor"
            },
            "url": "https://files.pythonhosted.org/packages/be/18/8d66db6e98c89f5d647236e282062d8ccc73f7ba759f7ef8dd6204683518/zizmor-{version}-py3-none-manylinux_2_24_aarch64.whl"
          },
          "linux_x86_64": {
            "asset": "zizmor-{version}-py3-none-manylinux_2_28_x86_64.whl",
            "cpu": "x86_64",
            "executable": "zizmor-{version}.data/scripts/zizmor",
            "kind": "zip",
            "os": "linux",
            "pypi": {
              "filename": "zizmor-{version}-py3-none-manylinux_2_28_x86_64.whl",
              "project": "zizmor"
            },
            "url": "https://files.pythonhosted.org/packages/6f/b2/45f4fcb6f428e774750709ecf5320ba6d96393c03b941d9f37a4586f6924/zizmor-{version}-py3-none-manylinux_2_28_x86_64.whl"
          },
          "macos_arm64": {
            "asset": "zizmor-{version}-py3-none-macosx_11_0_arm64.whl",
            "cpu": "arm64",
            "executable": "zizmor-{version}.data/scripts/zizmor",
            "kind": "zip",
            "os": "macos",
            "pypi": {
              "filename": "zizmor-{version}-py3-none-macosx_11_0_arm64.whl",
              "project": "zizmor"
            },
            "url": "https://files.pythonhosted.org/packages/cd/68/a258299c0fdb3c266c2df0d422da6380df5602c6b0373af3fbe461231290/zizmor-{version}-py3-none-macosx_11_0_arm64.whl"
          },
          "macos_x86_64": {
            "asset": "zizmor-{version}-py3-none-macosx_10_12_x86_64.whl",
            "cpu": "x86_64",
            "executable": "zizmor-{version}.data/scripts/zizmor",
            "kind": "zip",
            "os": "macos",
            "pypi": {
              "filename": "zizmor-{version}-py3-none-macosx_10_12_x86_64.whl",
              "project": "zizmor"
            },
            "url": "https://files.pythonhosted.org/packages/98/19/e5eeae31466ee7fe7919050bca7993ecade4878801cd2174d05b1c2da166/zizmor-{version}-py3-none-macosx_10_12_x86_64.whl"
          },
          "windows_arm64": {
            "asset": "zizmor-{version}-py3-none-win_arm64.whl",
            "cpu": "arm64",
            "executable": "zizmor-{version}.data/scripts/zizmor.exe",
            "kind": "zip",
            "os": "windows",
            "pypi": {
              "filename": "zizmor-{version}-py3-none-win_arm64.whl",
              "project": "zizmor"
            },
            "url": "https://files.pythonhosted.org/packages/ff/74/4629954a4ccfcd3434509b5228f0357f934a16abc455cf1d2a1b4f7346cc/zizmor-{version}-py3-none-win_arm64.whl"
          },
          "windows_x86_64": {
            "asset": "zizmor-{version}-py3-none-win_amd64.whl",
            "cpu": "x86_64",
            "executable": "zizmor-{version}.data/scripts/zizmor.exe",
            "kind": "zip",
            "os": "windows",
            "pypi": {
              "filename": "zizmor-{version}-py3-none-win_amd64.whl",
              "project": "zizmor"
            },
            "url": "https://files.pythonhosted.org/packages/0f/1f/1ed88cac316f248c7851860bd209ce2a2abf1a2481d887b8a78619dd4a39/zizmor-{version}-py3-none-win_amd64.whl"
          }
        },
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/zizmorcore/zizmor/blob/v{version}/LICENSE"
          }
        ],
        "release_page": "https://pypi.org/project/zizmor/{version}/",
        "version": "1.32.0"
      }
    }
  },
  "dx_quality_tools": {
    "actionlint": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.txt",
              "size": 1067
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 8243
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/README.md",
              "size": 768
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/api.md",
              "size": 4290
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/checks.md",
              "size": 129765
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/config.md",
              "size": 3525
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/install.md",
              "size": 6950
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/reference.md",
              "size": 1634
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/usage.md",
              "size": 19841
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "man/actionlint.1",
              "size": 7278
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "actionlint",
              "size": 5832866
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "actionlint",
        "executable_sha256": "ac0323433c2853ec3fb978c611430c5b3dc5d43c58d1a1ec031b00ab572beb60",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/rhysd/actionlint/blob/v1.7.12/LICENSE.txt"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "325e971b6ba9bfa504672e29be93c24981eeb1c07576d730e9f7c8805afff0c6",
        "size": 2111482,
        "tool": "actionlint",
        "upstream_version": "1.7.12",
        "url": "https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_arm64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.txt",
              "size": 1067
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 8243
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/README.md",
              "size": 768
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/api.md",
              "size": 4290
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/checks.md",
              "size": 129765
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/config.md",
              "size": 3525
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/install.md",
              "size": 6950
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/reference.md",
              "size": 1634
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/usage.md",
              "size": 19841
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "man/actionlint.1",
              "size": 7278
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "actionlint",
              "size": 6074530
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "actionlint",
        "executable_sha256": "c872d6db8c6bf83a8eaa704fc93999f027d55dffbc63b8a6abdccb47df5f4cd4",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/rhysd/actionlint/blob/v1.7.12/LICENSE.txt"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8",
        "size": 2353908,
        "tool": "actionlint",
        "upstream_version": "1.7.12",
        "url": "https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.txt",
              "size": 1067
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 8243
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/README.md",
              "size": 768
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/api.md",
              "size": 4290
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/checks.md",
              "size": 129765
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/config.md",
              "size": 3525
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/install.md",
              "size": 6950
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/reference.md",
              "size": 1634
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/usage.md",
              "size": 19841
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "man/actionlint.1",
              "size": 7278
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "actionlint",
              "size": 5829842
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "actionlint",
        "executable_sha256": "8db11704dc296f096216db4db65d86cd7f0ebfdf4c38453a1da276b137b88388",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/rhysd/actionlint/blob/v1.7.12/LICENSE.txt"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "aba9ced2dee8d27fecca3dc7feb1a7f9a52caefa1eb46f3271ea66b6e0e6953f",
        "size": 2164202,
        "tool": "actionlint",
        "upstream_version": "1.7.12",
        "url": "https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_darwin_arm64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.txt",
              "size": 1067
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 8243
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/README.md",
              "size": 768
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/api.md",
              "size": 4290
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/checks.md",
              "size": 129765
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/config.md",
              "size": 3525
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/install.md",
              "size": 6950
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/reference.md",
              "size": 1634
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/usage.md",
              "size": 19841
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "man/actionlint.1",
              "size": 7278
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "actionlint",
              "size": 6120448
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "actionlint",
        "executable_sha256": "d1f7cee75ae2873609bd9567b4600bebc5315a5e733e73202987a44fafdd53b2",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/rhysd/actionlint/blob/v1.7.12/LICENSE.txt"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "5b44c3bc2255115c9b69e30efc0fecdf498fdb63c5d58e17084fd5f16324c644",
        "size": 2355828,
        "tool": "actionlint",
        "upstream_version": "1.7.12",
        "url": "https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_darwin_amd64.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.txt",
              "size": 1067
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 8243
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/README.md",
              "size": 768
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/api.md",
              "size": 4290
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/checks.md",
              "size": 129765
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/config.md",
              "size": 3525
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/install.md",
              "size": 6950
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/reference.md",
              "size": 1634
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/usage.md",
              "size": 19841
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "man/actionlint.1",
              "size": 7278
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "actionlint.exe",
              "size": 5989376
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "actionlint.exe",
        "executable_sha256": "dc172c9dd32275b4a563143a318a48c91dff44fabafb23b7d1a05ed9c106a488",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/rhysd/actionlint/blob/v1.7.12/LICENSE.txt"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "cadcf7ea4efe3a68728893813643cebe1185e5b1d4be5b96245f65c9a4d5ea41",
        "size": 2200159,
        "tool": "actionlint",
        "upstream_version": "1.7.12",
        "url": "https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_windows_arm64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.txt",
              "size": 1067
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 8243
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/README.md",
              "size": 768
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/api.md",
              "size": 4290
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/checks.md",
              "size": 129765
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/config.md",
              "size": 3525
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/install.md",
              "size": 6950
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/reference.md",
              "size": 1634
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "docs/usage.md",
              "size": 19841
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "man/actionlint.1",
              "size": 7278
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "actionlint.exe",
              "size": 6432768
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "actionlint.exe",
        "executable_sha256": "54ca21be3de4c7cfa26914aa8b61bd76bf573ef3caac5f80d110558cdf241718",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/rhysd/actionlint/blob/v1.7.12/LICENSE.txt"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "6e7241b51e6817ea6a047693d8e6fed13b31819c9a0dd6c5a726e1592d22f6e9",
        "size": 2479065,
        "tool": "actionlint",
        "upstream_version": "1.7.12",
        "url": "https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_windows_amd64.zip"
      }
    },
    "ast_grep": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.18",
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "sg",
              "size": 433792
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ast-grep",
              "size": 57353312
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "ast-grep",
        "executable_sha256": "8c9b759bc9256a90f3a1447f07520f44d05d7add9982223bc49f6247f1a90e57",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/ast-grep/ast-grep/blob/0.51.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "ld-linux-aarch64.so.1",
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "f69f77886e2facaf1ef953566f2dc50cbdc8a6ee0f491d77bbb213443fc7113b",
        "size": 8790763,
        "tool": "ast_grep",
        "upstream_version": "0.51.4",
        "url": "https://github.com/ast-grep/ast-grep/releases/download/0.51.4/app-aarch64-unknown-linux-gnu.zip"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.34",
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "sg",
              "size": 422624
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ast-grep",
              "size": 58187544
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ast-grep",
        "executable_sha256": "5ceda19837666c23f196d802402e17d13ce5b1bc9af3a9fb0d6e5cb8f96568b4",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/ast-grep/ast-grep/blob/0.51.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libgcc_s.so.1",
          "libm.so.6"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "d45e3e09868fe7feda84a8d3ea507529c651b5a251e4a39b628a4030180b02e1",
        "size": 9141194,
        "tool": "ast_grep",
        "upstream_version": "0.51.4",
        "url": "https://github.com/ast-grep/ast-grep/releases/download/0.51.4/app-x86_64-unknown-linux-gnu.zip"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "sg",
              "size": 416160
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ast-grep",
              "size": 56497776
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "ast-grep",
        "executable_sha256": "273448fb8a2e3d1df8c41e91be5906ae3613b57fb4eaf010cd387c2c7935cf56",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/ast-grep/ast-grep/blob/0.51.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "84f40ecf1732d4c3adf62a1a5e4b4d02f825f05cf82acdfcd71a85e7100fea2c",
        "size": 8911538,
        "tool": "ast_grep",
        "upstream_version": "0.51.4",
        "url": "https://github.com/ast-grep/ast-grep/releases/download/0.51.4/app-aarch64-apple-darwin.zip"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "sg",
              "size": 405192
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ast-grep",
              "size": 56962784
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ast-grep",
        "executable_sha256": "8920d836c6c74eea4bce53d36c4242e10d49582f1d337376a54bebbb3b1042d2",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/ast-grep/ast-grep/blob/0.51.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "ac58607739258f84bcfa3ca1dac5cfff91f264135a9ade70893f4d2bae826ff3",
        "size": 8983344,
        "tool": "ast_grep",
        "upstream_version": "0.51.4",
        "url": "https://github.com/ast-grep/ast-grep/releases/download/0.51.4/app-x86_64-apple-darwin.zip"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "ast-grep.exe",
              "size": 55747584
            },
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "sg.exe",
              "size": 55748096
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "ast-grep.exe",
        "executable_sha256": "05f40f014a6bc4e931fab9ebb9bd2ca8eef447af6110cbf4403b877cd4ee424b",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/ast-grep/ast-grep/blob/0.51.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "6b7802e86c7a954222471320ddcceea1937d8f1932667bec2e0a0dbd815d9de5",
        "size": 16150015,
        "tool": "ast_grep",
        "upstream_version": "0.51.4",
        "url": "https://github.com/ast-grep/ast-grep/releases/download/0.51.4/app-aarch64-pc-windows-msvc.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "ast-grep.exe",
              "size": 57635840
            },
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "sg.exe",
              "size": 57636864
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ast-grep.exe",
        "executable_sha256": "1c77cb560e75d738160303c9c6fbc66332cc763d8b2e789428edecb2237fc44e",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/ast-grep/ast-grep/blob/0.51.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "815abb95d923b4468dc5cae419b8e5af337de2622711cff51545539294114295",
        "size": 16909217,
        "tool": "ast_grep",
        "upstream_version": "0.51.4",
        "url": "https://github.com/ast-grep/ast-grep/releases/download/0.51.4/app-x86_64-pc-windows-msvc.zip"
      }
    },
    "bicep": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.27",
          "libstdcxx": "3.4.22"
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "bicep-linux-arm64",
        "executable_sha256": "48d8f152bd78c8848a41a07ac2d12b573306d9329fc961a85354a98a95cc275e",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/Azure/bicep/blob/v0.49.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "ld-linux-aarch64.so.1",
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0",
          "librt.so.1",
          "libstdc++.so.6"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "48d8f152bd78c8848a41a07ac2d12b573306d9329fc961a85354a98a95cc275e",
        "size": 118882803,
        "tool": "bicep",
        "upstream_version": "0.49.2",
        "url": "https://github.com/Azure/bicep/releases/download/v0.49.2/bicep-linux-arm64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.27",
          "libstdcxx": "3.4.22"
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "bicep-linux-x64",
        "executable_sha256": "0ab9de90c2493f206f8281bae74f9ee2d5ed3605548dab1adf41fef185e1f7c5",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/Azure/bicep/blob/v0.49.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "ld-linux-x86-64.so.2",
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0",
          "librt.so.1",
          "libstdc++.so.6"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "0ab9de90c2493f206f8281bae74f9ee2d5ed3605548dab1adf41fef185e1f7c5",
        "size": 124059770,
        "tool": "bicep",
        "upstream_version": "0.49.2",
        "url": "https://github.com/Azure/bicep/releases/download/v0.49.2/bicep-linux-x64"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "bicep-osx-arm64",
        "executable_sha256": "8ae74a6cf9cbba0cb220c40cf0e955f98d59df950afab07c21b7bcb78c9c5d68",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/Azure/bicep/blob/v0.49.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "8ae74a6cf9cbba0cb220c40cf0e955f98d59df950afab07c21b7bcb78c9c5d68",
        "size": 118862032,
        "tool": "bicep",
        "upstream_version": "0.49.2",
        "url": "https://github.com/Azure/bicep/releases/download/v0.49.2/bicep-osx-arm64"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "bicep-osx-x64",
        "executable_sha256": "1403cd4b17178c40ee87a40222ce318a31a2b95db7bbcd964c03780cad89dc5e",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/Azure/bicep/blob/v0.49.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "1403cd4b17178c40ee87a40222ce318a31a2b95db7bbcd964c03780cad89dc5e",
        "size": 124315472,
        "tool": "bicep",
        "upstream_version": "0.49.2",
        "url": "https://github.com/Azure/bicep/releases/download/v0.49.2/bicep-osx-x64"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "bicep-win-arm64.exe",
        "executable_sha256": "0576e45158736546ef16bf0f5f6403cb3ec88cc560b23f802bb9d48e0edf65ea",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/Azure/bicep/blob/v0.49.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "0576e45158736546ef16bf0f5f6403cb3ec88cc560b23f802bb9d48e0edf65ea",
        "size": 124257720,
        "tool": "bicep",
        "upstream_version": "0.49.2",
        "url": "https://github.com/Azure/bicep/releases/download/v0.49.2/bicep-win-arm64.exe"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "bicep-win-x64.exe",
        "executable_sha256": "acfff0453c9bcf442aa97103acbcd845ef366634e6ea2a2ba5734514409ce9c3",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/Azure/bicep/blob/v0.49.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "acfff0453c9bcf442aa97103acbcd845ef366634e6ea2a2ba5734514409ce9c3",
        "size": 126668256,
        "tool": "bicep",
        "upstream_version": "0.49.2",
        "url": "https://github.com/Azure/bicep/releases/download/v0.49.2/bicep-win-x64.exe"
      }
    },
    "biome": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.30",
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "package/biome",
              "size": 88150672
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/package.json",
              "size": 401
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/CHANGELOG.md",
              "size": 1077
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "package/biome",
        "executable_sha256": "bd0c5860a6220b68ceb82d7a00b7a4ed97fbaf3904eb41bcb897f9ec74af4148",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "b11f87e9dd49587b9d2df635a5a510c6d3e19589e72b372b252088800a995e9f",
        "size": 32831749,
        "tool": "biome",
        "upstream_version": "2.6.6",
        "url": "https://registry.npmjs.org/@biomejs/cli-linux-arm64/-/cli-linux-arm64-2.6.6.tgz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.30",
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "package/biome",
              "size": 96796344
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/package.json",
              "size": 397
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/CHANGELOG.md",
              "size": 1075
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "package/biome",
        "executable_sha256": "69ca8e9ff548091b2bfbd178d6f73142b483a5257b07854de702c68fb7f8c06b",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "c6c798a23f12c2222ab99a458680d3a3b0d28474adaea5f3ad9bb78340341fcd",
        "size": 34298406,
        "tool": "biome",
        "upstream_version": "2.6.6",
        "url": "https://registry.npmjs.org/@biomejs/cli-linux-x64/-/cli-linux-x64-2.6.6.tgz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "package/biome",
              "size": 84933216
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/package.json",
              "size": 374
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/CHANGELOG.md",
              "size": 1078
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "package/biome",
        "executable_sha256": "dec6124a5e3ea475e8625a7a85b5a2ec939c1077624f95b78cfc1cb96199fab1",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "76a370104d7021d15b8e7156ab1304175a7186dd229fb6564ee0c72e3b390ad8",
        "size": 31746856,
        "tool": "biome",
        "upstream_version": "2.6.6",
        "url": "https://registry.npmjs.org/@biomejs/cli-darwin-arm64/-/cli-darwin-arm64-2.6.6.tgz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "package/biome",
              "size": 88500984
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/package.json",
              "size": 370
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/CHANGELOG.md",
              "size": 1076
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "package/biome",
        "executable_sha256": "b92f74faad4521cff6bc45b54fc3806562d9aa136f8655222f1266e9819526e1",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "6ff9d99d13a78acd281f1ce4b2650c20b812b2b872f3ff75e466c65528a3f6d1",
        "size": 33146798,
        "tool": "biome",
        "upstream_version": "2.6.6",
        "url": "https://registry.npmjs.org/@biomejs/cli-darwin-x64/-/cli-darwin-x64-2.6.6.tgz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "package/biome.exe",
              "size": 98599936
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/package.json",
              "size": 372
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/CHANGELOG.md",
              "size": 1077
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "package/biome.exe",
        "executable_sha256": "bafa8941638d2347d8fb9243ca5b7ee7d7e3e6bc96ca8c3de99a24be51274cae",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "4bc5eb9678f6cd5953d2da333b046f3d4e6022d28e08e95c7eb4e87d1e82a96d",
        "size": 34813377,
        "tool": "biome",
        "upstream_version": "2.6.6",
        "url": "https://registry.npmjs.org/@biomejs/cli-win32-arm64/-/cli-win32-arm64-2.6.6.tgz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "package/biome.exe",
              "size": 114568192
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/package.json",
              "size": 368
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "package/CHANGELOG.md",
              "size": 1075
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "package/biome.exe",
        "executable_sha256": "d3aac0b55e1b52ce586892b7c64de6bd2fc3774fe5b71129426af92c8a3c0571",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/biomejs/biome/blob/main/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "a2210688b2d1d1100ffd9f41108749bac1ac7a84453d34527a243703f28d06ba",
        "size": 36958073,
        "tool": "biome",
        "upstream_version": "2.6.6",
        "url": "https://registry.npmjs.org/@biomejs/cli-win32-x64/-/cli-win32-x64-2.6.6.tgz"
      }
    },
    "buf": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "buf-Linux-aarch64",
        "executable_sha256": "00eb190aa82df17f393e05b04889cc60a0b13b3259d336e21a87d5f23ab4fd26",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bufbuild/buf/blob/v1.75.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "00eb190aa82df17f393e05b04889cc60a0b13b3259d336e21a87d5f23ab4fd26",
        "size": 43843744,
        "tool": "buf",
        "upstream_version": "1.75.0",
        "url": "https://github.com/bufbuild/buf/releases/download/v1.75.0/buf-Linux-aarch64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "buf-Linux-x86_64",
        "executable_sha256": "fad1e38d6909bbb583a4da81d8c02a01046e2cd663bde7e337dd24277393764b",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bufbuild/buf/blob/v1.75.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "fad1e38d6909bbb583a4da81d8c02a01046e2cd663bde7e337dd24277393764b",
        "size": 46764192,
        "tool": "buf",
        "upstream_version": "1.75.0",
        "url": "https://github.com/bufbuild/buf/releases/download/v1.75.0/buf-Linux-x86_64"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "buf-Darwin-arm64",
        "executable_sha256": "f71b009ebd8530b12fd85b060c6c245e15d6e5110ccc8da48d8b6fa71e59330b",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bufbuild/buf/blob/v1.75.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "f71b009ebd8530b12fd85b060c6c245e15d6e5110ccc8da48d8b6fa71e59330b",
        "size": 45408338,
        "tool": "buf",
        "upstream_version": "1.75.0",
        "url": "https://github.com/bufbuild/buf/releases/download/v1.75.0/buf-Darwin-arm64"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "buf-Darwin-x86_64",
        "executable_sha256": "ff6d0979143c661d59178a032c57be883b2ac03dc9bf7d00ffca222b0354bd46",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bufbuild/buf/blob/v1.75.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "ff6d0979143c661d59178a032c57be883b2ac03dc9bf7d00ffca222b0354bd46",
        "size": 48048320,
        "tool": "buf",
        "upstream_version": "1.75.0",
        "url": "https://github.com/bufbuild/buf/releases/download/v1.75.0/buf-Darwin-x86_64"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "buf-Windows-arm64.exe",
        "executable_sha256": "57fdfac407c0538707a7d8f7ddc13fcd8770e3c58dcffe7d55e7d8f1804cca61",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bufbuild/buf/blob/v1.75.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "57fdfac407c0538707a7d8f7ddc13fcd8770e3c58dcffe7d55e7d8f1804cca61",
        "size": 44268544,
        "tool": "buf",
        "upstream_version": "1.75.0",
        "url": "https://github.com/bufbuild/buf/releases/download/v1.75.0/buf-Windows-arm64.exe"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "buf-Windows-x86_64.exe",
        "executable_sha256": "de35b288e7962ac72aefee5048aff80551a4f0e6ac865a21f838693461ac8b8d",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bufbuild/buf/blob/v1.75.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "de35b288e7962ac72aefee5048aff80551a4f0e6ac865a21f838693461ac8b8d",
        "size": 47835648,
        "tool": "buf",
        "upstream_version": "1.75.0",
        "url": "https://github.com/bufbuild/buf/releases/download/v1.75.0/buf-Windows-x86_64.exe"
      }
    },
    "buildifier": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "buildifier-linux-arm64",
        "executable_sha256": "e33b41bdb36eca5dfa69647333f4f148272654b98cddcea12f38fac5ec0a00ff",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bazel-contrib/buildtools/blob/v10.2.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "e33b41bdb36eca5dfa69647333f4f148272654b98cddcea12f38fac5ec0a00ff",
        "size": 9657532,
        "tool": "buildifier",
        "upstream_version": "10.2.0",
        "url": "https://github.com/bazel-contrib/buildtools/releases/download/v10.2.0/buildifier-linux-arm64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "buildifier-linux-amd64",
        "executable_sha256": "470844069d710d0b7740e55007071c63e4d00be89a833dce5d1a91790e84dc28",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bazel-contrib/buildtools/blob/v10.2.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "470844069d710d0b7740e55007071c63e4d00be89a833dce5d1a91790e84dc28",
        "size": 10125846,
        "tool": "buildifier",
        "upstream_version": "10.2.0",
        "url": "https://github.com/bazel-contrib/buildtools/releases/download/v10.2.0/buildifier-linux-amd64"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "buildifier-darwin-arm64",
        "executable_sha256": "d9c9c3a2826d1d8f592a9d463e62aed7f4dcacc5ab48e8de6be53c420b34b971",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bazel-contrib/buildtools/blob/v10.2.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "d9c9c3a2826d1d8f592a9d463e62aed7f4dcacc5ab48e8de6be53c420b34b971",
        "size": 9747106,
        "tool": "buildifier",
        "upstream_version": "10.2.0",
        "url": "https://github.com/bazel-contrib/buildtools/releases/download/v10.2.0/buildifier-darwin-arm64"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "buildifier-darwin-amd64",
        "executable_sha256": "9e78881e91266e3567ed6d590f6c19bb5cd8cfa7aa80c7e1b6e479264d1051b8",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bazel-contrib/buildtools/blob/v10.2.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "9e78881e91266e3567ed6d590f6c19bb5cd8cfa7aa80c7e1b6e479264d1051b8",
        "size": 10212352,
        "tool": "buildifier",
        "upstream_version": "10.2.0",
        "url": "https://github.com/bazel-contrib/buildtools/releases/download/v10.2.0/buildifier-darwin-amd64"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "buildifier-windows-arm64.exe",
        "executable_sha256": "bf213d214296346f859a6f1135168161cf86d7c1ca49df41426790a139b574e8",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bazel-contrib/buildtools/blob/v10.2.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "bf213d214296346f859a6f1135168161cf86d7c1ca49df41426790a139b574e8",
        "size": 9591296,
        "tool": "buildifier",
        "upstream_version": "10.2.0",
        "url": "https://github.com/bazel-contrib/buildtools/releases/download/v10.2.0/buildifier-windows-arm64.exe"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "buildifier-windows-amd64.exe",
        "executable_sha256": "ae9b0632ff4bc56607b9c8512716b7fd63371387136005d25e94ec668f89361d",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/bazel-contrib/buildtools/blob/v10.2.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "ae9b0632ff4bc56607b9c8512716b7fd63371387136005d25e94ec668f89361d",
        "size": 10277888,
        "tool": "buildifier",
        "upstream_version": "10.2.0",
        "url": "https://github.com/bazel-contrib/buildtools/releases/download/v10.2.0/buildifier-windows-amd64.exe"
      }
    },
    "cargo_deny": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "cargo-deny-0.22.2-aarch64-unknown-linux-musl",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-aarch64-unknown-linux-musl/LICENSE-MIT",
              "size": 1058
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "cargo-deny-0.22.2-aarch64-unknown-linux-musl/cargo-deny",
              "size": 7803816
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-aarch64-unknown-linux-musl/README.md",
              "size": 4965
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-aarch64-unknown-linux-musl/LICENSE-APACHE",
              "size": 10850
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "cargo-deny-0.22.2-aarch64-unknown-linux-musl/cargo-deny",
        "executable_sha256": "088fd254e43afea120a9789fa78ab7cbed4f1c5267bdef0313c993c93a8aa927",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/LICENSE-APACHE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "e35a08517fd126a360361b316af76fbbbb55e608ce765010a9b5a537851b80fd",
        "size": 4726397,
        "tool": "cargo_deny",
        "upstream_version": "0.22.2",
        "url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.2/cargo-deny-0.22.2-aarch64-unknown-linux-musl.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "cargo-deny-0.22.2-x86_64-unknown-linux-musl",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-x86_64-unknown-linux-musl/LICENSE-MIT",
              "size": 1058
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "cargo-deny-0.22.2-x86_64-unknown-linux-musl/cargo-deny",
              "size": 9049584
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-x86_64-unknown-linux-musl/README.md",
              "size": 4965
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-x86_64-unknown-linux-musl/LICENSE-APACHE",
              "size": 10850
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "cargo-deny-0.22.2-x86_64-unknown-linux-musl/cargo-deny",
        "executable_sha256": "da62dad53fba572b3757248afee158e1d9e235f87d4e4956bf6d197ee9d6abc2",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/LICENSE-APACHE"
          }
        ],
        "linkage": "static-pie",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "9f831cfb5d03a5093c0810091a7bd3b5e4724a1288cbe5718d8ce8cef2590adf",
        "size": 5045939,
        "tool": "cargo_deny",
        "upstream_version": "0.22.2",
        "url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.2/cargo-deny-0.22.2-x86_64-unknown-linux-musl.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "cargo-deny-0.22.2-aarch64-apple-darwin",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-aarch64-apple-darwin/LICENSE-APACHE",
              "size": 10850
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-aarch64-apple-darwin/README.md",
              "size": 4965
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "cargo-deny-0.22.2-aarch64-apple-darwin/cargo-deny",
              "size": 7671608
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-aarch64-apple-darwin/LICENSE-MIT",
              "size": 1058
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "cargo-deny-0.22.2-aarch64-apple-darwin/cargo-deny",
        "executable_sha256": "266eef18b69cb21ae89440f0efb5ca7c0d01da72fdba1a414368bd470d7f60d3",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "901e729e66a544985d85762b75d6e109e06a67372c8176a4faf7ef30ec2468cd",
        "size": 4614079,
        "tool": "cargo_deny",
        "upstream_version": "0.22.2",
        "url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.2/cargo-deny-0.22.2-aarch64-apple-darwin.tar.gz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "cargo-deny-0.22.2-x86_64-pc-windows-msvc",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "cargo-deny-0.22.2-x86_64-pc-windows-msvc/cargo-deny.exe",
              "size": 9144320
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-x86_64-pc-windows-msvc/LICENSE-APACHE",
              "size": 10850
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-x86_64-pc-windows-msvc/LICENSE-MIT",
              "size": 1058
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "cargo-deny-0.22.2-x86_64-pc-windows-msvc/README.md",
              "size": 4965
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "cargo-deny-0.22.2-x86_64-pc-windows-msvc/cargo-deny.exe",
        "executable_sha256": "5a13d3ac867264578357be5faf8f2ec83993bd31394456083500705ca8a49f16",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "da696b3647f5a661d599807cadb13ed120e56fb421ee3ef113082c274194572c",
        "size": 4885114,
        "tool": "cargo_deny",
        "upstream_version": "0.22.2",
        "url": "https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.2/cargo-deny-0.22.2-x86_64-pc-windows-msvc.tar.gz"
      }
    },
    "checkmake": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "checkmake-v0.3.2.linux.arm64",
        "executable_sha256": "409167c4abb99407bd232c3bbd351b8a39df57997feafde5a08bddffb0f2dcb4",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/checkmake/checkmake/blob/v0.3.2/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "409167c4abb99407bd232c3bbd351b8a39df57997feafde5a08bddffb0f2dcb4",
        "size": 7393482,
        "tool": "checkmake",
        "upstream_version": "0.3.2",
        "url": "https://github.com/checkmake/checkmake/releases/download/v0.3.2/checkmake-v0.3.2.linux.arm64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": "2.34",
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "checkmake-v0.3.2.linux.amd64",
        "executable_sha256": "e2effb876913f3ee2caef0ba35f6202c5e8a3cd55a077d8d2b9ce2034257b6af",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/checkmake/checkmake/blob/v0.3.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libresolv.so.2"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "e2effb876913f3ee2caef0ba35f6202c5e8a3cd55a077d8d2b9ce2034257b6af",
        "size": 7763608,
        "tool": "checkmake",
        "upstream_version": "0.3.2",
        "url": "https://github.com/checkmake/checkmake/releases/download/v0.3.2/checkmake-v0.3.2.linux.amd64"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "checkmake-v0.3.2.darwin.arm64",
        "executable_sha256": "d5dab7169d1cb246b380ed5e7fc1e6aded301d453db258f858e774422d25961f",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/checkmake/checkmake/blob/v0.3.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "d5dab7169d1cb246b380ed5e7fc1e6aded301d453db258f858e774422d25961f",
        "size": 7625682,
        "tool": "checkmake",
        "upstream_version": "0.3.2",
        "url": "https://github.com/checkmake/checkmake/releases/download/v0.3.2/checkmake-v0.3.2.darwin.arm64"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "checkmake-v0.3.2.darwin.amd64",
        "executable_sha256": "82942043a4766b9fb3ffe6c77584df7d6c832bfa00571f234d257799f492fdd7",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/checkmake/checkmake/blob/v0.3.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "82942043a4766b9fb3ffe6c77584df7d6c832bfa00571f234d257799f492fdd7",
        "size": 7919088,
        "tool": "checkmake",
        "upstream_version": "0.3.2",
        "url": "https://github.com/checkmake/checkmake/releases/download/v0.3.2/checkmake-v0.3.2.darwin.amd64"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "checkmake-v0.3.2.windows.arm64.exe",
        "executable_sha256": "571b6440776236a3626c5fc9aeaef7da78eee625683f181af89439028996c611",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/checkmake/checkmake/blob/v0.3.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "571b6440776236a3626c5fc9aeaef7da78eee625683f181af89439028996c611",
        "size": 7609856,
        "tool": "checkmake",
        "upstream_version": "0.3.2",
        "url": "https://github.com/checkmake/checkmake/releases/download/v0.3.2/checkmake-v0.3.2.windows.arm64.exe"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "checkmake-v0.3.2.windows.amd64.exe",
        "executable_sha256": "6adf4bde2dbfe8001ecf2918abfe02f7a57191568f1d185537eccd9c59625dca",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/checkmake/checkmake/blob/v0.3.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "6adf4bde2dbfe8001ecf2918abfe02f7a57191568f1d185537eccd9c59625dca",
        "size": 8089600,
        "tool": "checkmake",
        "upstream_version": "0.3.2",
        "url": "https://github.com/checkmake/checkmake/releases/download/v0.3.2/checkmake-v0.3.2.windows.amd64.exe"
      }
    },
    "chktex": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.17",
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.xz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "bin/aarch64-linux/chktex",
              "size": 149632
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "tlpkg/tlpobj/chktex.aarch64-linux.tlpobj",
              "size": 210
            }
          ]
        },
        "checksum_source": "texlive.tlpdb containerchecksum (sha512)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "bin/aarch64-linux/chktex",
        "executable_sha256": "811a79f4af7ef07f2060a44af0e86a4ac53d6d968a884493ba9931f319eec0fd",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "GPL-2.0-or-later",
            "source": "https://www.nongnu.org/chktex/"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://tug.org/texlive/LICENSE.TL"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6"
        ],
        "os": "linux",
        "runtime_files": [
          {
            "format": "tar.xz",
            "member": "texmf-dist/chktex/chktexrc",
            "member_sha256": "9209ba7a5f816111ec0f74b7e7d7769a14b947783b504732235a49fc6280fdd4",
            "path": "texmf-dist/chktex/chktexrc",
            "sha256": "9a6fe0dd196c193c1ec091e3f2659433c93862c5937841ea5f002db847a7fadc",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/chktex.tar.xz"
          },
          {
            "content": "TEXMFMAIN = $SELFAUTOPARENT/texmf-dist\n",
            "path": "texmf-dist/web2c/texmf.cnf",
            "sha256": "19e870390e16542e9ee91ebfb0ae3ed3ca86554b6d5bcbd4a0cf725ab1e63fd1"
          }
        ],
        "sha256": "54baace4ffe1463ad1d19e23ed0e47c31322c11254ed24077d26bfc210ea7489",
        "size": 53868,
        "tool": "chktex",
        "upstream_version": "2025",
        "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/chktex.aarch64-linux.tar.xz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.14",
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.xz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "bin/x86_64-linux/chktex",
              "size": 146352
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "tlpkg/tlpobj/chktex.x86_64-linux.tlpobj",
              "size": 204
            }
          ]
        },
        "checksum_source": "texlive.tlpdb containerchecksum (sha512)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "bin/x86_64-linux/chktex",
        "executable_sha256": "8ad4e78e56d87e97c0abe36d3b8aada9cc7d0ad431ed2e238b17d07bae85061d",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "GPL-2.0-or-later",
            "source": "https://www.nongnu.org/chktex/"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://tug.org/texlive/LICENSE.TL"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6"
        ],
        "os": "linux",
        "runtime_files": [
          {
            "format": "tar.xz",
            "member": "texmf-dist/chktex/chktexrc",
            "member_sha256": "9209ba7a5f816111ec0f74b7e7d7769a14b947783b504732235a49fc6280fdd4",
            "path": "texmf-dist/chktex/chktexrc",
            "sha256": "9a6fe0dd196c193c1ec091e3f2659433c93862c5937841ea5f002db847a7fadc",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/chktex.tar.xz"
          },
          {
            "content": "TEXMFMAIN = $SELFAUTOPARENT/texmf-dist\n",
            "path": "texmf-dist/web2c/texmf.cnf",
            "sha256": "19e870390e16542e9ee91ebfb0ae3ed3ca86554b6d5bcbd4a0cf725ab1e63fd1"
          }
        ],
        "sha256": "aadcb846f9c3d6211971e41bc44ab051d4f84e8292725c686c0253c5cbf47e10",
        "size": 57832,
        "tool": "chktex",
        "upstream_version": "2025",
        "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/chktex.x86_64-linux.tar.xz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.xz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "bin/universal-darwin/chktex",
              "size": 357840
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "tlpkg/tlpobj/chktex.universal-darwin.tlpobj",
              "size": 228
            }
          ]
        },
        "checksum_source": "texlive.tlpdb containerchecksum (sha512)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "bin/universal-darwin/chktex",
        "executable_sha256": "41be8051aa63321a043604e8f5a83b4d3a94605f48c635ea83740e9b8266171f",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-2.0-or-later",
            "source": "https://www.nongnu.org/chktex/"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://tug.org/texlive/LICENSE.TL"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [
          {
            "format": "tar.xz",
            "member": "texmf-dist/chktex/chktexrc",
            "member_sha256": "9209ba7a5f816111ec0f74b7e7d7769a14b947783b504732235a49fc6280fdd4",
            "path": "texmf-dist/chktex/chktexrc",
            "sha256": "9a6fe0dd196c193c1ec091e3f2659433c93862c5937841ea5f002db847a7fadc",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/chktex.tar.xz"
          },
          {
            "content": "TEXMFMAIN = $SELFAUTOPARENT/texmf-dist\n",
            "path": "texmf-dist/web2c/texmf.cnf",
            "sha256": "19e870390e16542e9ee91ebfb0ae3ed3ca86554b6d5bcbd4a0cf725ab1e63fd1"
          }
        ],
        "sha256": "7e4befdae00ee4ed685b256e545afbacc868df214fe960a38bc112e808cfc067",
        "size": 109180,
        "tool": "chktex",
        "upstream_version": "2025",
        "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/chktex.universal-darwin.tar.xz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.xz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "bin/universal-darwin/chktex",
              "size": 357840
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "tlpkg/tlpobj/chktex.universal-darwin.tlpobj",
              "size": 228
            }
          ]
        },
        "checksum_source": "texlive.tlpdb containerchecksum (sha512)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "bin/universal-darwin/chktex",
        "executable_sha256": "41be8051aa63321a043604e8f5a83b4d3a94605f48c635ea83740e9b8266171f",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-2.0-or-later",
            "source": "https://www.nongnu.org/chktex/"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://tug.org/texlive/LICENSE.TL"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [
          {
            "format": "tar.xz",
            "member": "texmf-dist/chktex/chktexrc",
            "member_sha256": "9209ba7a5f816111ec0f74b7e7d7769a14b947783b504732235a49fc6280fdd4",
            "path": "texmf-dist/chktex/chktexrc",
            "sha256": "9a6fe0dd196c193c1ec091e3f2659433c93862c5937841ea5f002db847a7fadc",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/chktex.tar.xz"
          },
          {
            "content": "TEXMFMAIN = $SELFAUTOPARENT/texmf-dist\n",
            "path": "texmf-dist/web2c/texmf.cnf",
            "sha256": "19e870390e16542e9ee91ebfb0ae3ed3ca86554b6d5bcbd4a0cf725ab1e63fd1"
          }
        ],
        "sha256": "7e4befdae00ee4ed685b256e545afbacc868df214fe960a38bc112e808cfc067",
        "size": 109180,
        "tool": "chktex",
        "upstream_version": "2025",
        "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/chktex.universal-darwin.tar.xz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.xz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "bin/windows/chktex.exe",
              "size": 117760
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "bin/windows/deweb.exe",
              "size": 6144
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "tlpkg/tlpobj/chktex.windows.tlpobj",
              "size": 162
            }
          ]
        },
        "checksum_source": "texlive.tlpdb containerchecksum (sha512)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "bin/windows/chktex.exe",
        "executable_sha256": "850f52ceea7173619b5f77a09da371f8d1208376cc868c63da0392902af37a6b",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-2.0-or-later",
            "source": "https://www.nongnu.org/chktex/"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://tug.org/texlive/LICENSE.TL"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [
          {
            "format": "tar.xz",
            "member": "texmf-dist/chktex/chktexrc",
            "member_sha256": "9209ba7a5f816111ec0f74b7e7d7769a14b947783b504732235a49fc6280fdd4",
            "path": "texmf-dist/chktex/chktexrc",
            "sha256": "9a6fe0dd196c193c1ec091e3f2659433c93862c5937841ea5f002db847a7fadc",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/chktex.tar.xz"
          },
          {
            "content": "TEXMFMAIN = $SELFAUTOPARENT/texmf-dist\n",
            "path": "texmf-dist/web2c/texmf.cnf",
            "sha256": "19e870390e16542e9ee91ebfb0ae3ed3ca86554b6d5bcbd4a0cf725ab1e63fd1"
          },
          {
            "format": "tar.xz",
            "member": "bin/windows/kpathsealibw64.dll",
            "member_sha256": "9c96456836e718ea201edb05256c9e3a9d7172e0e7d7c8916eea3d3b5507d525",
            "path": "bin/windows/kpathsealibw64.dll",
            "sha256": "714d469a7fc514b6cfcc27f5421ba5d7737ae5cf051b39e1e043ed86b7978d98",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/kpathsea.windows.tar.xz"
          },
          {
            "format": "tar.xz",
            "member": "bin/windows/msvcr100.dll",
            "member_sha256": "1d1a1ae540ba132f998d60d3622f0297b6e86ae399332c3b47462d7c0f560a36",
            "path": "bin/windows/msvcr100.dll",
            "sha256": "714d469a7fc514b6cfcc27f5421ba5d7737ae5cf051b39e1e043ed86b7978d98",
            "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/kpathsea.windows.tar.xz"
          }
        ],
        "sha256": "438ec16455e2362dbb065b50f626d4ab3027231fe8ae16efd6dc369bb1e6848b",
        "size": 54296,
        "tool": "chktex",
        "upstream_version": "2025",
        "url": "https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2025/tlnet-final/archive/chktex.windows.tar.xz"
      }
    },
    "container_structure_test": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "container-structure-test-linux-arm64",
        "executable_sha256": "801826ed107222120eb6df8c143b7de752cfebbe3aebfeea576e7098486917c2",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/GoogleContainerTools/container-structure-test/blob/v1.22.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "801826ed107222120eb6df8c143b7de752cfebbe3aebfeea576e7098486917c2",
        "size": 16528316,
        "tool": "container_structure_test",
        "upstream_version": "1.22.1",
        "url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v1.22.1/container-structure-test-linux-arm64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "container-structure-test-linux-amd64",
        "executable_sha256": "fa35e89512a8978585f76cf41397956d2e3a30c62c2ad3fb857b1597074d14ca",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/GoogleContainerTools/container-structure-test/blob/v1.22.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "fa35e89512a8978585f76cf41397956d2e3a30c62c2ad3fb857b1597074d14ca",
        "size": 17189389,
        "tool": "container_structure_test",
        "upstream_version": "1.22.1",
        "url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v1.22.1/container-structure-test-linux-amd64"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "container-structure-test-darwin-arm64",
        "executable_sha256": "ba00172029ecec3afda7fd93a5eee7cdaef710196df7103689da3386eba56b0a",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/GoogleContainerTools/container-structure-test/blob/v1.22.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "ba00172029ecec3afda7fd93a5eee7cdaef710196df7103689da3386eba56b0a",
        "size": 16662482,
        "tool": "container_structure_test",
        "upstream_version": "1.22.1",
        "url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v1.22.1/container-structure-test-darwin-arm64"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "container-structure-test-darwin-amd64",
        "executable_sha256": "1ca7265ed9061785a39cda83d5a8104c769bbf432dab40a269596ea6f1a13c45",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/GoogleContainerTools/container-structure-test/blob/v1.22.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "1ca7265ed9061785a39cda83d5a8104c769bbf432dab40a269596ea6f1a13c45",
        "size": 17300160,
        "tool": "container_structure_test",
        "upstream_version": "1.22.1",
        "url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v1.22.1/container-structure-test-darwin-amd64"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "container-structure-test-windows-amd64.exe",
        "executable_sha256": "91d30f3cea928024663b04de9e66ef4d0fc17b2e5d00fdee268b1fe5daac1260",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/GoogleContainerTools/container-structure-test/blob/v1.22.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "91d30f3cea928024663b04de9e66ef4d0fc17b2e5d00fdee268b1fe5daac1260",
        "size": 17697792,
        "tool": "container_structure_test",
        "upstream_version": "1.22.1",
        "url": "https://github.com/GoogleContainerTools/container-structure-test/releases/download/v1.22.1/container-structure-test-windows-amd64.exe"
      }
    },
    "cue": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4234
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/ref/spec.md",
              "size": 101116
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/basics/README.md",
              "size": 176
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/kubernetes/README.md",
              "size": 138
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "cue",
              "size": 22544546
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "cue",
        "executable_sha256": "60aa52c46fc02226b9790698900ab578764227a1e7801da5630324b4b72e2df3",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/cue-lang/cue/blob/v0.17.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "0d729be30d52c952ca38fc9dcb692caa09d8463fa0b64df5781312779183fbcd",
        "size": 8769454,
        "tool": "cue",
        "upstream_version": "0.17.1",
        "url": "https://github.com/cue-lang/cue/releases/download/v0.17.1/cue_v0.17.1_linux_arm64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4234
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/ref/spec.md",
              "size": 101116
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/basics/README.md",
              "size": 176
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/kubernetes/README.md",
              "size": 138
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "cue",
              "size": 24473762
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "cue",
        "executable_sha256": "b1e73b13d87ed1812de7626108324600f478b9b862bc926f9a360ffd01d19297",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/cue-lang/cue/blob/v0.17.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "a39b0c97695069d95d276d99be0f5dbabb081d801bfdc9ba49b76efaf94e2369",
        "size": 9688418,
        "tool": "cue",
        "upstream_version": "0.17.1",
        "url": "https://github.com/cue-lang/cue/releases/download/v0.17.1/cue_v0.17.1_linux_amd64.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4234
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/ref/spec.md",
              "size": 101116
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/basics/README.md",
              "size": 176
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/kubernetes/README.md",
              "size": 138
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "cue",
              "size": 23320034
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "cue",
        "executable_sha256": "96fe60cbbe4dac69bae9199a2c4c69837559251dae3120609c0ecc666ec744c2",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/cue-lang/cue/blob/v0.17.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "64921403f012a97f89494c03605db2fbf7d9daa77dc2631819ac4406cb2e8074",
        "size": 9128908,
        "tool": "cue",
        "upstream_version": "0.17.1",
        "url": "https://github.com/cue-lang/cue/releases/download/v0.17.1/cue_v0.17.1_darwin_arm64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4234
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/ref/spec.md",
              "size": 101116
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/basics/README.md",
              "size": 176
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/kubernetes/README.md",
              "size": 138
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "cue",
              "size": 25089392
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "cue",
        "executable_sha256": "e01933de678814a84579c9a417b7d50e0792f43e33b5b05547a04eff726c3518",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/cue-lang/cue/blob/v0.17.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "80aa026c3f47400c7bfc228b3422fd56b7c6c5ea4d70686f8d8f01ced716d3de",
        "size": 9863967,
        "tool": "cue",
        "upstream_version": "0.17.1",
        "url": "https://github.com/cue-lang/cue/releases/download/v0.17.1/cue_v0.17.1_darwin_amd64.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4234
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/ref/spec.md",
              "size": 101116
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/basics/README.md",
              "size": 176
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/kubernetes/README.md",
              "size": 138
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "cue.exe",
              "size": 22881792
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "cue.exe",
        "executable_sha256": "3c8f78a928c6b6039194ea5c11b44bd587b804c8489526ee3c7150b330d09959",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/cue-lang/cue/blob/v0.17.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "db88b2c302be1829e653e20ea87e3f1adc10ae2052d58fe87d21d0ed97102e51",
        "size": 8850476,
        "tool": "cue",
        "upstream_version": "0.17.1",
        "url": "https://github.com/cue-lang/cue/releases/download/v0.17.1/cue_v0.17.1_windows_arm64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4234
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/ref/spec.md",
              "size": 101116
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/basics/README.md",
              "size": 176
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "doc/tutorial/kubernetes/README.md",
              "size": 138
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "cue.exe",
              "size": 25128448
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "cue.exe",
        "executable_sha256": "a2452301a1abeaec8b46d4ce13b5ad5875851d447bcaeda43c556418b9b57e08",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/cue-lang/cue/blob/v0.17.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "9f15378dc52b9a1bb6fa1755adc0410c9f17f330a621b784a5b31fdbc91c6d7a",
        "size": 9911896,
        "tool": "cue",
        "upstream_version": "0.17.1",
        "url": "https://github.com/cue-lang/cue/releases/download/v0.17.1/cue_v0.17.1_windows_amd64.zip"
      }
    },
    "fortitude": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__init__.py",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__main__.py",
              "size": 3069
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "fortitude_lint-0.10.1.data/scripts/fortitude",
              "size": 16865488
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/METADATA",
              "size": 11832
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/WHEEL",
              "size": 106
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/licenses/LICENSE",
              "size": 5633
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/sboms/fortitude.cyclonedx.json",
              "size": 274198
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/RECORD",
              "size": 716
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "fortitude_lint-0.10.1.data/scripts/fortitude",
        "executable_sha256": "01b7ec2b40173b301b133f1beb890ccc0f658c55c0be302a40b1f6e681c72270",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/PlasmaFAIR/fortitude/blob/v0.10.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "f61d7c5278636bf010d21bcda04d4e189b81efae99a647e067c248fcbf7e27e5",
        "size": 4919677,
        "tool": "fortitude",
        "upstream_version": "0.10.1",
        "url": "https://files.pythonhosted.org/packages/bc/c5/f3cbff834bf246a6eaaf8892135d0257473fca9d4e3fea8af13499041035/fortitude_lint-0.10.1-py3-none-musllinux_1_2_aarch64.whl"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__init__.py",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__main__.py",
              "size": 3069
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "fortitude_lint-0.10.1.data/scripts/fortitude",
              "size": 18734136
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/METADATA",
              "size": 11832
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/WHEEL",
              "size": 105
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/licenses/LICENSE",
              "size": 5633
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/sboms/fortitude.cyclonedx.json",
              "size": 274198
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/RECORD",
              "size": 716
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "fortitude_lint-0.10.1.data/scripts/fortitude",
        "executable_sha256": "144fa9bb65a40e35cf08e5ea13bfb8d04d0a2ebb7fcb5e127cbc452aed664790",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/PlasmaFAIR/fortitude/blob/v0.10.1/LICENSE"
          }
        ],
        "linkage": "static-pie",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "4db97041d44c146bf50927bb1c4375d24109370269bbf411724ef7b7c52b0dec",
        "size": 5300875,
        "tool": "fortitude",
        "upstream_version": "0.10.1",
        "url": "https://files.pythonhosted.org/packages/80/b1/527658ebd840377919ad063b233f9efe24cc86a8d319f6197ac82ac8109e/fortitude_lint-0.10.1-py3-none-musllinux_1_2_x86_64.whl"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__init__.py",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__main__.py",
              "size": 3069
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "fortitude_lint-0.10.1.data/scripts/fortitude",
              "size": 17159424
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/METADATA",
              "size": 11832
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/WHEEL",
              "size": 102
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/licenses/LICENSE",
              "size": 5633
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/sboms/fortitude.cyclonedx.json",
              "size": 274312
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/RECORD",
              "size": 716
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "fortitude_lint-0.10.1.data/scripts/fortitude",
        "executable_sha256": "7551ec0d6ffa916da5039f70a6e9250ec171bf8c1d2e6fb7b6e21fbb43427808",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/PlasmaFAIR/fortitude/blob/v0.10.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "52256a2782942f82dfb85a33b03b02dd573ac046ea5301a42dc7997c968b8c19",
        "size": 4829566,
        "tool": "fortitude",
        "upstream_version": "0.10.1",
        "url": "https://files.pythonhosted.org/packages/e1/a7/f1c29f0f6bfb8889c54d1037926616d4ede731c5def3ebce57f0a49efdd9/fortitude_lint-0.10.1-py3-none-macosx_11_0_arm64.whl"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__init__.py",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__main__.py",
              "size": 3069
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "fortitude_lint-0.10.1.data/scripts/fortitude",
              "size": 17461664
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/METADATA",
              "size": 11832
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/WHEEL",
              "size": 104
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/licenses/LICENSE",
              "size": 5633
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/sboms/fortitude.cyclonedx.json",
              "size": 274312
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/RECORD",
              "size": 716
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "fortitude_lint-0.10.1.data/scripts/fortitude",
        "executable_sha256": "0cea6baefedfba6ca1d909fce22b11aae32050f2d96bac8e8345335351e1ee77",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/PlasmaFAIR/fortitude/blob/v0.10.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "25066fb0d23b9b5122ff41e511baf65e8a2f3a09e48e50cfb23646b4b882198c",
        "size": 4972225,
        "tool": "fortitude",
        "upstream_version": "0.10.1",
        "url": "https://files.pythonhosted.org/packages/92/61/927c0fe812db8fa294d676938a51c106b6d468bcbe65889c35152ccbeedf/fortitude_lint-0.10.1-py3-none-macosx_10_12_x86_64.whl"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__init__.py",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__main__.py",
              "size": 3069
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "fortitude_lint-0.10.1.data/scripts/fortitude.exe",
              "size": 17671168
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/METADATA",
              "size": 11832
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/WHEEL",
              "size": 94
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/licenses/LICENSE",
              "size": 5633
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/sboms/fortitude.cyclonedx.json",
              "size": 274689
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/RECORD",
              "size": 719
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "fortitude_lint-0.10.1.data/scripts/fortitude.exe",
        "executable_sha256": "4f5902727c270734c081889410a391a82024c86bf252167b950cf3a5589ead99",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/PlasmaFAIR/fortitude/blob/v0.10.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "4d517678aec0965973e0c5df92f3a54f3a0216a7e2bb1efc38681b8995c829dc",
        "size": 5039113,
        "tool": "fortitude",
        "upstream_version": "0.10.1",
        "url": "https://files.pythonhosted.org/packages/95/bf/290dda560d5d8abf50f6af9f2a40df10aa6dfff21aae445c83da649e5323/fortitude_lint-0.10.1-py3-none-win_arm64.whl"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__init__.py",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude/__main__.py",
              "size": 3069
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "fortitude_lint-0.10.1.data/scripts/fortitude.exe",
              "size": 19280896
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/METADATA",
              "size": 11832
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/WHEEL",
              "size": 94
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/licenses/LICENSE",
              "size": 5633
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/sboms/fortitude.cyclonedx.json",
              "size": 274684
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "fortitude_lint-0.10.1.dist-info/RECORD",
              "size": 719
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "fortitude_lint-0.10.1.data/scripts/fortitude.exe",
        "executable_sha256": "feb9750722d1963c6ad29ac2cba85d74981a22ee246f7293d5f1276d60a6cd30",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/PlasmaFAIR/fortitude/blob/v0.10.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "da64bfc8f838ccb59aea38ccf714b56dbadcde94f01f0b8d859e57bc01c6e016",
        "size": 5356431,
        "tool": "fortitude",
        "upstream_version": "0.10.1",
        "url": "https://files.pythonhosted.org/packages/32/fb/13b5e4c3bea4367cf998238e7a49546d662e5ca725616b1f80acd63b9ad3/fortitude_lint-0.10.1-py3-none-win_amd64.whl"
      }
    },
    "gersemi": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.17",
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "gersemi-linux-arm",
        "executable_sha256": "6aafd13b0363359fb56f8c8a96b34c4f72aef21ff2a3859cb3156294e86decf1",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/BlankSpruce/gersemi/blob/0.29.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "ld-linux-aarch64.so.1",
          "libc.so.6",
          "libdl.so.2",
          "libpthread.so.0",
          "libz.so.1"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "6aafd13b0363359fb56f8c8a96b34c4f72aef21ff2a3859cb3156294e86decf1",
        "size": 24411368,
        "tool": "gersemi",
        "upstream_version": "0.29.2",
        "url": "https://github.com/BlankSpruce/gersemi/releases/download/0.29.2/gersemi-linux-arm"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.14",
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "gersemi-linux",
        "executable_sha256": "34ae3c8e32f65ca64361149c5e97dbb523f446b837588784b5e98e29a1c93af9",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/BlankSpruce/gersemi/blob/0.29.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libpthread.so.0",
          "libz.so.1"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "34ae3c8e32f65ca64361149c5e97dbb523f446b837588784b5e98e29a1c93af9",
        "size": 25449344,
        "tool": "gersemi",
        "upstream_version": "0.29.2",
        "url": "https://github.com/BlankSpruce/gersemi/releases/download/0.29.2/gersemi-linux"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "gersemi-macos-arm",
        "executable_sha256": "1ac64b46c06c5d57ac3c8691d6640043c6f2b113e3d3d19a9f7ba080e1163486",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/BlankSpruce/gersemi/blob/0.29.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "1ac64b46c06c5d57ac3c8691d6640043c6f2b113e3d3d19a9f7ba080e1163486",
        "size": 10037232,
        "tool": "gersemi",
        "upstream_version": "0.29.2",
        "url": "https://github.com/BlankSpruce/gersemi/releases/download/0.29.2/gersemi-macos-arm"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "gersemi-macos",
        "executable_sha256": "b65ecafcfadd3bdebd1cb7284d497a88ca564487415471b59ef54d801a5c9e7c",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/BlankSpruce/gersemi/blob/0.29.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "b65ecafcfadd3bdebd1cb7284d497a88ca564487415471b59ef54d801a5c9e7c",
        "size": 10848720,
        "tool": "gersemi",
        "upstream_version": "0.29.2",
        "url": "https://github.com/BlankSpruce/gersemi/releases/download/0.29.2/gersemi-macos"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "gersemi-windows-arm.exe",
        "executable_sha256": "cfdb88a7be5147b0538e56071a0af1195bf6e64ec861b0a8432cd2aebea1ce83",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/BlankSpruce/gersemi/blob/0.29.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "cfdb88a7be5147b0538e56071a0af1195bf6e64ec861b0a8432cd2aebea1ce83",
        "size": 10556128,
        "tool": "gersemi",
        "upstream_version": "0.29.2",
        "url": "https://github.com/BlankSpruce/gersemi/releases/download/0.29.2/gersemi-windows-arm.exe"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "gersemi-windows.exe",
        "executable_sha256": "ff2e6d6335110c71e4a16d4138c5bafdbf22cc3af7f4b2ece4c5d03f66ad021a",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/BlankSpruce/gersemi/blob/0.29.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "ff2e6d6335110c71e4a16d4138c5bafdbf22cc3af7f4b2ece4c5d03f66ad021a",
        "size": 10851633,
        "tool": "gersemi",
        "upstream_version": "0.29.2",
        "url": "https://github.com/BlankSpruce/gersemi/releases/download/0.29.2/gersemi-windows.exe"
      }
    },
    "gitleaks": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1069
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 29998
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "gitleaks",
              "size": 20775096
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "gitleaks",
        "executable_sha256": "00e91bbe655bd7c47753e8cfe61cb76ea1a5d7e7702fe161ee40102b46b3823b",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/gitleaks/gitleaks/blob/v8.30.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "e4a487ee7ccd7d3a7f7ec08657610aa3606637dab924210b3aee62570fb4b080",
        "size": 7601421,
        "tool": "gitleaks",
        "upstream_version": "8.30.1",
        "url": "https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_linux_arm64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1069
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 29998
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "gitleaks",
              "size": 21958840
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "gitleaks",
        "executable_sha256": "88f91962aa2f93ac6ab281d553b9e125f5197bbbce38f9f2437f7299c32e5509",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/gitleaks/gitleaks/blob/v8.30.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb",
        "size": 8230402,
        "tool": "gitleaks",
        "upstream_version": "8.30.1",
        "url": "https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_linux_x64.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1069
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 29998
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "gitleaks",
              "size": 21324882
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "gitleaks",
        "executable_sha256": "ba52fb1bfabbcde42f032afad3d6e0b19dff8ed105229a16e7caa338bbc0e84f",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/gitleaks/gitleaks/blob/v8.30.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5",
        "size": 7897593,
        "tool": "gitleaks",
        "upstream_version": "8.30.1",
        "url": "https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_darwin_arm64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1069
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 29998
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "gitleaks",
              "size": 22398576
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "gitleaks",
        "executable_sha256": "cee01fea7173f1b779dff188e1c26ecbcb4027d394acc573b23aaf0be260e291",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/gitleaks/gitleaks/blob/v8.30.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "dfe101a4db2255fc85120ac7f3d25e4342c3c20cf749f2c20a18081af1952709",
        "size": 8359235,
        "tool": "gitleaks",
        "upstream_version": "8.30.1",
        "url": "https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_darwin_x64.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1069
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 29998
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "gitleaks.exe",
              "size": 21111296
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "gitleaks.exe",
        "executable_sha256": "200df852fdecbedb19a33960657333cba5e231740bc8968972b507b50f93b194",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/gitleaks/gitleaks/blob/v8.30.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "b95f5e4f5c425cedca7ee203d9afd29597e692c4924a12ed42f970537c72cc0f",
        "size": 7701820,
        "tool": "gitleaks",
        "upstream_version": "8.30.1",
        "url": "https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_windows_arm64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1069
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 29998
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "gitleaks.exe",
              "size": 22575104
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "gitleaks.exe",
        "executable_sha256": "17157e2ee8b76fc8b1d8bee607a250e34b8a8023c8bc81822d4b5ee4d78fcb7c",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/gitleaks/gitleaks/blob/v8.30.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "d29144deff3a68aa93ced33dddf84b7fdc26070add4aa0f4513094c8332afc4e",
        "size": 8438883,
        "tool": "gitleaks",
        "upstream_version": "8.30.1",
        "url": "https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_windows_x64.zip"
      }
    },
    "hadolint": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "hadolint-linux-arm64",
        "executable_sha256": "f6198ef8090f404dbb771abfee086eb8c48ac177f30da7fd3510aca35b344b5d",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/hadolint/hadolint/blob/v2.15.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "f6198ef8090f404dbb771abfee086eb8c48ac177f30da7fd3510aca35b344b5d",
        "size": 60491096,
        "tool": "hadolint",
        "upstream_version": "2.15.1",
        "url": "https://github.com/hadolint/hadolint/releases/download/v2.15.1/hadolint-linux-arm64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "hadolint-linux-x86_64",
        "executable_sha256": "c7187db94eeeeca956519a6af171adc31453941a1e777961f6e680f697c8c507",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/hadolint/hadolint/blob/v2.15.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "c7187db94eeeeca956519a6af171adc31453941a1e777961f6e680f697c8c507",
        "size": 55661096,
        "tool": "hadolint",
        "upstream_version": "2.15.1",
        "url": "https://github.com/hadolint/hadolint/releases/download/v2.15.1/hadolint-linux-x86_64"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "hadolint-macos-arm64",
        "executable_sha256": "5c09f3213f8e40406abe048233d985eebef336d4a6a20021be47fadb6cf480a2",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/hadolint/hadolint/blob/v2.15.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "5c09f3213f8e40406abe048233d985eebef336d4a6a20021be47fadb6cf480a2",
        "size": 102616248,
        "tool": "hadolint",
        "upstream_version": "2.15.1",
        "url": "https://github.com/hadolint/hadolint/releases/download/v2.15.1/hadolint-macos-arm64"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "hadolint-macos-x86_64",
        "executable_sha256": "ffe9bb18b23d5ed1eae50237aecdbb523d016e96da0bd4e7aa432040acfc3fde",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/hadolint/hadolint/blob/v2.15.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "ffe9bb18b23d5ed1eae50237aecdbb523d016e96da0bd4e7aa432040acfc3fde",
        "size": 23407592,
        "tool": "hadolint",
        "upstream_version": "2.15.1",
        "url": "https://github.com/hadolint/hadolint/releases/download/v2.15.1/hadolint-macos-x86_64"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "hadolint-windows-x86_64.exe",
        "executable_sha256": "01d927294962b5387f9ead4f18679158452be4f17c765ad0bdffe5264b9c7b0a",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/hadolint/hadolint/blob/v2.15.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "01d927294962b5387f9ead4f18679158452be4f17c765ad0bdffe5264b9c7b0a",
        "size": 85316096,
        "tool": "hadolint",
        "upstream_version": "2.15.1",
        "url": "https://github.com/hadolint/hadolint/releases/download/v2.15.1/hadolint-windows-x86_64.exe"
      }
    },
    "helm": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "linux-arm64",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "linux-arm64/LICENSE",
              "size": 11373
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "linux-arm64/helm",
              "size": 61538464
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "linux-arm64/README.md",
              "size": 4410
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "linux-arm64/helm",
        "executable_sha256": "a75b5d2deddfc9219d80b2e56c224216843d8137ba4e005862072d2c51ba12bb",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/helm/helm/blob/v4.3.3/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "4df87b2eb63600185b960efb3eb16524e4cc50a0165555943639fae4ca462637",
        "size": 17923148,
        "tool": "helm",
        "upstream_version": "4.3.3",
        "url": "https://get.helm.sh/helm-v4.3.3-linux-arm64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "linux-amd64",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "linux-amd64/LICENSE",
              "size": 11373
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "linux-amd64/helm",
              "size": 66330784
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "linux-amd64/README.md",
              "size": 4410
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "linux-amd64/helm",
        "executable_sha256": "aa3a2a5e06dce2711845f61255956373a7360ab3ce4f961e164d15d4e5485d5a",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/helm/helm/blob/v4.3.3/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "6cdf79e68da335e67f615c89c9ff090ff4733dbfef5ee8fd5f93ffbdd7460656",
        "size": 20379432,
        "tool": "helm",
        "upstream_version": "4.3.3",
        "url": "https://get.helm.sh/helm-v4.3.3-linux-amd64.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "darwin-arm64",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "darwin-arm64/LICENSE",
              "size": 11373
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "darwin-arm64/helm",
              "size": 63399650
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "darwin-arm64/README.md",
              "size": 4410
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "darwin-arm64/helm",
        "executable_sha256": "d8bc86d729fd64376d03108d6af581beae2b77d579fa5d849b3043ac5f149405",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/helm/helm/blob/v4.3.3/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "f9159afca8952e25e7fd4f9b74b07cb402b11a6c38c5366f930cfd2ef27f5462",
        "size": 18822001,
        "tool": "helm",
        "upstream_version": "4.3.3",
        "url": "https://get.helm.sh/helm-v4.3.3-darwin-arm64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "darwin-amd64",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "darwin-amd64/LICENSE",
              "size": 11373
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "darwin-amd64/helm",
              "size": 67764064
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "darwin-amd64/README.md",
              "size": 4410
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "darwin-amd64/helm",
        "executable_sha256": "1528dd1377a5302f20d7c300dce1124887ef0a4986e53f263191211c25f0cbe4",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/helm/helm/blob/v4.3.3/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "5507653dc84c6df03802241446486777b421737ea15cf16f5bc59db8b31244fe",
        "size": 20783320,
        "tool": "helm",
        "upstream_version": "4.3.3",
        "url": "https://get.helm.sh/helm-v4.3.3-darwin-amd64.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "windows-arm64/",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "windows-arm64/helm.exe",
              "size": 62174720
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "windows-arm64/LICENSE",
              "size": 11373
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "windows-arm64/README.md",
              "size": 4410
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "windows-arm64/helm.exe",
        "executable_sha256": "3a4e2745fffb1dc1f43ce9c0904db42942a81745e6b772e7f4186b0665643b8d",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/helm/helm/blob/v4.3.3/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "1ceedde39647d3ea2a06d1d2af3ef0e9133834400948339243c0032fb6b0a074",
        "size": 18091906,
        "tool": "helm",
        "upstream_version": "4.3.3",
        "url": "https://get.helm.sh/helm-v4.3.3-windows-arm64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "windows-amd64/",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "windows-amd64/helm.exe",
              "size": 67892224
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "windows-amd64/LICENSE",
              "size": 11373
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "windows-amd64/README.md",
              "size": 4410
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "windows-amd64/helm.exe",
        "executable_sha256": "940579ceb8363bcd3baac5514f30a708ee3abe3fb0d3d7ce66894d50dac58043",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/helm/helm/blob/v4.3.3/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "ba71dfd72058f833fdbda342c8679afe934e5685b453c8adb5eea32ed56b8d18",
        "size": 20873210,
        "tool": "helm",
        "upstream_version": "4.3.3",
        "url": "https://get.helm.sh/helm-v4.3.3-windows-amd64.zip"
      }
    },
    "hlint": {
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.29",
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "hlint-3.10",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "hlint-3.10/hlint",
              "size": 89988832
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/CHANGES.txt",
              "size": 55728
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "hlint-3.10/data",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/data/hlint.ghci",
              "size": 1316
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/data/hlint.1",
              "size": 1300
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/data/hlint.yaml",
              "size": 92148
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/data/report_template.html",
              "size": 4154
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/data/HLint_QuickCheck.hs",
              "size": 4764
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/data/hs-lint.el",
              "size": 3987
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/data/Test.hs",
              "size": 3048
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/data/default.yaml",
              "size": 2077
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/data/HLint_TypeCheck.hs",
              "size": 313
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "hlint-3.10/README.md",
              "size": 35795
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "hlint-3.10/hlint",
        "executable_sha256": "fcc3f483a2b00311232bbc73020f27c6820fdd6563ab8a8663e1c9cea6781021",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/ndmitchell/hlint/blob/v3.10/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgmp.so.10",
          "libm.so.6",
          "libpthread.so.0",
          "librt.so.1",
          "libutil.so.1"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "ccabc8802a58154699a3583b8dddc5ea2e6d65753a62c45c0e80088ebb16b42b",
        "size": 14750976,
        "tool": "hlint",
        "upstream_version": "3.10",
        "url": "https://github.com/ndmitchell/hlint/releases/download/v3.10/hlint-3.10-x86_64-linux.tar.gz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/CHANGES.txt",
              "size": 55728
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/data/",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/data/default.yaml",
              "size": 2077
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/data/hlint.1",
              "size": 1300
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/data/hlint.ghci",
              "size": 1316
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/data/hlint.yaml",
              "size": 92148
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/data/HLint_QuickCheck.hs",
              "size": 4764
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/data/HLint_TypeCheck.hs",
              "size": 313
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/data/hs-lint.el",
              "size": 3987
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/data/report_template.html",
              "size": 4154
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/data/Test.hs",
              "size": 3048
            },
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "hlint-3.10/hlint.exe",
              "size": 111705088
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "hlint-3.10/README.md",
              "size": 35795
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "hlint-3.10/hlint.exe",
        "executable_sha256": "a36d6a8347b32bac69378790a5f09273d94c485bf5d8ff636f5a0ad95eb87856",
        "interpreter": null,
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/ndmitchell/hlint/blob/v3.10/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "9dc50b66771920464910472c5ae2b8eb83d33d4eadebe6d99bf512452ca22a20",
        "size": 19908027,
        "tool": "hlint",
        "upstream_version": "3.10",
        "url": "https://github.com/ndmitchell/hlint/releases/download/v3.10/hlint-3.10-x86_64-windows.zip"
      }
    },
    "jsonnet_lint": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet",
              "size": 5898424
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt",
              "size": 3801272
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint",
              "size": 3932344
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps",
              "size": 3604664
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "jsonnet-lint",
        "executable_sha256": "e49bfced776c2f0bf73ca224e717fc33a5e519e0c8b5d57b9d735f34d1701fa8",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "3016b049254cb92548ba99304b6f44ec3795e6173f908e3ce3c5add57243fe20",
        "size": 6151063,
        "tool": "jsonnet_lint",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_linux_arm64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet",
              "size": 6123704
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt",
              "size": 4030648
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint",
              "size": 4178104
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps",
              "size": 3780792
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "jsonnet-lint",
        "executable_sha256": "cff41a41c7c51fe4f80356aa0b0a6023f3d6ec6aa074e28f7f266d6c2ff24c85",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "e87a93ea44e34da92c15636205c7f2240bf3ac92d00ccb855dbb4e7e03ea6941",
        "size": 6708178,
        "tool": "jsonnet_lint",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_linux_amd64.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt",
              "size": 3851538
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet",
              "size": 6383922
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint",
              "size": 3981410
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps",
              "size": 3598466
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "jsonnet-lint",
        "executable_sha256": "03b3276a0aa2a52209527aa9f42f03b739fbe33561c7179ad3cad2e4aef938d4",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "112534191b6e27f2ae01bb80c6ab82950fb7bf5772e2e81c5472f59a069700f5",
        "size": 6489241,
        "tool": "jsonnet_lint",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_darwin_arm64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet",
              "size": 6604608
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt",
              "size": 4112352
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint",
              "size": 4261680
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps",
              "size": 3840736
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "jsonnet-lint",
        "executable_sha256": "efccf06c464a6fb87920ddd4dcb5be3ea5ad704b5bfa75a0421e6afb9804c50e",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "2ada40ece13e8b4e1f37c06315783110c84b496963b0b8b90809daf69df7dfc9",
        "size": 6931916,
        "tool": "jsonnet_lint",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_darwin_amd64.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet.exe",
              "size": 6368256
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt.exe",
              "size": 4086272
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint.exe",
              "size": 4213760
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps.exe",
              "size": 3848704
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "jsonnet-lint.exe",
        "executable_sha256": "998d055410221fc70ad915fb68f79c3578136456d3dc50c012c76ceddbfbc437",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "663d4b9258e201ce9471a02e329167027e68bf4063192a937d83d8b6bac8b044",
        "size": 6559303,
        "tool": "jsonnet_lint",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_windows_arm64.tar.gz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet.exe",
              "size": 6696960
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt.exe",
              "size": 4427776
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint.exe",
              "size": 4577280
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps.exe",
              "size": 4171264
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "jsonnet-lint.exe",
        "executable_sha256": "823fb2438205ffce1c35ea4bffb65fcd6cc4b667261afa13e8f378c665fdf423",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "277b83ddbe836a627dcde0655720aa42b02277fdf3a9cdaebeef2a53e98599b1",
        "size": 7255534,
        "tool": "jsonnet_lint",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_windows_amd64.tar.gz"
      }
    },
    "jsonnetfmt": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet",
              "size": 5898424
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt",
              "size": 3801272
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint",
              "size": 3932344
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps",
              "size": 3604664
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "jsonnetfmt",
        "executable_sha256": "ae7ac5b125e54e21542bcb54836da7f5c869cbb2247777cce4da98c990c377ab",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "3016b049254cb92548ba99304b6f44ec3795e6173f908e3ce3c5add57243fe20",
        "size": 6151063,
        "tool": "jsonnetfmt",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_linux_arm64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet",
              "size": 6123704
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt",
              "size": 4030648
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint",
              "size": 4178104
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps",
              "size": 3780792
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "jsonnetfmt",
        "executable_sha256": "a4e08e923ae45ae7f6314f7e64b6bee24dd31135e5c83e80c488cc87ba9d8aef",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "e87a93ea44e34da92c15636205c7f2240bf3ac92d00ccb855dbb4e7e03ea6941",
        "size": 6708178,
        "tool": "jsonnetfmt",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_linux_amd64.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt",
              "size": 3851538
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet",
              "size": 6383922
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint",
              "size": 3981410
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps",
              "size": 3598466
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "jsonnetfmt",
        "executable_sha256": "1315b9d8fbd1bacfd337d2cccb904a8a50b21f1d05d7ed5f2d124093604f3db8",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "112534191b6e27f2ae01bb80c6ab82950fb7bf5772e2e81c5472f59a069700f5",
        "size": 6489241,
        "tool": "jsonnetfmt",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_darwin_arm64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet",
              "size": 6604608
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt",
              "size": 4112352
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint",
              "size": 4261680
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps",
              "size": 3840736
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "jsonnetfmt",
        "executable_sha256": "7ffc4adef584352a43fd1b7b96cfa9eedcb120b4ed67fb92f2fb4780f3343831",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "2ada40ece13e8b4e1f37c06315783110c84b496963b0b8b90809daf69df7dfc9",
        "size": 6931916,
        "tool": "jsonnetfmt",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_darwin_amd64.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet.exe",
              "size": 6368256
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt.exe",
              "size": 4086272
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint.exe",
              "size": 4213760
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps.exe",
              "size": 3848704
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "jsonnetfmt.exe",
        "executable_sha256": "2aa9ee71de55e24271972fde97051e4327d0c861b80ebb91788d9c93e37f95e8",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "663d4b9258e201ce9471a02e329167027e68bf4063192a937d83d8b6bac8b044",
        "size": 6559303,
        "tool": "jsonnetfmt",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_windows_arm64.tar.gz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11358
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 7699
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet.exe",
              "size": 6696960
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnetfmt.exe",
              "size": 4427776
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-lint.exe",
              "size": 4577280
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "jsonnet-deps.exe",
              "size": 4171264
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "jsonnetfmt.exe",
        "executable_sha256": "16f5862cdf64ef3cd04a6e9332305d0c1480878173dbf402409108e5189d1db7",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/go-jsonnet/blob/v0.22.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "277b83ddbe836a627dcde0655720aa42b02277fdf3a9cdaebeef2a53e98599b1",
        "size": 7255534,
        "tool": "jsonnetfmt",
        "upstream_version": "0.22.0",
        "url": "https://github.com/google/go-jsonnet/releases/download/v0.22.0/go-jsonnet_0.22.0_windows_amd64.tar.gz"
      }
    },
    "keep_sorted": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "keep-sorted_linux_arm64",
        "executable_sha256": "fcb5543fcacaef8edd092f34182f137838e042125812ef0a22035e10f6698577",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/keep-sorted/blob/v0.10.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "fcb5543fcacaef8edd092f34182f137838e042125812ef0a22035e10f6698577",
        "size": 4722355,
        "tool": "keep_sorted",
        "upstream_version": "0.10.0",
        "url": "https://github.com/google/keep-sorted/releases/download/v0.10.0/keep-sorted_linux_arm64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "keep-sorted_linux_amd64",
        "executable_sha256": "079710c01619cc3dc11c9ddce18ac8db8d86701e7d12f9c5b62b8c4c4a664cca",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/keep-sorted/blob/v0.10.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "079710c01619cc3dc11c9ddce18ac8db8d86701e7d12f9c5b62b8c4c4a664cca",
        "size": 4853730,
        "tool": "keep_sorted",
        "upstream_version": "0.10.0",
        "url": "https://github.com/google/keep-sorted/releases/download/v0.10.0/keep-sorted_linux_amd64"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "keep-sorted_darwin_arm64",
        "executable_sha256": "713c2ea4a36304a185fde532db6d1f9303e4207bff1c641cf2a23e4a29479f2b",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/keep-sorted/blob/v0.10.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "713c2ea4a36304a185fde532db6d1f9303e4207bff1c641cf2a23e4a29479f2b",
        "size": 4676338,
        "tool": "keep_sorted",
        "upstream_version": "0.10.0",
        "url": "https://github.com/google/keep-sorted/releases/download/v0.10.0/keep-sorted_darwin_arm64"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "keep-sorted_darwin_amd64",
        "executable_sha256": "1525efdae5bf90781367da4143c2f41a9b0add3b8ebc84de42ff7f9d574c7680",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/keep-sorted/blob/v0.10.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "1525efdae5bf90781367da4143c2f41a9b0add3b8ebc84de42ff7f9d574c7680",
        "size": 4816592,
        "tool": "keep_sorted",
        "upstream_version": "0.10.0",
        "url": "https://github.com/google/keep-sorted/releases/download/v0.10.0/keep-sorted_darwin_amd64"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "keep-sorted_windows_amd64.exe",
        "executable_sha256": "adbbea4b3eac632fc5da1053b31377f74516a43fb3b00c325dbe37f3fc311e45",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/keep-sorted/blob/v0.10.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "adbbea4b3eac632fc5da1053b31377f74516a43fb3b00c325dbe37f3fc311e45",
        "size": 4957696,
        "tool": "keep_sorted",
        "upstream_version": "0.10.0",
        "url": "https://github.com/google/keep-sorted/releases/download/v0.10.0/keep-sorted_windows_amd64.exe"
      }
    },
    "kubeconform": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11346
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "kubeconform",
              "size": 12953083
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "kubeconform",
        "executable_sha256": "7e77b104b3ae696389f91971c60fd58c72f1f3dc218f139df67a1b070959c012",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/yannh/kubeconform/blob/v0.8.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "1f53fc8e81258197a35e8603054162a5af1de8c5af13746c71ab680d9534ed87",
        "size": 6901136,
        "tool": "kubeconform",
        "upstream_version": "0.8.0",
        "url": "https://github.com/yannh/kubeconform/releases/download/v0.8.0/kubeconform-linux-arm64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11346
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "kubeconform",
              "size": 13944911
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "kubeconform",
        "executable_sha256": "457722b36e98d7bdbc91525e594951ef5d7ea3a29da2d13b9b28a2fb8a5097b7",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/yannh/kubeconform/blob/v0.8.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "9bc2bffbf71f261128533edaf912153948b7ff238f9a531ae6d34466ec287883",
        "size": 7534236,
        "tool": "kubeconform",
        "upstream_version": "0.8.0",
        "url": "https://github.com/yannh/kubeconform/releases/download/v0.8.0/kubeconform-linux-amd64.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11346
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "kubeconform",
              "size": 13356018
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "kubeconform",
        "executable_sha256": "858ceb584915c256262090195eda2579299149050c5c6a9788d0985076832313",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/yannh/kubeconform/blob/v0.8.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "f84f4dfbebf4a6b0b230385fa065a39ea35e02608c2b50d025dcf64775a69d67",
        "size": 7276844,
        "tool": "kubeconform",
        "upstream_version": "0.8.0",
        "url": "https://github.com/yannh/kubeconform/releases/download/v0.8.0/kubeconform-darwin-arm64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11346
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "kubeconform",
              "size": 14225136
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "kubeconform",
        "executable_sha256": "2138fc51a0b15efe827f49c1ded8eb63da049d59864ae74a9384715f9ab6f94d",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/yannh/kubeconform/blob/v0.8.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "71dbc87ac9f24099a62b93570e65aa06312ba6ac8aea63b7f86e9d999edf5a92",
        "size": 7762426,
        "tool": "kubeconform",
        "upstream_version": "0.8.0",
        "url": "https://github.com/yannh/kubeconform/releases/download/v0.8.0/kubeconform-darwin-amd64.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11346
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "kubeconform.exe",
              "size": 12994560
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "kubeconform.exe",
        "executable_sha256": "604f33351f2f476f4311ed9a4ac274ab9fa4d0087ee1158c1440337e489b8b4e",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/yannh/kubeconform/blob/v0.8.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "4f3c9889f5f3a1e4aba84f9212f599ad3164d1fb32175fba3a53b505b0fffd0f",
        "size": 6931379,
        "tool": "kubeconform",
        "upstream_version": "0.8.0",
        "url": "https://github.com/yannh/kubeconform/releases/download/v0.8.0/kubeconform-windows-arm64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11346
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "kubeconform.exe",
              "size": 14132224
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "kubeconform.exe",
        "executable_sha256": "642bf8ea0d614a8c75d2bd012eb6042a90589ff846c69f04863afa446b30f2c1",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/yannh/kubeconform/blob/v0.8.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "e3f56102bcf4f50b034a567e2482a1c5330799983ddd655952310211aef73d93",
        "size": 7615744,
        "tool": "kubeconform",
        "upstream_version": "0.8.0",
        "url": "https://github.com/yannh/kubeconform/releases/download/v0.8.0/kubeconform-windows-amd64.zip"
      }
    },
    "latexindent": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.34",
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "latexindent-linux-arm64",
        "executable_sha256": "d95dab15896d7088ec59c76b8f9595c4e8f8d53190a7587402b114748a2ca110",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "GPL-3.0-only",
            "source": "https://github.com/cmhughes/latexindent.pl/blob/V4.0.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "ld-linux-aarch64.so.1",
          "libc.so.6"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "d95dab15896d7088ec59c76b8f9595c4e8f8d53190a7587402b114748a2ca110",
        "size": 7937467,
        "tool": "latexindent",
        "upstream_version": "4.0.3",
        "url": "https://github.com/cmhughes/latexindent.pl/releases/download/V4.0.3/latexindent-linux-arm64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.34",
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "latexindent-linux",
        "executable_sha256": "6a9a16edcf1242430015316b78498852eba4b700b728f646fc58d654cdd1edbe",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "GPL-3.0-only",
            "source": "https://github.com/cmhughes/latexindent.pl/blob/V4.0.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "6a9a16edcf1242430015316b78498852eba4b700b728f646fc58d654cdd1edbe",
        "size": 8104042,
        "tool": "latexindent",
        "upstream_version": "4.0.3",
        "url": "https://github.com/cmhughes/latexindent.pl/releases/download/V4.0.3/latexindent-linux"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "latexindent-macos",
        "executable_sha256": "8b4c2b3b1fe7986fd294f6caf6e3c95f8090d2ad10d4f31a3af4f7c27e3521a9",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0-only",
            "source": "https://github.com/cmhughes/latexindent.pl/blob/V4.0.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "8b4c2b3b1fe7986fd294f6caf6e3c95f8090d2ad10d4f31a3af4f7c27e3521a9",
        "size": 7842281,
        "tool": "latexindent",
        "upstream_version": "4.0.3",
        "url": "https://github.com/cmhughes/latexindent.pl/releases/download/V4.0.3/latexindent-macos"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "latexindent.exe",
        "executable_sha256": "6e6d60bb8df66b57fff0db954fcafdb911a88485c79ec19086f80622496dee9b",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0-only",
            "source": "https://github.com/cmhughes/latexindent.pl/blob/V4.0.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "6e6d60bb8df66b57fff0db954fcafdb911a88485c79ec19086f80622496dee9b",
        "size": 11364075,
        "tool": "latexindent",
        "upstream_version": "4.0.3",
        "url": "https://github.com/cmhughes/latexindent.pl/releases/download/V4.0.3/latexindent.exe"
      }
    },
    "lychee": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-aarch64-unknown-linux-musl",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-unknown-linux-musl/README.md",
              "size": 38684
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-aarch64-unknown-linux-musl/docs",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-unknown-linux-musl/docs/lychee.1",
              "size": 20322
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-unknown-linux-musl/docs/TROUBLESHOOTING.md",
              "size": 3151
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-unknown-linux-musl/docs/PRE_COMMIT.md",
              "size": 1913
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-aarch64-unknown-linux-musl/complete",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-unknown-linux-musl/complete/_lychee.ps1",
              "size": 16373
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-unknown-linux-musl/complete/lychee.elv",
              "size": 9414
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-unknown-linux-musl/complete/lychee.fish",
              "size": 8555
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-unknown-linux-musl/complete/lychee.bash",
              "size": 13253
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-unknown-linux-musl/complete/_lychee",
              "size": 10658
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "lychee-aarch64-unknown-linux-musl/lychee",
              "size": 16053928
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "lychee-aarch64-unknown-linux-musl/lychee",
        "executable_sha256": "29bc0ac5c5ac3cfe9c312a5783a94f8fca33118d1a7bb687323eab0b52735f79",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v0.24.2/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v0.24.2/LICENSE-MIT"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "5d0b0e3aeab240f41920c633a6eaf97599be6eedda034b36e858ede7dba5e535",
        "size": 6962068,
        "tool": "lychee",
        "upstream_version": "0.24.2",
        "url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v0.24.2/lychee-aarch64-unknown-linux-musl.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-x86_64-unknown-linux-musl",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-unknown-linux-musl/README.md",
              "size": 38684
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-x86_64-unknown-linux-musl/docs",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-unknown-linux-musl/docs/lychee.1",
              "size": 20322
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-unknown-linux-musl/docs/TROUBLESHOOTING.md",
              "size": 3151
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-unknown-linux-musl/docs/PRE_COMMIT.md",
              "size": 1913
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-x86_64-unknown-linux-musl/complete",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-unknown-linux-musl/complete/_lychee.ps1",
              "size": 16373
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-unknown-linux-musl/complete/lychee.elv",
              "size": 9414
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-unknown-linux-musl/complete/lychee.fish",
              "size": 8555
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-unknown-linux-musl/complete/lychee.bash",
              "size": 13253
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-unknown-linux-musl/complete/_lychee",
              "size": 10658
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "lychee-x86_64-unknown-linux-musl/lychee",
              "size": 19732664
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "lychee-x86_64-unknown-linux-musl/lychee",
        "executable_sha256": "5c44b077feb43359fb7ad0fd60452e33e1ed8a7bfdbfe6fdad029a020252943b",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v0.24.2/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v0.24.2/LICENSE-MIT"
          }
        ],
        "linkage": "static-pie",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "73657a111819a30c47c08352896796f23d64e4eb2b3ed39b6d32149241566fc5",
        "size": 7705781,
        "tool": "lychee",
        "upstream_version": "0.24.2",
        "url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v0.24.2/lychee-x86_64-unknown-linux-musl.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-aarch64-apple-darwin",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-aarch64-apple-darwin/complete",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-aarch64-apple-darwin/docs",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "lychee-aarch64-apple-darwin/lychee",
              "size": 16611832
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-apple-darwin/README.md",
              "size": 38684
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-apple-darwin/docs/TROUBLESHOOTING.md",
              "size": 3151
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-apple-darwin/docs/PRE_COMMIT.md",
              "size": 1913
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-apple-darwin/docs/lychee.1",
              "size": 20322
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-apple-darwin/complete/_lychee.ps1",
              "size": 16373
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-apple-darwin/complete/lychee.bash",
              "size": 13253
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-apple-darwin/complete/lychee.elv",
              "size": 9414
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-apple-darwin/complete/_lychee",
              "size": 10658
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-aarch64-apple-darwin/complete/lychee.fish",
              "size": 8555
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "lychee-aarch64-apple-darwin/lychee",
        "executable_sha256": "af111b5890746a863e60b4929720ab383337843ed15b701515871aa6e8817c2b",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v0.24.2/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v0.24.2/LICENSE-MIT"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "c9d3740ea2d891854d37116c9fba840f37b6e7c89d330e7db84ac333631c4977",
        "size": 6992530,
        "tool": "lychee",
        "upstream_version": "0.24.2",
        "url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v0.24.2/lychee-aarch64-apple-darwin.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-x86_64-apple-darwin",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-x86_64-apple-darwin/complete",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "lychee-x86_64-apple-darwin/docs",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "lychee-x86_64-apple-darwin/lychee",
              "size": 17933056
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-apple-darwin/README.md",
              "size": 38684
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-apple-darwin/docs/TROUBLESHOOTING.md",
              "size": 3151
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-apple-darwin/docs/PRE_COMMIT.md",
              "size": 1913
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-apple-darwin/docs/lychee.1",
              "size": 20322
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-apple-darwin/complete/_lychee.ps1",
              "size": 16373
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-apple-darwin/complete/lychee.bash",
              "size": 13253
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-apple-darwin/complete/lychee.elv",
              "size": 9414
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-apple-darwin/complete/_lychee",
              "size": 10658
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "lychee-x86_64-apple-darwin/complete/lychee.fish",
              "size": 8555
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "lychee-x86_64-apple-darwin/lychee",
        "executable_sha256": "db236f940ad0dbe02b8c3e12ac0f7b7dcae15be02bb5fb1868def5026b5e01e7",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v0.24.2/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v0.24.2/LICENSE-MIT"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "887503a9cff667d322b8d0892b40bf49976eb9507af8483220a3706cdad55978",
        "size": 7338545,
        "tool": "lychee",
        "upstream_version": "0.24.2",
        "url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v0.24.2/lychee-x86_64-apple-darwin.tar.gz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/complete/",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/complete/lychee.bash",
              "size": 13253
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/complete/lychee.elv",
              "size": 9414
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/complete/lychee.fish",
              "size": 8555
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/complete/_lychee",
              "size": 10658
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/complete/_lychee.ps1",
              "size": 16373
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/docs/",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/docs/lychee.1",
              "size": 20322
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/docs/PRE_COMMIT.md",
              "size": 1990
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/docs/TROUBLESHOOTING.md",
              "size": 3226
            },
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/lychee.exe",
              "size": 18827776
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "lychee-x86_64-pc-windows-msvc/README.md",
              "size": 39591
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "lychee-x86_64-pc-windows-msvc/lychee.exe",
        "executable_sha256": "2d15a3f78ac680103720b0c59667dc6f1da7de35f7e9c95171bdf4b76fb6829b",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v0.24.2/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/lycheeverse/lychee/blob/lychee-v0.24.2/LICENSE-MIT"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "32975d1493ee1a975d6bb41e4fb56fe419cb442ded628bb772ba2e614acfacad",
        "size": 6868524,
        "tool": "lychee",
        "upstream_version": "0.24.2",
        "url": "https://github.com/lycheeverse/lychee/releases/download/lychee-v0.24.2/lychee-x86_64-pc-windows-msvc.zip"
      }
    },
    "mdbook": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "mdbook",
              "size": 12078560
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "mdbook",
        "executable_sha256": "c3526481bf31515c75019ddeb2ac49bec1ed24b53f1b4d7c169e140f5d770c92",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/rust-lang/mdBook/blob/v0.5.4/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "753e5c5c363ee8a56972344dcf91466f005a51db84a7aeffe427ae3ef83d6d44",
        "size": 4758117,
        "tool": "mdbook",
        "upstream_version": "0.5.4",
        "url": "https://github.com/rust-lang/mdBook/releases/download/v0.5.4/mdbook-v0.5.4-aarch64-unknown-linux-musl.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.34",
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "mdbook",
              "size": 12665904
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "mdbook",
        "executable_sha256": "dc9020903f60cf632c0cc01bf8c12b57237649c2ab64c7a85a60e12103e356ce",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/rust-lang/mdBook/blob/v0.5.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libgcc_s.so.1",
          "libm.so.6"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "3f28de05dafca9d0f2eab99c662116b0e37b89b1d96a08f8f430b9eeae958cd7",
        "size": 4822940,
        "tool": "mdbook",
        "upstream_version": "0.5.4",
        "url": "https://github.com/rust-lang/mdBook/releases/download/v0.5.4/mdbook-v0.5.4-x86_64-unknown-linux-gnu.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "mdbook",
              "size": 10853008
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "mdbook",
        "executable_sha256": "49f163c7a5a9d0a4fc9cacf34bd0b96b11801458effddb1b7e951377af909d8e",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/rust-lang/mdBook/blob/v0.5.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "03e8a6d8b13a2971e0b3280affd03b388373c1485e26f73407c3a76b0b1838df",
        "size": 4420902,
        "tool": "mdbook",
        "upstream_version": "0.5.4",
        "url": "https://github.com/rust-lang/mdBook/releases/download/v0.5.4/mdbook-v0.5.4-aarch64-apple-darwin.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "mdbook",
              "size": 11361768
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "mdbook",
        "executable_sha256": "6cc7ce68fa024898a93bbf038785759f1f0eb11d1cf48b00985d9c9fdc273103",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/rust-lang/mdBook/blob/v0.5.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "a47d7bf0d5d670cff9ee6cce95537cbeb62dc10704d9e7131ffbd13e2b59a5de",
        "size": 4609728,
        "tool": "mdbook",
        "upstream_version": "0.5.4",
        "url": "https://github.com/rust-lang/mdBook/releases/download/v0.5.4/mdbook-v0.5.4-x86_64-apple-darwin.tar.gz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "mdbook.exe",
              "size": 11880960
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "mdbook.exe",
        "executable_sha256": "ffa917c9b6b608aa8b6189dcb38a548ff2615832113ad6c6e26f6ef9c8d77a44",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/rust-lang/mdBook/blob/v0.5.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "8a6b2421aa522de06d746871d2b8fff9c8d71773467e310a4516d2566e7f2de4",
        "size": 4407719,
        "tool": "mdbook",
        "upstream_version": "0.5.4",
        "url": "https://github.com/rust-lang/mdBook/releases/download/v0.5.4/mdbook-v0.5.4-x86_64-pc-windows-msvc.zip"
      }
    },
    "nixfmt": {
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "nixfmt",
        "executable_sha256": "aa029247ab89c897e2f3948463967553f902f86e86e3402fa28cb29c4a44f745",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/NixOS/nixfmt/blob/v1.5.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "aa029247ab89c897e2f3948463967553f902f86e86e3402fa28cb29c4a44f745",
        "size": 4503184,
        "tool": "nixfmt",
        "upstream_version": "1.5.0",
        "url": "https://github.com/NixOS/nixfmt/releases/download/v1.5.0/nixfmt"
      }
    },
    "opa": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "opa_linux_arm64_static",
        "executable_sha256": "74ebcc877967025eefbf609436ae620470ddb6a504547d577b717c5610fc85c5",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/open-policy-agent/opa/blob/v1.23.3/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "74ebcc877967025eefbf609436ae620470ddb6a504547d577b717c5610fc85c5",
        "size": 61021073,
        "tool": "opa",
        "upstream_version": "1.23.3",
        "url": "https://github.com/open-policy-agent/opa/releases/download/v1.23.3/opa_linux_arm64_static"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "opa_linux_amd64_static",
        "executable_sha256": "eb9f15fa31dcef64b0becae753dbd3e27ec6fe7641748614d4ea7903af50bd1c",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/open-policy-agent/opa/blob/v1.23.3/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "eb9f15fa31dcef64b0becae753dbd3e27ec6fe7641748614d4ea7903af50bd1c",
        "size": 64895610,
        "tool": "opa",
        "upstream_version": "1.23.3",
        "url": "https://github.com/open-policy-agent/opa/releases/download/v1.23.3/opa_linux_amd64_static"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "opa_darwin_arm64_static",
        "executable_sha256": "25bb390076004088c21f5f8ecf99ff75f3d7510a208217301d8d009bc7d384f1",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/open-policy-agent/opa/blob/v1.23.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "25bb390076004088c21f5f8ecf99ff75f3d7510a208217301d8d009bc7d384f1",
        "size": 63105906,
        "tool": "opa",
        "upstream_version": "1.23.3",
        "url": "https://github.com/open-policy-agent/opa/releases/download/v1.23.3/opa_darwin_arm64_static"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "opa_darwin_amd64",
        "executable_sha256": "dd9596c39197c7aed6d828c96e44dab7014897f0dc50de1cb2f9c62a7fb8198d",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/open-policy-agent/opa/blob/v1.23.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "dd9596c39197c7aed6d828c96e44dab7014897f0dc50de1cb2f9c62a7fb8198d",
        "size": 65341264,
        "tool": "opa",
        "upstream_version": "1.23.3",
        "url": "https://github.com/open-policy-agent/opa/releases/download/v1.23.3/opa_darwin_amd64"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "opa_windows_amd64.exe",
        "executable_sha256": "1e437b6baad831479e3a87a269095cfd2886c1e0c2fe50b017137e25beee650e",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/open-policy-agent/opa/blob/v1.23.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "1e437b6baad831479e3a87a269095cfd2886c1e0c2fe50b017137e25beee650e",
        "size": 65368064,
        "tool": "opa",
        "upstream_version": "1.23.3",
        "url": "https://github.com/open-policy-agent/opa/releases/download/v1.23.3/opa_windows_amd64.exe"
      }
    },
    "ormolu": {
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "ormolu",
              "size": 44852176
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ormolu",
        "executable_sha256": "40eed9dcc3413c136725d8c2e349b9c86ee7ce97d2d2347309af47c92e7bf6c3",
        "interpreter": null,
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/tweag/ormolu/blob/0.9.0.0/LICENSE.md"
          },
          {
            "name": "LGPL-3.0-or-later OR GPL-2.0-or-later",
            "source": "https://gmplib.org/"
          },
          {
            "name": "MIT",
            "source": "https://github.com/libffi/libffi/blob/master/LICENSE"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://www.gnu.org/software/libiconv/"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "367eb4969986504cf171f71f91e24ea5d7d9d97c41701e8e6eef9b642fd0d201",
        "size": 8744258,
        "tool": "ormolu",
        "upstream_version": "0.9.0.0",
        "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-x86_64-linux.zip"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "libcharset.1.dylib",
              "size": 52304
            },
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "libffi.7.dylib",
              "size": 121040
            },
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "libgmp.10.dylib",
              "size": 516992
            },
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "libiconv.2.dylib",
              "size": 93488
            },
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "ormolu",
              "size": 117100608
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "ormolu",
        "executable_sha256": "0d116c2e48b59b47eeae3d201837c42f85aa195246c05acf77870cc2f373ac24",
        "interpreter": null,
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/tweag/ormolu/blob/0.9.0.0/LICENSE.md"
          },
          {
            "name": "LGPL-3.0-or-later OR GPL-2.0-or-later",
            "source": "https://gmplib.org/"
          },
          {
            "name": "MIT",
            "source": "https://github.com/libffi/libffi/blob/master/LICENSE"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://www.gnu.org/software/libiconv/"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [
          {
            "format": "zip",
            "member": "libcharset.1.dylib",
            "member_sha256": "36ce0f27ddec35eecd4290ae4e1b8eb3715ecd1e669e83efdb95958ecdcdd71d",
            "path": "libcharset.1.dylib",
            "sha256": "39efe03a0f41385bd5a1a7f874acf195fb5f6d09673be96a24f708508bb86a20",
            "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-aarch64-darwin.zip"
          },
          {
            "format": "zip",
            "member": "libffi.7.dylib",
            "member_sha256": "6c8694c78534f9550e80ffbcf80b69b0abb458192a274dbd2ab5267c19402cf7",
            "path": "libffi.7.dylib",
            "sha256": "39efe03a0f41385bd5a1a7f874acf195fb5f6d09673be96a24f708508bb86a20",
            "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-aarch64-darwin.zip"
          },
          {
            "format": "zip",
            "member": "libgmp.10.dylib",
            "member_sha256": "98844b1d66a9f8d50f3f5feb876f28e9a96e7fe3aea61d0f967bba6dc4fa9579",
            "path": "libgmp.10.dylib",
            "sha256": "39efe03a0f41385bd5a1a7f874acf195fb5f6d09673be96a24f708508bb86a20",
            "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-aarch64-darwin.zip"
          },
          {
            "format": "zip",
            "member": "libiconv.2.dylib",
            "member_sha256": "5cb6c00c480b7d8dd95326a3597fb2da9739faa66fa9119bb495a92d107dac2a",
            "path": "libiconv.2.dylib",
            "sha256": "39efe03a0f41385bd5a1a7f874acf195fb5f6d09673be96a24f708508bb86a20",
            "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-aarch64-darwin.zip"
          }
        ],
        "sha256": "39efe03a0f41385bd5a1a7f874acf195fb5f6d09673be96a24f708508bb86a20",
        "size": 23481402,
        "tool": "ormolu",
        "upstream_version": "0.9.0.0",
        "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-aarch64-darwin.zip"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "libcharset.1.dylib",
              "size": 19296
            },
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "libffi.7.dylib",
              "size": 43952
            },
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "libgmp.10.dylib",
              "size": 629168
            },
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "libiconv.2.dylib",
              "size": 56560
            },
            {
              "is_executable": true,
              "mode": "0o555",
              "name": "ormolu",
              "size": 38255392
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ormolu",
        "executable_sha256": "55d8ae5023190b9e223ee31a47060be2553cbe942eb52590da5e8f2aa763fad1",
        "interpreter": null,
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/tweag/ormolu/blob/0.9.0.0/LICENSE.md"
          },
          {
            "name": "LGPL-3.0-or-later OR GPL-2.0-or-later",
            "source": "https://gmplib.org/"
          },
          {
            "name": "MIT",
            "source": "https://github.com/libffi/libffi/blob/master/LICENSE"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://www.gnu.org/software/libiconv/"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [
          {
            "format": "zip",
            "member": "libcharset.1.dylib",
            "member_sha256": "17f723f8e253ce5c0745224ab1bf1880668cfaadddc4fa51bc75826f468470d5",
            "path": "libcharset.1.dylib",
            "sha256": "6d098117122b10d26c0a2976beeb729b322a23825789b7f1817541dc6041ab19",
            "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-x86_64-darwin.zip"
          },
          {
            "format": "zip",
            "member": "libffi.7.dylib",
            "member_sha256": "8c3aaa84e12be7d59eefb46350033fdcbf7a9a7e0cf6942f6f3e18d3e2edb17d",
            "path": "libffi.7.dylib",
            "sha256": "6d098117122b10d26c0a2976beeb729b322a23825789b7f1817541dc6041ab19",
            "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-x86_64-darwin.zip"
          },
          {
            "format": "zip",
            "member": "libgmp.10.dylib",
            "member_sha256": "ea0cba74904d4b315e09e448948e119a63978f9d79a4aecda367f4177db18cbb",
            "path": "libgmp.10.dylib",
            "sha256": "6d098117122b10d26c0a2976beeb729b322a23825789b7f1817541dc6041ab19",
            "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-x86_64-darwin.zip"
          },
          {
            "format": "zip",
            "member": "libiconv.2.dylib",
            "member_sha256": "ea49ffbcabac19e83172340646d5ef876c27f3a774032c0f96738e73f21ea7ff",
            "path": "libiconv.2.dylib",
            "sha256": "6d098117122b10d26c0a2976beeb729b322a23825789b7f1817541dc6041ab19",
            "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-x86_64-darwin.zip"
          }
        ],
        "sha256": "6d098117122b10d26c0a2976beeb729b322a23825789b7f1817541dc6041ab19",
        "size": 7823089,
        "tool": "ormolu",
        "upstream_version": "0.9.0.0",
        "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-x86_64-darwin.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "ormolu.exe",
              "size": 110974464
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ormolu.exe",
        "executable_sha256": "2cfcb3bc8a24684bb094d8f346681d818468f9e633ca51f988cd7f847ed903b4",
        "interpreter": null,
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/tweag/ormolu/blob/0.9.0.0/LICENSE.md"
          },
          {
            "name": "LGPL-3.0-or-later OR GPL-2.0-or-later",
            "source": "https://gmplib.org/"
          },
          {
            "name": "MIT",
            "source": "https://github.com/libffi/libffi/blob/master/LICENSE"
          },
          {
            "name": "LGPL-2.1-or-later",
            "source": "https://www.gnu.org/software/libiconv/"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "afcde0c0a9bace9c8ae9bd98d027620b2901947670dfc54f63fa44c221d5b19d",
        "size": 18555622,
        "tool": "ormolu",
        "upstream_version": "0.9.0.0",
        "url": "https://github.com/tweag/ormolu/releases/download/0.9.0.0/ormolu-x86_64-windows.zip"
      }
    },
    "pkl": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.17",
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "pkl-linux-aarch64",
        "executable_sha256": "edcea361402ecab0f3a93f86b1a896c41d00a9241f4962f70278254b08fbd26d",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/apple/pkl/blob/0.33.0/LICENSE.txt"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "ld-linux-aarch64.so.1",
          "libc.so.6",
          "libdl.so.2",
          "libpthread.so.0",
          "librt.so.1",
          "libz.so.1"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "edcea361402ecab0f3a93f86b1a896c41d00a9241f4962f70278254b08fbd26d",
        "size": 88083864,
        "tool": "pkl",
        "upstream_version": "0.33.0",
        "url": "https://github.com/apple/pkl/releases/download/0.33.0/pkl-linux-aarch64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "pkl-alpine-linux-amd64",
        "executable_sha256": "38e983b0953018888761c8b410ccdc6f27ce77407ad306e73e6369c07bc23d1f",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/apple/pkl/blob/0.33.0/LICENSE.txt"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "38e983b0953018888761c8b410ccdc6f27ce77407ad306e73e6369c07bc23d1f",
        "size": 92472560,
        "tool": "pkl",
        "upstream_version": "0.33.0",
        "url": "https://github.com/apple/pkl/releases/download/0.33.0/pkl-alpine-linux-amd64"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "pkl-macos-aarch64",
        "executable_sha256": "e39c157df0f00a35d34b46270a768784edcaf509aafbf743849b27b4c83ef83b",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/apple/pkl/blob/0.33.0/LICENSE.txt"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "e39c157df0f00a35d34b46270a768784edcaf509aafbf743849b27b4c83ef83b",
        "size": 88494016,
        "tool": "pkl",
        "upstream_version": "0.33.0",
        "url": "https://github.com/apple/pkl/releases/download/0.33.0/pkl-macos-aarch64"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "pkl-windows-amd64.exe",
        "executable_sha256": "9875af0d17d3535ed0e3903f3ae71fc8007268949328f73c2d12942fca11840c",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/apple/pkl/blob/0.33.0/LICENSE.txt"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "9875af0d17d3535ed0e3903f3ae71fc8007268949328f73c2d12942fca11840c",
        "size": 94142464,
        "tool": "pkl",
        "upstream_version": "0.33.0",
        "url": "https://github.com/apple/pkl/releases/download/0.33.0/pkl-windows-amd64.exe"
      }
    },
    "regal": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "regal_Linux_arm64",
        "executable_sha256": "d4fd44a191d5b12a5ab980f56d7eddfed0718129c43d1ede5e8dbc9d217fdcb8",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/StyraInc/regal/blob/v0.43.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "d4fd44a191d5b12a5ab980f56d7eddfed0718129c43d1ede5e8dbc9d217fdcb8",
        "size": 38011042,
        "tool": "regal",
        "upstream_version": "0.43.0",
        "url": "https://github.com/StyraInc/regal/releases/download/v0.43.0/regal_Linux_arm64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "regal_Linux_x86_64",
        "executable_sha256": "5e7d030064e307d54e6ffa3d85b8d9052d3d40b7afa10262c86c886f8a76559d",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/StyraInc/regal/blob/v0.43.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "5e7d030064e307d54e6ffa3d85b8d9052d3d40b7afa10262c86c886f8a76559d",
        "size": 40226978,
        "tool": "regal",
        "upstream_version": "0.43.0",
        "url": "https://github.com/StyraInc/regal/releases/download/v0.43.0/regal_Linux_x86_64"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "regal_Darwin_arm64",
        "executable_sha256": "23a6e4ef62f288c53e65d770e9325e6d8a9c35ca3f33f6ffb5943c1f381ef540",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/StyraInc/regal/blob/v0.43.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "23a6e4ef62f288c53e65d770e9325e6d8a9c35ca3f33f6ffb5943c1f381ef540",
        "size": 39020450,
        "tool": "regal",
        "upstream_version": "0.43.0",
        "url": "https://github.com/StyraInc/regal/releases/download/v0.43.0/regal_Darwin_arm64"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "regal_Darwin_x86_64",
        "executable_sha256": "f33fc0ac70b6a5783b92c324123c314f7ff127bb970cf1e3dde807925cd821b7",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/StyraInc/regal/blob/v0.43.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "f33fc0ac70b6a5783b92c324123c314f7ff127bb970cf1e3dde807925cd821b7",
        "size": 40975344,
        "tool": "regal",
        "upstream_version": "0.43.0",
        "url": "https://github.com/StyraInc/regal/releases/download/v0.43.0/regal_Darwin_x86_64"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "regal_Windows_x86_64.exe",
        "executable_sha256": "7239b548b0298fd4538b2555cce9b09a359e4d77e12d31e4210b94f154c75215",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/StyraInc/regal/blob/v0.43.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "7239b548b0298fd4538b2555cce9b09a359e4d77e12d31e4210b94f154c75215",
        "size": 40981504,
        "tool": "regal",
        "upstream_version": "0.43.0",
        "url": "https://github.com/StyraInc/regal/releases/download/v0.43.0/regal_Windows_x86_64.exe"
      }
    },
    "ruff": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.17",
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__init__.py",
              "size": 103
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__main__.py",
              "size": 547
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/_find_ruff.py",
              "size": 3250
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ruff-0.17.4.data/scripts/ruff",
              "size": 22427288
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/METADATA",
              "size": 20805
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/WHEEL",
              "size": 143
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/licenses/LICENSE",
              "size": 20731
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/sboms/ruff.cyclonedx.json",
              "size": 413456
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/RECORD",
              "size": 713
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "ruff-0.17.4.data/scripts/ruff",
        "executable_sha256": "d2f0e1d536b4b52cefdda7eea3af0af4f107d57badc12b20ead1968bb6b45542",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ruff/blob/0.17.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "8ea6e0017c785f7282092b11e46338e4ebed1b9e575ebf2e55a8a1eda968241a",
        "size": 10136900,
        "tool": "ruff",
        "upstream_version": "0.17.4",
        "url": "https://files.pythonhosted.org/packages/58/de/a392dc38b215798ae72e639d228b7f6c02d826a95d1c0ad7c4c0ee49ef5b/ruff-0.17.4-py3-none-manylinux_2_17_aarch64.manylinux2014_aarch64.whl"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "2.6.32",
          "libc": "2.17",
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__init__.py",
              "size": 103
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__main__.py",
              "size": 547
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/_find_ruff.py",
              "size": 3250
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ruff-0.17.4.data/scripts/ruff",
              "size": 24549376
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/METADATA",
              "size": 20805
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/WHEEL",
              "size": 141
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/licenses/LICENSE",
              "size": 20731
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/sboms/ruff.cyclonedx.json",
              "size": 414628
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/RECORD",
              "size": 713
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ruff-0.17.4.data/scripts/ruff",
        "executable_sha256": "4ef33997b4bb7c5f141527e90b2da0abe918108362ca1b9825c4d13adce0e347",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ruff/blob/0.17.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0",
          "librt.so.1"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "2cd025509b2e15721b426fc70fd946d71f43b3db3b08e946dfec2d696d911690",
        "size": 10572829,
        "tool": "ruff",
        "upstream_version": "0.17.4",
        "url": "https://files.pythonhosted.org/packages/af/1b/62874f14c7873f27c7887d2b1ea41de990e14ba9518801ffe8eacb5d51a6/ruff-0.17.4-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__init__.py",
              "size": 103
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__main__.py",
              "size": 547
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/_find_ruff.py",
              "size": 3250
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ruff-0.17.4.data/scripts/ruff",
              "size": 22197616
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/METADATA",
              "size": 20805
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/WHEEL",
              "size": 102
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/licenses/LICENSE",
              "size": 20731
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/sboms/ruff.cyclonedx.json",
              "size": 411327
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/RECORD",
              "size": 713
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "ruff-0.17.4.data/scripts/ruff",
        "executable_sha256": "80f10a353f138c90ceb4886f11b26e6e7eae9a7add9d38c6ad771dcaaab7ca4b",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ruff/blob/0.17.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "7ed2f416349944f908f9574215994602242b0836844eba48eec61473033afca0",
        "size": 9432227,
        "tool": "ruff",
        "upstream_version": "0.17.4",
        "url": "https://files.pythonhosted.org/packages/28/32/89a94a8eb11fd505a381ae6f04e190d038d9958695209dc1786ce5cfcda3/ruff-0.17.4-py3-none-macosx_11_0_arm64.whl"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__init__.py",
              "size": 103
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__main__.py",
              "size": 547
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/_find_ruff.py",
              "size": 3250
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ruff-0.17.4.data/scripts/ruff",
              "size": 23639200
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/METADATA",
              "size": 20805
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/WHEEL",
              "size": 104
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/licenses/LICENSE",
              "size": 20731
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/sboms/ruff.cyclonedx.json",
              "size": 412499
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/RECORD",
              "size": 713
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ruff-0.17.4.data/scripts/ruff",
        "executable_sha256": "2e44b8e1d16e920d13e2a93a9172c0ef2776fef4af8cd8380ebd96606af178ef",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ruff/blob/0.17.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "13e781c3c5f663e7fba737eaaeb70dd943dd55171daf316afb25cd5268cfe0c7",
        "size": 10266044,
        "tool": "ruff",
        "upstream_version": "0.17.4",
        "url": "https://files.pythonhosted.org/packages/0a/12/dd158708378866e8b53e145a465dbc51a7cccb9fa197a74d67eaedde7234/ruff-0.17.4-py3-none-macosx_10_12_x86_64.whl"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__init__.py",
              "size": 103
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__main__.py",
              "size": 547
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/_find_ruff.py",
              "size": 3250
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ruff-0.17.4.data/scripts/ruff.exe",
              "size": 24163120
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/METADATA",
              "size": 21255
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/WHEEL",
              "size": 94
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/licenses/LICENSE",
              "size": 20731
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/sboms/ruff.cyclonedx.json",
              "size": 413926
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/RECORD",
              "size": 716
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "ruff-0.17.4.data/scripts/ruff.exe",
        "executable_sha256": "06f6e0029087b0e02c6fcf6aff788e4b089d4aff958c49a7672d388095bbd8c7",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ruff/blob/0.17.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "181ae38a9a8fb94925bf7d0794327b48d7fd7f4b50cfd84c0e999cc09ef8d131",
        "size": 9889396,
        "tool": "ruff",
        "upstream_version": "0.17.4",
        "url": "https://files.pythonhosted.org/packages/68/9e/f1dbffcfb8ff25dadbc21f87a8b73c3848abe4abada9d4b08ccef8bec40c/ruff-0.17.4-py3-none-win_arm64.whl"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__init__.py",
              "size": 103
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/__main__.py",
              "size": 547
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff/_find_ruff.py",
              "size": 3250
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ruff-0.17.4.data/scripts/ruff.exe",
              "size": 26974000
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/METADATA",
              "size": 21255
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/WHEEL",
              "size": 94
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/licenses/LICENSE",
              "size": 20731
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/sboms/ruff.cyclonedx.json",
              "size": 415088
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ruff-0.17.4.dist-info/RECORD",
              "size": 716
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ruff-0.17.4.data/scripts/ruff.exe",
        "executable_sha256": "0e71094b51a4241cb725e76e6375c55c8433dd06ec380ab987c970edd1618565",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ruff/blob/0.17.4/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "67c5a894fc054cf41f75f7afa24815de5a74329d97634126c2a1015740ff4e8c",
        "size": 10292922,
        "tool": "ruff",
        "upstream_version": "0.17.4",
        "url": "https://files.pythonhosted.org/packages/bd/15/42af8a72d8946e3c9efd2bbf6641e462b6832783b0d043d63ef5b280ba7f/ruff-0.17.4-py3-none-win_amd64.whl"
      }
    },
    "scalafmt": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.34",
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o744",
              "name": "scalafmt",
              "size": 53053544
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "scalafmt",
        "executable_sha256": "845ca3f043297d5bf81c711abcf91da39be8c88c3b27285f5e556cd3f88e087c",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/scalameta/scalafmt/blob/v3.11.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libm.so.6"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "691576a60e00f4bca150d251395196a382f0828697a9b1b4c9c44815eaea80bc",
        "size": 13711539,
        "tool": "scalafmt",
        "upstream_version": "3.11.5",
        "url": "https://github.com/scalameta/scalafmt/releases/download/v3.11.5/scalafmt-aarch64-pc-linux.zip"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.34",
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o744",
              "name": "scalafmt",
              "size": 55488392
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "scalafmt",
        "executable_sha256": "43ed63e02ea8982d6b2d49eeaf8877bc252699bf33815feb0ba418691fccc4de",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/scalameta/scalafmt/blob/v3.11.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libm.so.6"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "7b0e44cc193eeff06daa14b394dc0489d8eaa4537eb945522f7f267641ed8c2b",
        "size": 15496517,
        "tool": "scalafmt",
        "upstream_version": "3.11.5",
        "url": "https://github.com/scalameta/scalafmt/releases/download/v3.11.5/scalafmt-x86_64-pc-linux.zip"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o744",
              "name": "scalafmt",
              "size": 85134328
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "scalafmt",
        "executable_sha256": "0204ac05641b08ca8159a56d5a766a4547ac8eb027f1fb7b49adc9bd25df2da1",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/scalameta/scalafmt/blob/v3.11.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "8ccd72f826dd33b5c7ab5e0e01944044d041aa8c3c49cbda3caac31930483d5d",
        "size": 16360968,
        "tool": "scalafmt",
        "upstream_version": "3.11.5",
        "url": "https://github.com/scalameta/scalafmt/releases/download/v3.11.5/scalafmt-aarch64-apple-darwin.zip"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o744",
              "name": "scalafmt",
              "size": 87311136
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "scalafmt",
        "executable_sha256": "1c73d1785f2009575e3c109baab622db366abc5d2be826743dcb3a35eb163708",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/scalameta/scalafmt/blob/v3.11.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "33d012e18f322ac9855496bb0f6c6528f5d880d8ba225e5031ec24fff6963394",
        "size": 17658507,
        "tool": "scalafmt",
        "upstream_version": "3.11.5",
        "url": "https://github.com/scalameta/scalafmt/releases/download/v3.11.5/scalafmt-x86_64-apple-darwin.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "scalafmt.exe",
              "size": 44546048
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "scalafmt.exe",
        "executable_sha256": "ea6bccf36c2e907599a22e997e5f63ae1703e650bda6cfcf1caf3ed715d58fd5",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/scalameta/scalafmt/blob/v3.11.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "d420e6a7205cd87520dc09160e3c420dac7a9782150054b1c42cf2e6c98030db",
        "size": 11370500,
        "tool": "scalafmt",
        "upstream_version": "3.11.5",
        "url": "https://github.com/scalameta/scalafmt/releases/download/v3.11.5/scalafmt-x86_64-pc-win32.zip"
      }
    },
    "shellcheck": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "shellcheck-v0.11.0/LICENSE.txt",
              "size": 35149
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "shellcheck-v0.11.0/README.txt",
              "size": 2374
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "shellcheck-v0.11.0/shellcheck",
              "size": 55043352
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "shellcheck-v0.11.0/shellcheck",
        "executable_sha256": "127f13925eadd52c341bca0ebaf9ab0dbd78c6468f30a8f262a528bf8de47546",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/koalaman/shellcheck/blob/v0.11.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "68a8133197a50beb8803f8d42f9908d1af1c5540d4bb05fdfca8c1fa47decefc",
        "size": 11668131,
        "tool": "shellcheck",
        "upstream_version": "0.11.0",
        "url": "https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.linux.aarch64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "shellcheck-v0.11.0/LICENSE.txt",
              "size": 35149
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "shellcheck-v0.11.0/README.txt",
              "size": 2374
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "shellcheck-v0.11.0/shellcheck",
              "size": 16213136
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "shellcheck-v0.11.0/shellcheck",
        "executable_sha256": "4da528ddb3a4d1b7b24a59d4e16eb2f5fd960f4bd9a3708a15baddbdf1d5a55b",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/koalaman/shellcheck/blob/v0.11.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "b7af85e41cc99489dcc21d66c6d5f3685138f06d34651e6d34b42ec6d54fe6f6",
        "size": 3773312,
        "tool": "shellcheck",
        "upstream_version": "0.11.0",
        "url": "https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.linux.x86_64.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "shellcheck-v0.11.0/LICENSE.txt",
              "size": 35149
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "shellcheck-v0.11.0/README.txt",
              "size": 2374
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "shellcheck-v0.11.0/shellcheck",
              "size": 61551911
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "shellcheck-v0.11.0/shellcheck",
        "executable_sha256": "61c17246d69f012cd458ae82f244c46023dac75d1b69733ca1cc7d28fb270fd7",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/koalaman/shellcheck/blob/v0.11.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "339b930feb1ea764467013cc1f72d09cd6b869ebf1013296ba9055ab2ffbd26f",
        "size": 11370575,
        "tool": "shellcheck",
        "upstream_version": "0.11.0",
        "url": "https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.darwin.aarch64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "shellcheck-v0.11.0/LICENSE.txt",
              "size": 35149
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "shellcheck-v0.11.0/README.txt",
              "size": 2374
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "shellcheck-v0.11.0/shellcheck",
              "size": 35176792
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "shellcheck-v0.11.0/shellcheck",
        "executable_sha256": "2589be755bb115f4421b8271eb7c08df1e03729f00350c1e4cf53b4a0bf9c2df",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/koalaman/shellcheck/blob/v0.11.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "c2c15e08df0e8fbc374c335b230a7ee958c313fa5714817a59aa59f1aa594f51",
        "size": 6700263,
        "tool": "shellcheck",
        "upstream_version": "0.11.0",
        "url": "https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.darwin.x86_64.tar.gz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.txt",
              "size": 35149
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.txt",
              "size": 2374
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "shellcheck.exe",
              "size": 34778624
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "shellcheck.exe",
        "executable_sha256": "c9e82ada36ef4b8d4caf1f97fa89289048c8f4a33c2c76ffffc88bfe09ff00c5",
        "interpreter": null,
        "licenses": [
          {
            "name": "GPL-3.0",
            "source": "https://github.com/koalaman/shellcheck/blob/v0.11.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "8a4e35ab0b331c85d73567b12f2a444df187f483e5079ceffa6bda1faa2e740e",
        "size": 8068167,
        "tool": "shellcheck",
        "upstream_version": "0.11.0",
        "url": "https://github.com/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.zip"
      }
    },
    "shfmt": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "shfmt_v3.14.1_linux_arm64",
        "executable_sha256": "5f2db09dae91fca848f7adbdd014632e921a383863a2ad7e0450ad3aba0c6489",
        "interpreter": null,
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/mvdan/sh/blob/v3.14.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "5f2db09dae91fca848f7adbdd014632e921a383863a2ad7e0450ad3aba0c6489",
        "size": 3342496,
        "tool": "shfmt",
        "upstream_version": "3.14.1",
        "url": "https://github.com/mvdan/sh/releases/download/v3.14.1/shfmt_v3.14.1_linux_arm64"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "shfmt_v3.14.1_linux_amd64",
        "executable_sha256": "76e77641faa025814b77f153b29796b8e6fa2fca03e0c76a691608b86c7ea7bf",
        "interpreter": null,
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/mvdan/sh/blob/v3.14.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "76e77641faa025814b77f153b29796b8e6fa2fca03e0c76a691608b86c7ea7bf",
        "size": 3571872,
        "tool": "shfmt",
        "upstream_version": "3.14.1",
        "url": "https://github.com/mvdan/sh/releases/download/v3.14.1/shfmt_v3.14.1_linux_amd64"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "shfmt_v3.14.1_darwin_arm64",
        "executable_sha256": "b7c872db63553ccffc7253aba3ed7d4885a27d83f1ba567b1138c6315a5847e5",
        "interpreter": null,
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/mvdan/sh/blob/v3.14.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "b7c872db63553ccffc7253aba3ed7d4885a27d83f1ba567b1138c6315a5847e5",
        "size": 3391698,
        "tool": "shfmt",
        "upstream_version": "3.14.1",
        "url": "https://github.com/mvdan/sh/releases/download/v3.14.1/shfmt_v3.14.1_darwin_arm64"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "shfmt_v3.14.1_darwin_amd64",
        "executable_sha256": "d33eee0da0f92835b3562e9767a05cee7e4eaeef47daa03bfd09da17b4b590a6",
        "interpreter": null,
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/mvdan/sh/blob/v3.14.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "d33eee0da0f92835b3562e9767a05cee7e4eaeef47daa03bfd09da17b4b590a6",
        "size": 3578256,
        "tool": "shfmt",
        "upstream_version": "3.14.1",
        "url": "https://github.com/mvdan/sh/releases/download/v3.14.1/shfmt_v3.14.1_darwin_amd64"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "shfmt_v3.14.1_windows_amd64.exe",
        "executable_sha256": "13629ce28442ca80b6b5a819f7574ab39e1c28c6e26734ca816c9714e04851df",
        "interpreter": null,
        "licenses": [
          {
            "name": "BSD-3-Clause",
            "source": "https://github.com/mvdan/sh/blob/v3.14.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "13629ce28442ca80b6b5a819f7574ab39e1c28c6e26734ca816c9714e04851df",
        "size": 3801600,
        "tool": "shfmt",
        "upstream_version": "3.14.1",
        "url": "https://github.com/mvdan/sh/releases/download/v3.14.1/shfmt_v3.14.1_windows_amd64.exe"
      }
    },
    "stylua": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "stylua",
              "size": 9698464
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "stylua",
        "executable_sha256": "46294bc22bb303e82314fa7247530acc909bb8068b661edfa88b578423872f8d",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/JohnnyMorganz/StyLua/blob/v2.6.0/LICENSE.md"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "278495597e3827417f3af7b9ad38011ad4a5ec725503553160ab69b7301059bb",
        "size": 3350659,
        "tool": "stylua",
        "upstream_version": "2.6.0",
        "url": "https://github.com/JohnnyMorganz/StyLua/releases/download/v2.6.0/stylua-linux-aarch64-musl.zip"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "stylua",
              "size": 10252248
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "stylua",
        "executable_sha256": "443b2e59a055f8c8d31f215e912f7099c14746e3f6ca1b6c329ac7ad29485587",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/JohnnyMorganz/StyLua/blob/v2.6.0/LICENSE.md"
          }
        ],
        "linkage": "static-pie",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "48ee7db28346f96f4bd545e190ab080a88a7b5a664e97649cf5d5c60426f402d",
        "size": 3480092,
        "tool": "stylua",
        "upstream_version": "2.6.0",
        "url": "https://github.com/JohnnyMorganz/StyLua/releases/download/v2.6.0/stylua-linux-x86_64-musl.zip"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "stylua",
              "size": 8770624
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "stylua",
        "executable_sha256": "c36d9bd2299c990d4fe9420a372a76b761f4b8db054dda248f778f59ddef4149",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/JohnnyMorganz/StyLua/blob/v2.6.0/LICENSE.md"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "dab9b66d340ca5ffc8225211f1dcf89b84783e09b8cbec8c518497eba81f3c42",
        "size": 3038001,
        "tool": "stylua",
        "upstream_version": "2.6.0",
        "url": "https://github.com/JohnnyMorganz/StyLua/releases/download/v2.6.0/stylua-macos-aarch64.zip"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "stylua",
              "size": 9053440
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "stylua",
        "executable_sha256": "5eb095103ac2371b881f6288a8ed5f89ceaa64e802991db364702968e3cc7009",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/JohnnyMorganz/StyLua/blob/v2.6.0/LICENSE.md"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "90779aa873837b2dff8eb3361bd27950303914c24265a59cae0a0d0629d71585",
        "size": 3139236,
        "tool": "stylua",
        "upstream_version": "2.6.0",
        "url": "https://github.com/JohnnyMorganz/StyLua/releases/download/v2.6.0/stylua-macos-x86_64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "stylua.exe",
              "size": 9057280
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "stylua.exe",
        "executable_sha256": "8be0383e979b3c699bf6bfbfc0770038534d071b0479fee188636c4b54cd338b",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/JohnnyMorganz/StyLua/blob/v2.6.0/LICENSE.md"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "fd13b4014e3b779c244bbc03f2c282e357f15bc526de6a6fa5ecbc447538313c",
        "size": 2946498,
        "tool": "stylua",
        "upstream_version": "2.6.0",
        "url": "https://github.com/JohnnyMorganz/StyLua/releases/download/v2.6.0/stylua-windows-x86_64.zip"
      }
    },
    "swiftlint": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "swiftlint",
              "size": 91877032
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "swiftlint-static",
              "size": 86387792
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1094
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.mimalloc",
              "size": 1096
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "swiftlint-static",
        "executable_sha256": "ecd5fceee78248088c596242c1f585944ba9ca9de2b92d246fd6e43a54b1fea4",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/realm/SwiftLint/blob/0.65.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "9ffa52f478e6d8eb485d37d14715ffac90abc81c58f3370d598bf75be05605f8",
        "size": 64444529,
        "tool": "swiftlint",
        "upstream_version": "0.65.1",
        "url": "https://github.com/realm/SwiftLint/releases/download/0.65.1/swiftlint_linux_arm64.zip"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "swiftlint",
              "size": 96689912
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "swiftlint-static",
              "size": 92515408
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1094
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.mimalloc",
              "size": 1096
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "swiftlint-static",
        "executable_sha256": "ad74a829e43f6842e20556c9dab0b536bf53a524c4412f826cd42785c30a2b29",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/realm/SwiftLint/blob/0.65.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "caeed6f4a679c35539ffaf124f6c4ab4a8416917f7d8796279dc52b74026059d",
        "size": 67122320,
        "tool": "swiftlint",
        "upstream_version": "0.65.1",
        "url": "https://github.com/realm/SwiftLint/releases/download/0.65.1/swiftlint_linux_amd64.zip"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "swiftlint",
              "size": 37396744
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1094
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "swiftlint",
        "executable_sha256": "52112ece2dfa99c2442a1367f9a365d43784714cf224c3675bf8bc2f18ebd7c8",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/realm/SwiftLint/blob/0.65.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "c1e429b0599cf1b516f369a2d9ec04eaf0e436f3c12b637df8851fa52ff694d0",
        "size": 11952647,
        "tool": "swiftlint",
        "upstream_version": "0.65.1",
        "url": "https://github.com/realm/SwiftLint/releases/download/0.65.1/portable_swiftlint.zip"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "swiftlint",
              "size": 37396744
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1094
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "swiftlint",
        "executable_sha256": "52112ece2dfa99c2442a1367f9a365d43784714cf224c3675bf8bc2f18ebd7c8",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/realm/SwiftLint/blob/0.65.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "c1e429b0599cf1b516f369a2d9ec04eaf0e436f3c12b637df8851fa52ff694d0",
        "size": 11952647,
        "tool": "swiftlint",
        "upstream_version": "0.65.1",
        "url": "https://github.com/realm/SwiftLint/releases/download/0.65.1/portable_swiftlint.zip"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "swiftlint.exe",
              "size": 68034048
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "swiftlint.exe",
        "executable_sha256": "c9898d7ea88c49770ce785febe82ca40f1dcec35fdd7134eb3703a3163ea4fc4",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/realm/SwiftLint/blob/0.65.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "caeb95d6f066c1a81be1d002aa71e7104ac888d77d1b5119fa974b07439589ea",
        "size": 27631438,
        "tool": "swiftlint",
        "upstream_version": "0.65.1",
        "url": "https://github.com/realm/SwiftLint/releases/download/0.65.1/SwiftLint.arm64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "swiftlint.exe",
              "size": 73289216
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "swiftlint.exe",
        "executable_sha256": "c6a89c138e3b65e894208ad642306641064da8d49efa75d3ce2b2c086f5bf691",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/realm/SwiftLint/blob/0.65.1/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "7bc65a2eb0829cb16c358ec1725577b9dbd2bb987e924193f1e12f45b458e074",
        "size": 28540883,
        "tool": "swiftlint",
        "upstream_version": "0.65.1",
        "url": "https://github.com/realm/SwiftLint/releases/download/0.65.1/SwiftLint.amd64.zip"
      }
    },
    "taplo": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "gzip",
          "member": "taplo-aarch64",
          "member_sha256": "82df9d765856d0d94d2147cc0912016e4a2bfb96cbe947347b7cc04c7f4431ba",
          "member_size": 10170648
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "taplo-aarch64",
        "executable_sha256": "82df9d765856d0d94d2147cc0912016e4a2bfb96cbe947347b7cc04c7f4431ba",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tamasfe/taplo/blob/0.10.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "033681d01eec8376c3fd38fa3703c79316f5e14bb013d859943b60a07bccdcc3",
        "size": 4631779,
        "tool": "taplo",
        "upstream_version": "0.10.0",
        "url": "https://github.com/tamasfe/taplo/releases/download/0.10.0/taplo-linux-aarch64.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "gzip",
          "member": "taplo-x86_64",
          "member_sha256": "dad2faf6377d2daa4f4fabf459fe7ccfb98a5448f0d4bca8270ca9acb0409bfe",
          "member_size": 12647136
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "taplo-x86_64",
        "executable_sha256": "dad2faf6377d2daa4f4fabf459fe7ccfb98a5448f0d4bca8270ca9acb0409bfe",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tamasfe/taplo/blob/0.10.0/LICENSE"
          }
        ],
        "linkage": "static-pie",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "8fe196b894ccf9072f98d4e1013a180306e17d244830b03986ee5e8eabeb6156",
        "size": 5116068,
        "tool": "taplo",
        "upstream_version": "0.10.0",
        "url": "https://github.com/tamasfe/taplo/releases/download/0.10.0/taplo-linux-x86_64.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "gzip",
          "member": "taplo",
          "member_sha256": "13cd257c1cadb003b40daf82b3fb1451e012e2463b760bdd33df07a07970c604",
          "member_size": 10522288
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "taplo",
        "executable_sha256": "13cd257c1cadb003b40daf82b3fb1451e012e2463b760bdd33df07a07970c604",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tamasfe/taplo/blob/0.10.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "713734314c3e71894b9e77513c5349835eefbd52908445a0d73b0c7dc469347d",
        "size": 4616415,
        "tool": "taplo",
        "upstream_version": "0.10.0",
        "url": "https://github.com/tamasfe/taplo/releases/download/0.10.0/taplo-darwin-aarch64.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "gzip",
          "member": "taplo",
          "member_sha256": "9fd7a2872ea154df61a2c7e9ca69fc19ac08e29f2e2dc2f866e299bdc789c1a1",
          "member_size": 11367780
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "taplo",
        "executable_sha256": "9fd7a2872ea154df61a2c7e9ca69fc19ac08e29f2e2dc2f866e299bdc789c1a1",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tamasfe/taplo/blob/0.10.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "898122cde3a0b1cd1cbc2d52d3624f23338218c91b5ddb71518236a4c2c10ef2",
        "size": 4921954,
        "tool": "taplo",
        "upstream_version": "0.10.0",
        "url": "https://github.com/tamasfe/taplo/releases/download/0.10.0/taplo-darwin-x86_64.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "taplo.exe",
              "size": 11953152
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "taplo.exe",
        "executable_sha256": "467616481c9c9b96b5a80385c6ec5bfee03b214ab62538d9ed1175cb286702de",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tamasfe/taplo/blob/0.10.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "65a50c5d3b78f6014e6bc6d64eb6dc1d4992bc236589c9bb29e5609fc3454674",
        "size": 4810289,
        "tool": "taplo",
        "upstream_version": "0.10.0",
        "url": "https://github.com/tamasfe/taplo/releases/download/0.10.0/taplo-windows-aarch64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "taplo.exe",
              "size": 13706752
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "taplo.exe",
        "executable_sha256": "12660d24becf05a78b39133112e91d1bd319b22b8e49660448c222a6858a6827",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tamasfe/taplo/blob/0.10.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "1615eed140039bd58e7089109883b1c434de5d6de8f64a993e6e8c80ca57bdf9",
        "size": 5182591,
        "tool": "taplo",
        "upstream_version": "0.10.0",
        "url": "https://github.com/tamasfe/taplo/releases/download/0.10.0/taplo-windows-x86_64.zip"
      }
    },
    "terraform": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.txt",
              "size": 4950
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "terraform",
              "size": 119275682
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "terraform",
        "executable_sha256": "b6971a40dfb403af8920b29b2268a1ab927956aae3e47e8a88ae503fee20ed55",
        "interpreter": null,
        "licenses": [
          {
            "name": "BUSL-1.1",
            "source": "https://github.com/hashicorp/terraform/blob/v1.17.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "988e950a1c23058093b0e66ab2d5fb53fc18345ecfbd5871acf51dbac9325edd",
        "size": 34292883,
        "tool": "terraform",
        "upstream_version": "1.17.1",
        "url": "https://releases.hashicorp.com/terraform/1.17.1/terraform_1.17.1_linux_arm64.zip"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE.txt",
              "size": 4950
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "terraform",
              "size": 129286306
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "terraform",
        "executable_sha256": "1eaecd79a92a0114d70017b5d5e274c12e5b4561d971ff0b5e24073cddd287dc",
        "interpreter": null,
        "licenses": [
          {
            "name": "BUSL-1.1",
            "source": "https://github.com/hashicorp/terraform/blob/v1.17.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "4638628058e71a55212b1c563712eac03b902128f40740f3dc8174df12135061",
        "size": 38229538,
        "tool": "terraform",
        "upstream_version": "1.17.1",
        "url": "https://releases.hashicorp.com/terraform/1.17.1/terraform_1.17.1_linux_amd64.zip"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o664",
              "name": "LICENSE.txt",
              "size": 4950
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "terraform",
              "size": 123485696
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "terraform",
        "executable_sha256": "8f6a015b7b0d76933fccb5be4487d3d0c69edb49035483510b2b90727d83412e",
        "interpreter": null,
        "licenses": [
          {
            "name": "BUSL-1.1",
            "source": "https://github.com/hashicorp/terraform/blob/v1.17.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "b1ecb3fe0d0a0290c1ab6f83d967d43f25da05d0b671ee0fb355252268dce95a",
        "size": 35730962,
        "tool": "terraform",
        "upstream_version": "1.17.1",
        "url": "https://releases.hashicorp.com/terraform/1.17.1/terraform_1.17.1_darwin_arm64.zip"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o664",
              "name": "LICENSE.txt",
              "size": 4950
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "terraform",
              "size": 133619952
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "terraform",
        "executable_sha256": "5cae3471d4fd76c104c2ceeeb31bcfedc886b1310684aca180697ff8be114a75",
        "interpreter": null,
        "licenses": [
          {
            "name": "BUSL-1.1",
            "source": "https://github.com/hashicorp/terraform/blob/v1.17.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "fde92387cf9c0de74255003c85291f8fbede54585c10d0635ca7a43633d4d171",
        "size": 39585344,
        "tool": "terraform",
        "upstream_version": "1.17.1",
        "url": "https://releases.hashicorp.com/terraform/1.17.1/terraform_1.17.1_darwin_amd64.zip"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o664",
              "name": "LICENSE.txt",
              "size": 4950
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "terraform.exe",
              "size": 120650376
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "terraform.exe",
        "executable_sha256": "919dda3707199d8b1536c518ae7ad171ae33017b1e4bb8fabe5f68a857e3f4dc",
        "interpreter": null,
        "licenses": [
          {
            "name": "BUSL-1.1",
            "source": "https://github.com/hashicorp/terraform/blob/v1.17.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "f7a80319b1d7d1dcab926f906627824706b9897fed1fd612cc5435f543e673af",
        "size": 34126670,
        "tool": "terraform",
        "upstream_version": "1.17.1",
        "url": "https://releases.hashicorp.com/terraform/1.17.1/terraform_1.17.1_windows_arm64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o664",
              "name": "LICENSE.txt",
              "size": 4950
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "terraform.exe",
              "size": 132230792
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "terraform.exe",
        "executable_sha256": "c152bb0160650828f9b8ec0f43b85ecbcc4af0ee9f1f01ea69271be769a06901",
        "interpreter": null,
        "licenses": [
          {
            "name": "BUSL-1.1",
            "source": "https://github.com/hashicorp/terraform/blob/v1.17.1/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "a3b71365cff94c0f978cf75d86addb075ea1bb6409055ea0ab359bf057d7898a",
        "size": 38662536,
        "tool": "terraform",
        "upstream_version": "1.17.1",
        "url": "https://releases.hashicorp.com/terraform/1.17.1/terraform_1.17.1_windows_amd64.zip"
      }
    },
    "tflint": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "tflint",
              "size": 52756642
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "tflint",
        "executable_sha256": "fe394b458221d90ddfe962cefb5e90b9a2a1777a44bc90955adb46006090047a",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/terraform-linters/tflint/blob/v0.66.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "1105a0a5ddee7cdac7957a3475571a946b839192ea1bc0c722c6c4686001067e",
        "size": 16191975,
        "tool": "tflint",
        "upstream_version": "0.66.0",
        "url": "https://github.com/terraform-linters/tflint/releases/download/v0.66.0/tflint_linux_arm64.zip"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "tflint",
              "size": 56570018
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "tflint",
        "executable_sha256": "8f33a3e34dd83cd4bf43646f2e8492d4d5bb8941036a9ae517b611e56004e70d",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/terraform-linters/tflint/blob/v0.66.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "22be11cadc25cd02401e94c0ccc91aa63467debb8485c2a755d98f4c0a9d1e2e",
        "size": 17918510,
        "tool": "tflint",
        "upstream_version": "0.66.0",
        "url": "https://github.com/terraform-linters/tflint/releases/download/v0.66.0/tflint_linux_amd64.zip"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "tflint",
              "size": 54731522
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "tflint",
        "executable_sha256": "8db8f965e4f8cf9d39d564b6e71865bfcd006bfd4316caddd5e0d47da8d95703",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/terraform-linters/tflint/blob/v0.66.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "859b26af07ead7e65cee7eec9d050b2e2571dc28395b7a39191cae088cd67803",
        "size": 17084097,
        "tool": "tflint",
        "upstream_version": "0.66.0",
        "url": "https://github.com/terraform-linters/tflint/releases/download/v0.66.0/tflint_darwin_arm64.zip"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "tflint",
              "size": 58264928
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "tflint",
        "executable_sha256": "f835a0236a0af77bcd92e9839c6fe572f4308fca6be40806a107a942dc34bbcb",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/terraform-linters/tflint/blob/v0.66.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "e2d98b60adb2602a252ee9efb036e237edf13c8fda91f4d513d3357e1a01a889",
        "size": 18395825,
        "tool": "tflint",
        "upstream_version": "0.66.0",
        "url": "https://github.com/terraform-linters/tflint/releases/download/v0.66.0/tflint_darwin_amd64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "tflint.exe",
              "size": 58041856
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "tflint.exe",
        "executable_sha256": "5b5e32558f1be5ace20b55f129a4d32dec0754a343e107c43452caa9e529d781",
        "interpreter": null,
        "licenses": [
          {
            "name": "MPL-2.0",
            "source": "https://github.com/terraform-linters/tflint/blob/v0.66.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "e3acd1d89c735ce6e09108c9277f26076ebeb385c1f77a73c1cbf1826ed626a7",
        "size": 18384871,
        "tool": "tflint",
        "upstream_version": "0.66.0",
        "url": "https://github.com/terraform-linters/tflint/releases/download/v0.66.0/tflint_windows_amd64.zip"
      }
    },
    "tinymist": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o40755",
              "name": "tinymist-aarch64-unknown-linux-musl",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o100755",
              "name": "tinymist-aarch64-unknown-linux-musl/tinymist",
              "size": 71445944
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "tinymist-aarch64-unknown-linux-musl/tinymist",
        "executable_sha256": "7a9e1dfb39fe4e644576ad5e2be8c093e8054346e49ff1e4d2abd888d7445ec6",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/Myriad-Dreamin/tinymist/blob/v0.15.12/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "9dfdd715cfa3e6636ba8e59df445bdbc70a45cdb6710d0ff3d61c4a948912db6",
        "size": 32219558,
        "tool": "tinymist",
        "upstream_version": "0.15.12",
        "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v0.15.12/tinymist-aarch64-unknown-linux-musl.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o40755",
              "name": "tinymist-x86_64-unknown-linux-musl",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o100755",
              "name": "tinymist-x86_64-unknown-linux-musl/tinymist",
              "size": 77539944
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "tinymist-x86_64-unknown-linux-musl/tinymist",
        "executable_sha256": "67f093cc1a6e1846065350656667ff9bc8e3da59cf376ddc0525899d81a5489f",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/Myriad-Dreamin/tinymist/blob/v0.15.12/LICENSE"
          }
        ],
        "linkage": "static-pie",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "bb9c73151dd16864f5bb2c426aa990de424985969bea54b5c4a7d5373cedcab2",
        "size": 33551527,
        "tool": "tinymist",
        "upstream_version": "0.15.12",
        "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v0.15.12/tinymist-x86_64-unknown-linux-musl.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o40755",
              "name": "tinymist-aarch64-apple-darwin",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o100755",
              "name": "tinymist-aarch64-apple-darwin/tinymist",
              "size": 64973648
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "tinymist-aarch64-apple-darwin/tinymist",
        "executable_sha256": "92f1d92e7822be822a054aa29a97b4099439ee907c6676034a5002d572ae2f67",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/Myriad-Dreamin/tinymist/blob/v0.15.12/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "5f77362580b0bfc8a31b47718dfe3f426ce854d59f04030ade398f1926167b06",
        "size": 30842684,
        "tool": "tinymist",
        "upstream_version": "0.15.12",
        "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v0.15.12/tinymist-aarch64-apple-darwin.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o40755",
              "name": "tinymist-x86_64-apple-darwin",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o100755",
              "name": "tinymist-x86_64-apple-darwin/tinymist",
              "size": 71074648
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "tinymist-x86_64-apple-darwin/tinymist",
        "executable_sha256": "1682fa2afbae1a77d8ddad1f4d67a5254d92bbd68004a7c1925693185c0ff928",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/Myriad-Dreamin/tinymist/blob/v0.15.12/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "557a9febd4320b190970ca37b8536e3789c853dcf4b435828c355b3fdb967e9d",
        "size": 32358757,
        "tool": "tinymist",
        "upstream_version": "0.15.12",
        "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v0.15.12/tinymist-x86_64-apple-darwin.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o644",
              "name": "tinymist.exe",
              "size": 58044416
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "tinymist.exe",
        "executable_sha256": "226d9f069041117fd5cbd83babc12d60943246c9c0b0d06e935a52b18a9eacdb",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/Myriad-Dreamin/tinymist/blob/v0.15.12/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "c97b019b99be096000352975fff5ac5e7d6c58c31b63af3712091768f9dec455",
        "size": 28755976,
        "tool": "tinymist",
        "upstream_version": "0.15.12",
        "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v0.15.12/tinymist-aarch64-pc-windows-msvc.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o644",
              "name": "tinymist.exe",
              "size": 64103424
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "tinymist.exe",
        "executable_sha256": "c7a2ad09d2f25f18e09f203deda20de1e086b3134fe70a5d163b720e97524af4",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/Myriad-Dreamin/tinymist/blob/v0.15.12/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "7dfa68a764363bf825871c7d0ea302b6590a33b5b3ae43585e34d04296e987b1",
        "size": 30079432,
        "tool": "tinymist",
        "upstream_version": "0.15.12",
        "url": "https://github.com/Myriad-Dreamin/tinymist/releases/download/v0.15.12/tinymist-x86_64-pc-windows-msvc.zip"
      }
    },
    "tombi": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o100755",
              "name": "tombi-cli-1.11.3-aarch64-unknown-linux-musl/tombi",
              "size": 19602872
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "tombi-cli-1.11.3-aarch64-unknown-linux-musl/tombi",
        "executable_sha256": "79b5899dc84d7817eb1c3a4bb4abda9f181a1d5eeb28d92bb4af1b61c30df8e0",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tombi-toml/tombi/blob/v1.11.3/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "083614471a69e15f147ba68c96fe1e3ea02e8efe38d6bcdb4606b5a37ab8758a",
        "size": 8581518,
        "tool": "tombi",
        "upstream_version": "1.11.3",
        "url": "https://github.com/tombi-toml/tombi/releases/download/v1.11.3/tombi-cli-1.11.3-aarch64-unknown-linux-musl.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o100755",
              "name": "tombi-cli-1.11.3-x86_64-unknown-linux-musl/tombi",
              "size": 23011336
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "tombi-cli-1.11.3-x86_64-unknown-linux-musl/tombi",
        "executable_sha256": "bad332bde2c303fb1e55c16dc724232ea61bb4481726379dd58047a7d2f1a859",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tombi-toml/tombi/blob/v1.11.3/LICENSE"
          }
        ],
        "linkage": "static-pie",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "36672279d05f093455f01fa5a2799a8cc2162a9195cbbb23f0f8d1107d0de497",
        "size": 9354244,
        "tool": "tombi",
        "upstream_version": "1.11.3",
        "url": "https://github.com/tombi-toml/tombi/releases/download/v1.11.3/tombi-cli-1.11.3-x86_64-unknown-linux-musl.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o100755",
              "name": "tombi-cli-1.11.3-aarch64-apple-darwin/tombi",
              "size": 19519664
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "tombi-cli-1.11.3-aarch64-apple-darwin/tombi",
        "executable_sha256": "7dac5df7f24ba43ae72941dc3c059607b52b0ee8ef21cf1347f0ab94ef504685",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tombi-toml/tombi/blob/v1.11.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "4e7daae9197910fe3717d241e5ca85cafd0f7f0ead988056fdd0b2cf2a447600",
        "size": 8347653,
        "tool": "tombi",
        "upstream_version": "1.11.3",
        "url": "https://github.com/tombi-toml/tombi/releases/download/v1.11.3/tombi-cli-1.11.3-aarch64-apple-darwin.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": true,
              "mode": "0o100755",
              "name": "tombi-cli-1.11.3-x86_64-apple-darwin/tombi",
              "size": 21252672
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "tombi-cli-1.11.3-x86_64-apple-darwin/tombi",
        "executable_sha256": "901b8419d148d51bb43fa36f8151133f4f1728e5186d208d63f025f508603c93",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tombi-toml/tombi/blob/v1.11.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "642900713c3cb04adf45264117649e5f4731395b62cbafee8a9a2824fa479684",
        "size": 8982656,
        "tool": "tombi",
        "upstream_version": "1.11.3",
        "url": "https://github.com/tombi-toml/tombi/releases/download/v1.11.3/tombi-cli-1.11.3-x86_64-apple-darwin.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "tombi.exe",
              "size": 23495168
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "tombi.pdb",
              "size": 6631424
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "tombi.exe",
        "executable_sha256": "977be7b3851bb3de3d78768f30217801b5e42dc3f0368f10fb24ff9e95cec4f2",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tombi-toml/tombi/blob/v1.11.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "621bf39b23546ecf9b2b4759f4203d6c5040a40ccd2abe17fa731999de1f81f0",
        "size": 10392885,
        "tool": "tombi",
        "upstream_version": "1.11.3",
        "url": "https://github.com/tombi-toml/tombi/releases/download/v1.11.3/tombi-cli-1.11.3-aarch64-pc-windows-msvc.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "tombi.exe",
              "size": 28526080
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "tombi.pdb",
              "size": 6647808
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "tombi.exe",
        "executable_sha256": "eeb9def760793cf1126fa38108c8cfe2df7ec224c8ec197ac94c4bd7fffd96fa",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/tombi-toml/tombi/blob/v1.11.3/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "b6b2d9e6419216aaa0b8e74a5c81c48335cb193d6eb87f50a7d77468bce10073",
        "size": 11415716,
        "tool": "tombi",
        "upstream_version": "1.11.3",
        "url": "https://github.com/tombi-toml/tombi/releases/download/v1.11.3/tombi-cli-1.11.3-x86_64-pc-windows-msvc.zip"
      }
    },
    "trivy": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 5590
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/asff.tpl",
              "size": 7004
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/gitlab-codequality.tpl",
              "size": 3392
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/gitlab.tpl",
              "size": 3456
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/html.tpl",
              "size": 5056
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/junit.tpl",
              "size": 3132
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "trivy",
              "size": 163184800
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "trivy",
        "executable_sha256": "7844c3851b28470b6d7f0975fa0b3262c5b2272c9a54a91f522801bb8926f51f",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/aquasecurity/trivy/blob/v0.76.2/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "ab9d51f86e6a5fb936f605faff6b593ac51bc378fff4d3e8b9d58358b9c367c3",
        "size": 47437311,
        "tool": "trivy",
        "upstream_version": "0.76.2",
        "url": "https://github.com/aquasecurity/trivy/releases/download/v0.76.2/trivy_0.76.2_Linux-ARM64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 5590
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/asff.tpl",
              "size": 7004
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/gitlab-codequality.tpl",
              "size": 3392
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/gitlab.tpl",
              "size": 3456
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/html.tpl",
              "size": 5056
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/junit.tpl",
              "size": 3132
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "trivy",
              "size": 176386208
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "trivy",
        "executable_sha256": "6a972c69606c7b3ea4c6bdcc6fc9332ea9ad38381624310c1e85cc77345909f3",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/aquasecurity/trivy/blob/v0.76.2/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "bc0fc726e017b8927a62b2d3531d7a84ee01769daf5c99ed866dced54089fdbf",
        "size": 52714130,
        "tool": "trivy",
        "upstream_version": "0.76.2",
        "url": "https://github.com/aquasecurity/trivy/releases/download/v0.76.2/trivy_0.76.2_Linux-64bit.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 5590
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/asff.tpl",
              "size": 7004
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/gitlab-codequality.tpl",
              "size": 3392
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/gitlab.tpl",
              "size": 3456
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/html.tpl",
              "size": 5056
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/junit.tpl",
              "size": 3132
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "trivy",
              "size": 168530818
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "trivy",
        "executable_sha256": "7a15c426f963473a485a4f315e21f8e2c881269d500bf0de35da13a4421fa108",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/aquasecurity/trivy/blob/v0.76.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "ae7ea358326960406b703c77b2ac490190797d80b306b5b50c2a27221da0a5b8",
        "size": 49840394,
        "tool": "trivy",
        "upstream_version": "0.76.2",
        "url": "https://github.com/aquasecurity/trivy/releases/download/v0.76.2/trivy_0.76.2_macOS-ARM64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 5590
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/asff.tpl",
              "size": 7004
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/gitlab-codequality.tpl",
              "size": 3392
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/gitlab.tpl",
              "size": 3456
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/html.tpl",
              "size": 5056
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/junit.tpl",
              "size": 3132
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "trivy",
              "size": 180501536
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "trivy",
        "executable_sha256": "d92df6dbfad2bc30e05e10508d43cdbc43f1e8553285f9d04473a10545f2e928",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/aquasecurity/trivy/blob/v0.76.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "e08bb9ea449ecf66c6bfb03cbb8697c503ff33d35fc585c9747e3eaeb7ed4c7b",
        "size": 53795834,
        "tool": "trivy",
        "upstream_version": "0.76.2",
        "url": "https://github.com/aquasecurity/trivy/releases/download/v0.76.2/trivy_0.76.2_macOS-64bit.tar.gz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 5590
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/asff.tpl",
              "size": 7004
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/gitlab-codequality.tpl",
              "size": 3392
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/gitlab.tpl",
              "size": 3456
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/html.tpl",
              "size": 5056
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "contrib/junit.tpl",
              "size": 3132
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "trivy.exe",
              "size": 179937280
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "trivy.exe",
        "executable_sha256": "dd07adf881a72b54d1a922191d62fa939938df2155be85a727da93b67b24e617",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/aquasecurity/trivy/blob/v0.76.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "691f737a7e5566a673c3a74dab9160552ec32101e953b659e5c77443d16dddb6",
        "size": 53905616,
        "tool": "trivy",
        "upstream_version": "0.76.2",
        "url": "https://github.com/aquasecurity/trivy/releases/download/v0.76.2/trivy_0.76.2_windows-64bit.zip"
      }
    },
    "ty": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.17",
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__init__.py",
              "size": 97
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__main__.py",
              "size": 520
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/_find_ty.py",
              "size": 3192
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/py.typed",
              "size": 1
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ty-0.0.100.data/scripts/ty",
              "size": 28992040
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/METADATA",
              "size": 7379
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/WHEEL",
              "size": 143
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/licenses/LICENSE",
              "size": 1077
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/sboms/ty.cyclonedx.json",
              "size": 379843
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/RECORD",
              "size": 757
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "ty-0.0.100.data/scripts/ty",
        "executable_sha256": "bf213365fb082af8b8e980ed02a00fe63134a95cc3228f0175f10ecfb68d4a5a",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ty/blob/0.0.100/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "1e85f94c680722635e07e24949faf2c52b62139e721ba724981801ac47ab6e67",
        "size": 14317038,
        "tool": "ty",
        "upstream_version": "0.0.100",
        "url": "https://files.pythonhosted.org/packages/4b/45/ad4c8b88eacdb0e09590dbb90ca15b3eeebdaf91bfbfae265a00cad6608c/ty-0.0.100-py3-none-manylinux_2_17_aarch64.manylinux2014_aarch64.whl"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "2.6.32",
          "libc": "2.17",
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__init__.py",
              "size": 97
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__main__.py",
              "size": 520
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/_find_ty.py",
              "size": 3192
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/py.typed",
              "size": 1
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ty-0.0.100.data/scripts/ty",
              "size": 38147760
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/METADATA",
              "size": 7379
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/WHEEL",
              "size": 141
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/licenses/LICENSE",
              "size": 1077
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/sboms/ty.cyclonedx.json",
              "size": 381015
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/RECORD",
              "size": 757
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ty-0.0.100.data/scripts/ty",
        "executable_sha256": "fcf4194f6e269e52f73129031d48ae3e4b2ad0fc5eff1feb4e6215835855579d",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ty/blob/0.0.100/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0",
          "librt.so.1"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "e23076fd67dc5c740a5cd292f3bbc10b82127dd01df3cb559e12b3144ceef72d",
        "size": 16749475,
        "tool": "ty",
        "upstream_version": "0.0.100",
        "url": "https://files.pythonhosted.org/packages/b8/56/02b46b2a5f78f6edbd29afde54fce4461dd6462f901974deac0c9c1a987b/ty-0.0.100-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__init__.py",
              "size": 97
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__main__.py",
              "size": 520
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/_find_ty.py",
              "size": 3192
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/py.typed",
              "size": 1
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ty-0.0.100.data/scripts/ty",
              "size": 27754928
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/METADATA",
              "size": 7379
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/WHEEL",
              "size": 102
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/licenses/LICENSE",
              "size": 1077
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/sboms/ty.cyclonedx.json",
              "size": 378563
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/RECORD",
              "size": 757
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "ty-0.0.100.data/scripts/ty",
        "executable_sha256": "43c2a856896a4072cefe711555ed27e3b314d68efb0fe108e6eb513f007be725",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ty/blob/0.0.100/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "c45a02b8d11675f009124ee082b070204e5c57721acb3b44b0567721db3710d5",
        "size": 13437855,
        "tool": "ty",
        "upstream_version": "0.0.100",
        "url": "https://files.pythonhosted.org/packages/57/3f/7a6790546398fdf4d2dcd2c496a9f229c018f9a72f8e95120432ee85609c/ty-0.0.100-py3-none-macosx_11_0_arm64.whl"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__init__.py",
              "size": 97
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__main__.py",
              "size": 520
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/_find_ty.py",
              "size": 3192
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/py.typed",
              "size": 1
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ty-0.0.100.data/scripts/ty",
              "size": 31065872
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/METADATA",
              "size": 7379
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/WHEEL",
              "size": 104
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/licenses/LICENSE",
              "size": 1077
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/sboms/ty.cyclonedx.json",
              "size": 379735
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/RECORD",
              "size": 757
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ty-0.0.100.data/scripts/ty",
        "executable_sha256": "20ea2cc0281e31ccbe1af21f5bab43c3286a2bea8ee2ad3486a57e76739861ef",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ty/blob/0.0.100/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "de874a1cef7bc54b2f162a82e3f8a066c6356204df0f44e31c4f84e0a0f46fdc",
        "size": 14482351,
        "tool": "ty",
        "upstream_version": "0.0.100",
        "url": "https://files.pythonhosted.org/packages/c5/a1/9bb8d1c79d46257289299d42c5e1719527eb99624bd1ce07ebb775f78e6a/ty-0.0.100-py3-none-macosx_10_12_x86_64.whl"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__init__.py",
              "size": 97
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__main__.py",
              "size": 520
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/_find_ty.py",
              "size": 3192
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/py.typed",
              "size": 1
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ty-0.0.100.data/scripts/ty.exe",
              "size": 32229680
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/METADATA",
              "size": 7502
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/WHEEL",
              "size": 94
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/licenses/LICENSE",
              "size": 1077
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/sboms/ty.cyclonedx.json",
              "size": 380436
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/RECORD",
              "size": 760
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "ty-0.0.100.data/scripts/ty.exe",
        "executable_sha256": "fd364d8e03bf4e920316f72e086b7414ff6d1ac6fed938bca14eb3266a26ec07",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ty/blob/0.0.100/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "e5ef15fae8544582d03c78b5287abd18eac78e5f21dff80b5febb2e038e97205",
        "size": 13909648,
        "tool": "ty",
        "upstream_version": "0.0.100",
        "url": "https://files.pythonhosted.org/packages/5f/d5/5c46cefc47f3c18c09caf5a370eb9a70945d9f86fd79ac6e0a5e40180fe4/ty-0.0.100-py3-none-win_arm64.whl"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__init__.py",
              "size": 97
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/__main__.py",
              "size": 520
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/_find_ty.py",
              "size": 3192
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty/py.typed",
              "size": 1
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "ty-0.0.100.data/scripts/ty.exe",
              "size": 34061104
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/METADATA",
              "size": 7502
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/WHEEL",
              "size": 94
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/licenses/LICENSE",
              "size": 1077
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/sboms/ty.cyclonedx.json",
              "size": 381598
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "ty-0.0.100.dist-info/RECORD",
              "size": 760
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "ty-0.0.100.data/scripts/ty.exe",
        "executable_sha256": "ae28a9f62cbe03798b04c3a4790b4a1f24543811d492c20cc5580952c75f6367",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/ty/blob/0.0.100/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "01c230d3046f0d5e8ab6e1def4131aab21659a1d290cc88b39b4fde04bfad0c0",
        "size": 14440120,
        "tool": "ty",
        "upstream_version": "0.0.100",
        "url": "https://files.pythonhosted.org/packages/3b/35/2becc700b2384a2d0b373626ed59c6706d2089888a14721199dba1aa3094/ty-0.0.100-py3-none-win_amd64.whl"
      }
    },
    "typos": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": ".",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "./typos",
              "size": 30948024
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./LICENSE-MIT",
              "size": 1062
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./README.md",
              "size": 6636
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "./doc",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/github-action.md",
              "size": 2695
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/design.md",
              "size": 2687
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/CHANGELOG.md",
              "size": 53742
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/reference.md",
              "size": 5662
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/screenshot.png",
              "size": 49335
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/pre-commit.md",
              "size": 839
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/comparison.md",
              "size": 3283
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./LICENSE-APACHE",
              "size": 11349
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "typos",
        "executable_sha256": "b67d33bb9a642ac1936a0a8db93c33962b47127e094c803ff4fa133924e63229",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-MIT"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "3c82c3e97aafdd686fbb3f8c7b82bca3a870d21a0bcadd41babd37e84cc2f2df",
        "size": 7220945,
        "tool": "typos",
        "upstream_version": "1.52.1",
        "url": "https://github.com/crate-ci/typos/releases/download/v1.52.1/typos-v1.52.1-aarch64-unknown-linux-musl.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": ".",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "./doc",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/design.md",
              "size": 2687
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/screenshot.png",
              "size": 49335
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/pre-commit.md",
              "size": 839
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/CHANGELOG.md",
              "size": 53742
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/reference.md",
              "size": 5662
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/github-action.md",
              "size": 2695
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/comparison.md",
              "size": 3283
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./LICENSE-MIT",
              "size": 1062
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./README.md",
              "size": 6636
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./LICENSE-APACHE",
              "size": 11349
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "./typos",
              "size": 33752568
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "typos",
        "executable_sha256": "6fe9ca1e0d9dbc67059ffb15d3ace6be216ff8181f59a8b03fd549598b5f8aba",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-MIT"
          }
        ],
        "linkage": "static-pie",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "c034dbec8797cfa0c4548b3726c1eebbafcf703b8a17f15a961b037788eebcdd",
        "size": 8283099,
        "tool": "typos",
        "upstream_version": "1.52.1",
        "url": "https://github.com/crate-ci/typos/releases/download/v1.52.1/typos-v1.52.1-x86_64-unknown-linux-musl.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": ".",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./LICENSE-APACHE",
              "size": 11349
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "./typos",
              "size": 11562440
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./README.md",
              "size": 6636
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "./doc",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./LICENSE-MIT",
              "size": 1062
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/reference.md",
              "size": 5662
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/comparison.md",
              "size": 3283
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/CHANGELOG.md",
              "size": 53742
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/screenshot.png",
              "size": 49335
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/github-action.md",
              "size": 2695
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/pre-commit.md",
              "size": 839
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/design.md",
              "size": 2687
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "typos",
        "executable_sha256": "1d97af21e8d475c27f4a4183c1ee8132b89eefd6ea27c7923628bd8ba3107b2f",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-MIT"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "e342c1ec32ea6f60a8b557cd75f30e7c604745131754acff295402a0a3d43263",
        "size": 3361209,
        "tool": "typos",
        "upstream_version": "1.52.1",
        "url": "https://github.com/crate-ci/typos/releases/download/v1.52.1/typos-v1.52.1-aarch64-apple-darwin.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": ".",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./LICENSE-APACHE",
              "size": 11349
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "./typos",
              "size": 12091536
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./README.md",
              "size": 6636
            },
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "./doc",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./LICENSE-MIT",
              "size": 1062
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/reference.md",
              "size": 5662
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/comparison.md",
              "size": 3283
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/CHANGELOG.md",
              "size": 53742
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/screenshot.png",
              "size": 49335
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/github-action.md",
              "size": 2695
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/pre-commit.md",
              "size": 839
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "./doc/design.md",
              "size": 2687
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "typos",
        "executable_sha256": "09cbebd32044108ac5c3b439a87a052bc0b2918d3388913a9723fa99c397a68b",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-MIT"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "dbca3612fc20dd711829d3e45f948a9faf8902a681a1d056184a7e81b756ca98",
        "size": 3473564,
        "tool": "typos",
        "upstream_version": "1.52.1",
        "url": "https://github.com/crate-ci/typos/releases/download/v1.52.1/typos-v1.52.1-x86_64-apple-darwin.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/CHANGELOG.md",
              "size": 55926
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/comparison.md",
              "size": 3321
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/design.md",
              "size": 2752
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/github-action.md",
              "size": 2780
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/pre-commit.md",
              "size": 865
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/reference.md",
              "size": 5928
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/screenshot.png",
              "size": 49335
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "LICENSE-APACHE",
              "size": 11551
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "LICENSE-MIT",
              "size": 1081
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "README.md",
              "size": 6827
            },
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "typos.exe",
              "size": 10278400
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "typos.exe",
        "executable_sha256": "654acc297169ed35fe6a48925817a3802f8b2332dab82197cdfb1befe3cf43ed",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-MIT"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "0d7f8352eec68885522c6cfa0c24f6294816d83fda14efab7876f3c5a286dd5e",
        "size": 3091135,
        "tool": "typos",
        "upstream_version": "1.52.1",
        "url": "https://github.com/crate-ci/typos/releases/download/v1.52.1/typos-v1.52.1-aarch64-pc-windows-msvc.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/CHANGELOG.md",
              "size": 55926
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/comparison.md",
              "size": 3321
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/design.md",
              "size": 2752
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/github-action.md",
              "size": 2780
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/pre-commit.md",
              "size": 865
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/reference.md",
              "size": 5928
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "doc/screenshot.png",
              "size": 49335
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "LICENSE-APACHE",
              "size": 11551
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "LICENSE-MIT",
              "size": 1081
            },
            {
              "is_executable": false,
              "mode": "0o0",
              "name": "README.md",
              "size": 6827
            },
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "typos.exe",
              "size": 10930176
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "typos.exe",
        "executable_sha256": "0db30346b47c127a73b8840a844d29ec128f355f6ba93a9de5415dc4768901d5",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-APACHE"
          },
          {
            "name": "MIT",
            "source": "https://github.com/crate-ci/typos/blob/v1.52.1/LICENSE-MIT"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "adb3ac98b0ca8964a23b984c786c2116a25b3665e070f2a4f8156e2d6d4df2e3",
        "size": 3261157,
        "tool": "typos",
        "upstream_version": "1.52.1",
        "url": "https://github.com/crate-ci/typos/releases/download/v1.52.1/typos-v1.52.1-x86_64-pc-windows-msvc.zip"
      }
    },
    "typstyle": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.34",
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "typstyle-aarch64-unknown-linux-gnu",
        "executable_sha256": "4021f09180d04b804abfd6f5def3b09a0c63ecbb4d40e0d9b4ddd98e7b388f12",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/typstyle-rs/typstyle/blob/v0.15.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libgcc_s.so.1"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "4021f09180d04b804abfd6f5def3b09a0c63ecbb4d40e0d9b4ddd98e7b388f12",
        "size": 2495336,
        "tool": "typstyle",
        "upstream_version": "0.15.2",
        "url": "https://github.com/typstyle-rs/typstyle/releases/download/v0.15.2/typstyle-aarch64-unknown-linux-gnu"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.34",
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "typstyle-x86_64-unknown-linux-gnu",
        "executable_sha256": "ea790059cd05016a6f4282386ab7b4fc92f83faa0f5126d8216df2562d7596fd",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/typstyle-rs/typstyle/blob/v0.15.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "ld-linux-x86-64.so.2",
          "libc.so.6",
          "libgcc_s.so.1"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "ea790059cd05016a6f4282386ab7b4fc92f83faa0f5126d8216df2562d7596fd",
        "size": 2563416,
        "tool": "typstyle",
        "upstream_version": "0.15.2",
        "url": "https://github.com/typstyle-rs/typstyle/releases/download/v0.15.2/typstyle-x86_64-unknown-linux-gnu"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "typstyle-aarch64-apple-darwin",
        "executable_sha256": "b3f7d55bf06f2b190a05ade3357ed62206aef5dabf12d205d158bc2bb203c975",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/typstyle-rs/typstyle/blob/v0.15.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "b3f7d55bf06f2b190a05ade3357ed62206aef5dabf12d205d158bc2bb203c975",
        "size": 2547816,
        "tool": "typstyle",
        "upstream_version": "0.15.2",
        "url": "https://github.com/typstyle-rs/typstyle/releases/download/v0.15.2/typstyle-aarch64-apple-darwin"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "typstyle-x86_64-apple-darwin",
        "executable_sha256": "8a02e72953d2ff183fed7753b8a19e2c372fbbcff49266d2b8fd703577ed5f89",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/typstyle-rs/typstyle/blob/v0.15.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "8a02e72953d2ff183fed7753b8a19e2c372fbbcff49266d2b8fd703577ed5f89",
        "size": 2607408,
        "tool": "typstyle",
        "upstream_version": "0.15.2",
        "url": "https://github.com/typstyle-rs/typstyle/releases/download/v0.15.2/typstyle-x86_64-apple-darwin"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "typstyle-aarch64-pc-windows-msvc.exe",
        "executable_sha256": "5eb62b46d1651cbcb8d504703995d07a02e7f9d57ade089de3988ae9246f5d24",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/typstyle-rs/typstyle/blob/v0.15.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "5eb62b46d1651cbcb8d504703995d07a02e7f9d57ade089de3988ae9246f5d24",
        "size": 1694720,
        "tool": "typstyle",
        "upstream_version": "0.15.2",
        "url": "https://github.com/typstyle-rs/typstyle/releases/download/v0.15.2/typstyle-aarch64-pc-windows-msvc.exe"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "none"
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "typstyle-x86_64-pc-windows-msvc.exe",
        "executable_sha256": "ec620da653e620968020768443bbe51acc96c65aa3fc15cd9f3a7610f2fbf782",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/typstyle-rs/typstyle/blob/v0.15.2/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "ec620da653e620968020768443bbe51acc96c65aa3fc15cd9f3a7610f2fbf782",
        "size": 1914368,
        "tool": "typstyle",
        "upstream_version": "0.15.2",
        "url": "https://github.com/typstyle-rs/typstyle/releases/download/v0.15.2/typstyle-x86_64-pc-windows-msvc.exe"
      }
    },
    "uv": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.28",
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "uv-aarch64-unknown-linux-gnu",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "uv-aarch64-unknown-linux-gnu/uv",
              "size": 31924696
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "uv-aarch64-unknown-linux-gnu/uvx",
              "size": 297088
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "uv-aarch64-unknown-linux-gnu/uv",
        "executable_sha256": "553b3a3a31484ef9e4f220085ca672cc71c851f92a92d984646a9d1c814b02c3",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "71279f8d3c67241e807b9d8db872d1bf541579fb9f08b7d1eb1682196d1e57dc",
        "size": 15896996,
        "tool": "uv",
        "upstream_version": "0.13.7",
        "url": "https://github.com/astral-sh/uv/releases/download/0.13.7/uv-aarch64-unknown-linux-gnu.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "2.6.32",
          "libc": "2.17",
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "uv-x86_64-unknown-linux-gnu",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "uv-x86_64-unknown-linux-gnu/uv",
              "size": 37512936
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "uv-x86_64-unknown-linux-gnu/uvx",
              "size": 330440
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "uv-x86_64-unknown-linux-gnu/uv",
        "executable_sha256": "4b5e59bc557ff2cd70934beb59d0eaa92820702853d49f0066b50aa11a8f0c52",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0",
          "librt.so.1"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "c5221ff41b7892bfc223543883600125f6a47fe845093e0f5bdff4f359196d83",
        "size": 16671812,
        "tool": "uv",
        "upstream_version": "0.13.7",
        "url": "https://github.com/astral-sh/uv/releases/download/0.13.7/uv-x86_64-unknown-linux-gnu.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "uv-aarch64-apple-darwin",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "uv-aarch64-apple-darwin/uvx",
              "size": 334512
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "uv-aarch64-apple-darwin/uv",
              "size": 27864912
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "uv-aarch64-apple-darwin/uv",
        "executable_sha256": "0f333833a6d011710d3edc0e45b55d3d934aef15bb83a25b29848c241ac513b4",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "81b811b57e4624df7ed3aac148e0359100d9962f3d9dce00aec533dc2e086731",
        "size": 14347867,
        "tool": "uv",
        "upstream_version": "0.13.7",
        "url": "https://github.com/astral-sh/uv/releases/download/0.13.7/uv-aarch64-apple-darwin.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "uv-x86_64-apple-darwin",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "uv-x86_64-apple-darwin/uvx",
              "size": 344160
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "uv-x86_64-apple-darwin/uv",
              "size": 38143840
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "uv-x86_64-apple-darwin/uv",
        "executable_sha256": "b345904c70c5bb715cda5a58cb74b6c53158346e806258e270a774fdaa3d7739",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "20c47e4c1f630b8abaff8c291fa9b9aa300fef92c4fbff95adf198b55287cda7",
        "size": 17026382,
        "tool": "uv",
        "upstream_version": "0.13.7",
        "url": "https://github.com/astral-sh/uv/releases/download/0.13.7/uv-x86_64-apple-darwin.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "uv.exe",
              "size": 30741296
            },
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "uvw.exe",
              "size": 331568
            },
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "uvx.exe",
              "size": 330544
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "uv.exe",
        "executable_sha256": "b1633856a68112cbfd9e81225066c986fecac4355bba4623eafd20d95f29b56f",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "505d9e65e7692bac3ddf98c66754aa26c5050c409c184af30a881a0a72cc85e3",
        "size": 15538425,
        "tool": "uv",
        "upstream_version": "0.13.7",
        "url": "https://github.com/astral-sh/uv/releases/download/0.13.7/uv-aarch64-pc-windows-msvc.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "uv.exe",
              "size": 31803184
            },
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "uvw.exe",
              "size": 346416
            },
            {
              "is_executable": true,
              "mode": "0o0",
              "name": "uvx.exe",
              "size": 345392
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "uv.exe",
        "executable_sha256": "1791d7a9ed5b6df13ccf80f102e025c333010d96326b4ff0262aa3b578835c5a",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-MIT"
          },
          {
            "name": "Apache-2.0",
            "source": "https://github.com/astral-sh/uv/blob/0.13.7/LICENSE-APACHE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "0cdc5b38fe5a8168ed6a25814f5ba43c21d313dd3187314fccb37b7cec46e021",
        "size": 15236317,
        "tool": "uv",
        "upstream_version": "0.13.7",
        "url": "https://github.com/astral-sh/uv/releases/download/0.13.7/uv-x86_64-pc-windows-msvc.zip"
      }
    },
    "vale": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.17",
          "libstdcxx": "3.4"
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1068
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 9665
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "vale",
              "size": 54875552
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "vale",
        "executable_sha256": "5607e63b62c6f4577e2c16f44e05c93db9307ea96b2139a6390688fcbf3886fc",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/vale-cli/vale/blob/v3.26.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libgcc_s.so.1",
          "libpthread.so.0",
          "libresolv.so.2",
          "libstdc++.so.6"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "3154179f4611140c9af54a8b3bc6a90bc02b73fe6c1f635369604dde0490406d",
        "size": 12333598,
        "tool": "vale",
        "upstream_version": "3.26.0",
        "url": "https://github.com/vale-cli/vale/releases/download/v3.26.0/vale_3.26.0_Linux_arm64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.17",
          "libstdcxx": "3.4"
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1068
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 9665
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "vale",
              "size": 56043456
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "vale",
        "executable_sha256": "5b9c11248539c96e416cf348f7d63fca87ebe369de1cf124e3bed9b5d3863378",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/vale-cli/vale/blob/v3.26.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libgcc_s.so.1",
          "libpthread.so.0",
          "libresolv.so.2",
          "libstdc++.so.6"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "22aa69a556558e4a9dfc63c17030777383d8d3c48dcdfad655fa98e839d666ed",
        "size": 13090539,
        "tool": "vale",
        "upstream_version": "3.26.0",
        "url": "https://github.com/vale-cli/vale/releases/download/v3.26.0/vale_3.26.0_Linux_64-bit.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1068
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 9665
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "vale",
              "size": 55450194
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "vale",
        "executable_sha256": "ebaab47b28ea7ecba0d9eb704c9ec6e303d981ad436882ef640a3aaa051a1dfe",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/vale-cli/vale/blob/v3.26.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "a6c3370f53bad93086c6b85f3163676e44e08049d69743afdcc13f3aab5b7482",
        "size": 12746461,
        "tool": "vale",
        "upstream_version": "3.26.0",
        "url": "https://github.com/vale-cli/vale/releases/download/v3.26.0/vale_3.26.0_macOS_arm64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1068
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 9665
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "vale",
              "size": 56105968
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "vale",
        "executable_sha256": "1b3e123a0aad3474a40a9186d4cd143cae218cf6e84570c66f882dd8c1a4e8f0",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/vale-cli/vale/blob/v3.26.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "df42b317be6ece6a6a70d06b952deec581d047046eb93ea4632f58da56a86ff9",
        "size": 13078860,
        "tool": "vale",
        "upstream_version": "3.26.0",
        "url": "https://github.com/vale-cli/vale/releases/download/v3.26.0/vale_3.26.0_macOS_64-bit.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1068
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 9665
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "vale.exe",
              "size": 55569920
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "vale.exe",
        "executable_sha256": "bc49f47031980cc2a829cacb594304fa420bf943dfd8ca7c412b33b74f0ca38e",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/vale-cli/vale/blob/v3.26.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "673b27eea6e70ad25f99c5687b63c987a72a5ceadc6c9e730da50df6ba1fb022",
        "size": 12511016,
        "tool": "vale",
        "upstream_version": "3.26.0",
        "url": "https://github.com/vale-cli/vale/releases/download/v3.26.0/vale_3.26.0_Windows_arm64.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 1068
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 9665
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "vale.exe",
              "size": 56791040
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "vale.exe",
        "executable_sha256": "a4e0b17ea31fb61f3117f3171af502ff95f3467ca60d7097e6aa909928078c30",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/vale-cli/vale/blob/v3.26.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "c42f4b413aa29b6b36fa4e3ac0c18322588a54ac860db4c84b8255997f7d1ec2",
        "size": 13364281,
        "tool": "vale",
        "upstream_version": "3.26.0",
        "url": "https://github.com/vale-cli/vale/releases/download/v3.26.0/vale_3.26.0_Windows_64-bit.zip"
      }
    },
    "wasmtime": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "3.7.0",
          "libc": "2.18",
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.xz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-aarch64-linux",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-aarch64-linux/wasmtime-min",
              "size": 3372504
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-aarch64-linux/README.md",
              "size": 7674
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-aarch64-linux/wasmtime",
              "size": 66469904
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-aarch64-linux/LICENSE",
              "size": 12243
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "wasmtime-v50.0.5-aarch64-linux/wasmtime",
        "executable_sha256": "e8c4b73ea86531be60eb9ddc959182b2832cbc61d52b8f702bb7bc764d097490",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "Apache-2.0 WITH LLVM-exception",
            "source": "https://github.com/bytecodealliance/wasmtime/blob/v50.0.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "ld-linux-aarch64.so.1",
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "ad5dae562d7463387d55d68222604c8e3f36f8aa3496d8f9d032dabd46059c57",
        "size": 10767200,
        "tool": "wasmtime",
        "upstream_version": "50.0.5",
        "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v50.0.5/wasmtime-v50.0.5-aarch64-linux.tar.xz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.28",
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.xz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-x86_64-linux",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-x86_64-linux/wasmtime-min",
              "size": 3308312
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-x86_64-linux/README.md",
              "size": 7674
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-x86_64-linux/wasmtime",
              "size": 67436640
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-x86_64-linux/LICENSE",
              "size": 12243
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "wasmtime-v50.0.5-x86_64-linux/wasmtime",
        "executable_sha256": "70358d6dcc1a9fa3750bf882c27ef4436a5196b6551d2d98d59c2eb9e9bef0a4",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "Apache-2.0 WITH LLVM-exception",
            "source": "https://github.com/bytecodealliance/wasmtime/blob/v50.0.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "ld-linux-x86-64.so.2",
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "867b5220e10a53ede88101008873b8c3904cd17e09190b564e97bd83e1550d8d",
        "size": 11578308,
        "tool": "wasmtime",
        "upstream_version": "50.0.5",
        "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v50.0.5/wasmtime-v50.0.5-x86_64-linux.tar.xz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.xz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-aarch64-macos",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-aarch64-macos/wasmtime-min",
              "size": 2790592
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-aarch64-macos/README.md",
              "size": 7674
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-aarch64-macos/wasmtime",
              "size": 56377184
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-aarch64-macos/LICENSE",
              "size": 12243
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "wasmtime-v50.0.5-aarch64-macos/wasmtime",
        "executable_sha256": "3784d26396d48bd6c52dcf07cb9d0d857e56702f2aa6632f5d06e59abdcd86cb",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0 WITH LLVM-exception",
            "source": "https://github.com/bytecodealliance/wasmtime/blob/v50.0.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "5f277605d254c4592847412eb0d48ddc33e9b098508d9308c745d962874ccb5c",
        "size": 9457836,
        "tool": "wasmtime",
        "upstream_version": "50.0.5",
        "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v50.0.5/wasmtime-v50.0.5-aarch64-macos.tar.xz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.xz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-x86_64-macos",
              "size": 0
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-x86_64-macos/wasmtime-min",
              "size": 2974824
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-x86_64-macos/README.md",
              "size": 7674
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-x86_64-macos/wasmtime",
              "size": 59907392
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-x86_64-macos/LICENSE",
              "size": 12243
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "wasmtime-v50.0.5-x86_64-macos/wasmtime",
        "executable_sha256": "980d0c012a1b61c5839646a1efb97724bad14de6beab315e933e2842d9ab9b31",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0 WITH LLVM-exception",
            "source": "https://github.com/bytecodealliance/wasmtime/blob/v50.0.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "d6d008feeef8ceb2fd879fd34aef328411d41f69b328fc586c407e8545dcebfc",
        "size": 10731264,
        "tool": "wasmtime",
        "upstream_version": "50.0.5",
        "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v50.0.5/wasmtime-v50.0.5-x86_64-macos.tar.xz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-aarch64-windows/",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-aarch64-windows/LICENSE",
              "size": 12243
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-aarch64-windows/README.md",
              "size": 7674
            },
            {
              "is_executable": true,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-aarch64-windows/wasmtime-min.exe",
              "size": 1856512
            },
            {
              "is_executable": true,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-aarch64-windows/wasmtime.exe",
              "size": 35001344
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "wasmtime-v50.0.5-aarch64-windows/wasmtime.exe",
        "executable_sha256": "bd25f37e3202fcbbdfba412c42589fc3589112defb623850e8967481bd33b374",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0 WITH LLVM-exception",
            "source": "https://github.com/bytecodealliance/wasmtime/blob/v50.0.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "8762c2f2450e4b21034130f158b2ad0a569d57451173f2b732b56257df202e64",
        "size": 12039530,
        "tool": "wasmtime",
        "upstream_version": "50.0.5",
        "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v50.0.5/wasmtime-v50.0.5-aarch64-windows.zip"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": false,
              "mode": "0o755",
              "name": "wasmtime-v50.0.5-x86_64-windows/",
              "size": 0
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-x86_64-windows/LICENSE",
              "size": 12243
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-x86_64-windows/README.md",
              "size": 7674
            },
            {
              "is_executable": true,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-x86_64-windows/wasmtime-min.exe",
              "size": 2022912
            },
            {
              "is_executable": true,
              "mode": "0o644",
              "name": "wasmtime-v50.0.5-x86_64-windows/wasmtime.exe",
              "size": 39531520
            }
          ]
        },
        "checksum_source": "maintainer-established byte identity (upstream publishes no asset digests)",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "wasmtime-v50.0.5-x86_64-windows/wasmtime.exe",
        "executable_sha256": "386e6d2be8804560c2d4fa65d0fbedf565d5bd7a98bdc3517968ddb29d899332",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0 WITH LLVM-exception",
            "source": "https://github.com/bytecodealliance/wasmtime/blob/v50.0.5/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "8b576915ba7ad4dda44ecb9dbba85de86a1c5c2f30f879d5d3324eb8949469e4",
        "size": 13163485,
        "tool": "wasmtime",
        "upstream_version": "50.0.5",
        "url": "https://github.com/bytecodealliance/wasmtime/releases/download/v50.0.5/wasmtime-v50.0.5-x86_64-windows.zip"
      }
    },
    "yamlfmt": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4824
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "yamlfmt",
              "size": 4522168
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "yamlfmt",
        "executable_sha256": "3c38815a616836c6b1e4586d296e5164ddd8b5385ee3c4874bc52f6b8a9ce652",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/yamlfmt/blob/v0.21.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "5b2689c963b177271330c5ce8ca7396751107e5a826be46f03d2cb9b6f0c7784",
        "size": 1779507,
        "tool": "yamlfmt",
        "upstream_version": "0.21.0",
        "url": "https://github.com/google/yamlfmt/releases/download/v0.21.0/yamlfmt_0.21.0_Linux_arm64.tar.gz"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4824
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "yamlfmt",
              "size": 4739256
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "yamlfmt",
        "executable_sha256": "8ad8d3c66ed3cda32835218f19e07ffdc1d039bdcd8d22ab9a5c34c693edef70",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/yamlfmt/blob/v0.21.0/LICENSE"
          }
        ],
        "linkage": "static",
        "needed_shared_libraries": [],
        "os": "linux",
        "runtime_files": [],
        "sha256": "1f300d9257b232bb3b541d7fb1b0e6b3c121bcbab381c86cd38cb8722be8a566",
        "size": 1950843,
        "tool": "yamlfmt",
        "upstream_version": "0.21.0",
        "url": "https://github.com/google/yamlfmt/releases/download/v0.21.0/yamlfmt_0.21.0_Linux_x86_64.tar.gz"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4824
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "yamlfmt",
              "size": 4592978
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "yamlfmt",
        "executable_sha256": "20c76f7e84039db1a2059d23d50b13287de5d02913e4c977283b7027c8b1e5c3",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/yamlfmt/blob/v0.21.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "4b417ecb94339d57e4c122ecc948c1a00fe328b5853266de9806e652a92858fa",
        "size": 1848266,
        "tool": "yamlfmt",
        "upstream_version": "0.21.0",
        "url": "https://github.com/google/yamlfmt/releases/download/v0.21.0/yamlfmt_0.21.0_Darwin_arm64.tar.gz"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4824
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "yamlfmt",
              "size": 4843744
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "yamlfmt",
        "executable_sha256": "ffdb072de397a91306eb1989471ae9dbd7c5d3160e988e1cabd6fb4eb4120c26",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/yamlfmt/blob/v0.21.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "060e943bcb8583c456810eb1ff4721b4f46c4a0c1a4432449d5dc3bbfe29a22b",
        "size": 1981244,
        "tool": "yamlfmt",
        "upstream_version": "0.21.0",
        "url": "https://github.com/google/yamlfmt/releases/download/v0.21.0/yamlfmt_0.21.0_Darwin_x86_64.tar.gz"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4824
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "yamlfmt.exe",
              "size": 4553728
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "yamlfmt.exe",
        "executable_sha256": "b9872f82cb12794a61bfbd9fc01035e3fa28eea4bd783e1581ad2199870e31ca",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/yamlfmt/blob/v0.21.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "c1e64d1c72ca8986bc5b8c8edd4ec89f0627804e7e08f8de9f4b484cb5cad897",
        "size": 1818720,
        "tool": "yamlfmt",
        "upstream_version": "0.21.0",
        "url": "https://github.com/google/yamlfmt/releases/download/v0.21.0/yamlfmt_0.21.0_Windows_arm64.tar.gz"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "tar.gz",
          "members": [
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "LICENSE",
              "size": 11357
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "README.md",
              "size": 4824
            },
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "yamlfmt.exe",
              "size": 4911104
            }
          ]
        },
        "checksum_source": "upstream published checksums file",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "yamlfmt.exe",
        "executable_sha256": "24e901b6b37084da07f5ca09458d1b9d40e40cd950985dcb42aeeb72f9e9e549",
        "interpreter": null,
        "licenses": [
          {
            "name": "Apache-2.0",
            "source": "https://github.com/google/yamlfmt/blob/v0.21.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "07f80ce5d741eb4b0a9380ac78a19c7cb5bd44e2a9a47a5a04839e3ba54dd463",
        "size": 2015541,
        "tool": "yamlfmt",
        "upstream_version": "0.21.0",
        "url": "https://github.com/google/yamlfmt/releases/download/v0.21.0/yamlfmt_0.21.0_Windows_x86_64.tar.gz"
      }
    },
    "zizmor": {
      "linux_arm64": {
        "abi_floor": {
          "kernel": "4.10.17",
          "libc": "2.18",
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "zizmor-1.32.0.data/scripts/zizmor",
              "size": 25536648
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/METADATA",
              "size": 5305
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/WHEEL",
              "size": 107
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/licenses/LICENSE",
              "size": 1109
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/sboms/zizmor.cyclonedx.json",
              "size": 399724
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/RECORD",
              "size": 508
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "zizmor-1.32.0.data/scripts/zizmor",
        "executable_sha256": "03d29314c3e35e94cc83ba5342e88bb785032507bcdc3a7b002ef6ffa487f4da",
        "interpreter": "/lib/ld-linux-aarch64.so.1",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/zizmorcore/zizmor/blob/v1.32.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "0cdd38fca6eb34ceb567548548d706332e3535ea66894b9168c048e03207b68c",
        "size": 9319662,
        "tool": "zizmor",
        "upstream_version": "1.32.0",
        "url": "https://files.pythonhosted.org/packages/be/18/8d66db6e98c89f5d647236e282062d8ccc73f7ba759f7ef8dd6204683518/zizmor-1.32.0-py3-none-manylinux_2_24_aarch64.whl"
      },
      "linux_x86_64": {
        "abi_floor": {
          "kernel": "3.2.0",
          "libc": "2.28",
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "zizmor-1.32.0.data/scripts/zizmor",
              "size": 27523440
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/METADATA",
              "size": 5305
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/WHEEL",
              "size": 106
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/licenses/LICENSE",
              "size": 1109
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/sboms/zizmor.cyclonedx.json",
              "size": 400711
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/RECORD",
              "size": 508
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "zizmor-1.32.0.data/scripts/zizmor",
        "executable_sha256": "5df116b420498d37362848d030f870f9804ea7fc289c3680de184cab3c276f67",
        "interpreter": "/lib64/ld-linux-x86-64.so.2",
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/zizmorcore/zizmor/blob/v1.32.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [
          "libc.so.6",
          "libdl.so.2",
          "libgcc_s.so.1",
          "libm.so.6",
          "libpthread.so.0"
        ],
        "os": "linux",
        "runtime_files": [],
        "sha256": "84a6acb975accc13408786a2bd274b572537ca19c933ebbc13e78f3988562071",
        "size": 9722222,
        "tool": "zizmor",
        "upstream_version": "1.32.0",
        "url": "https://files.pythonhosted.org/packages/6f/b2/45f4fcb6f428e774750709ecf5320ba6d96393c03b941d9f37a4586f6924/zizmor-1.32.0-py3-none-manylinux_2_28_x86_64.whl"
      },
      "macos_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "zizmor-1.32.0.data/scripts/zizmor",
              "size": 23647984
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/METADATA",
              "size": 5305
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/WHEEL",
              "size": 102
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/licenses/LICENSE",
              "size": 1109
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/sboms/zizmor.cyclonedx.json",
              "size": 407128
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/RECORD",
              "size": 508
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "zizmor-1.32.0.data/scripts/zizmor",
        "executable_sha256": "05cc668305902975988e444f39b5e2511aa18b456e0e70e125eb425c4cc137d7",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/zizmorcore/zizmor/blob/v1.32.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "0a999c98015becd9f69919ce01febadfb1c2be9b8ec2ce9ef7eb13ff23ba8eba",
        "size": 8979489,
        "tool": "zizmor",
        "upstream_version": "1.32.0",
        "url": "https://files.pythonhosted.org/packages/cd/68/a258299c0fdb3c266c2df0d422da6380df5602c6b0373af3fbe461231290/zizmor-1.32.0-py3-none-macosx_11_0_arm64.whl"
      },
      "macos_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "zizmor-1.32.0.data/scripts/zizmor",
              "size": 25768776
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/METADATA",
              "size": 5305
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/WHEEL",
              "size": 104
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/licenses/LICENSE",
              "size": 1109
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/sboms/zizmor.cyclonedx.json",
              "size": 408115
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/RECORD",
              "size": 508
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "zizmor-1.32.0.data/scripts/zizmor",
        "executable_sha256": "87ed2f5e9c09687246e32bc0ddb5b9bf3a3548de099f198b161020742e03da4f",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/zizmorcore/zizmor/blob/v1.32.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "macos",
        "runtime_files": [],
        "sha256": "aa4b4e216321dd5cf202cd79fc83296468f0eed79d850cd65ac8187a6bbc5496",
        "size": 9416965,
        "tool": "zizmor",
        "upstream_version": "1.32.0",
        "url": "https://files.pythonhosted.org/packages/98/19/e5eeae31466ee7fe7919050bca7993ecade4878801cd2174d05b1c2da166/zizmor-1.32.0-py3-none-macosx_10_12_x86_64.whl"
      },
      "windows_arm64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "zizmor-1.32.0.data/scripts/zizmor.exe",
              "size": 21900288
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/METADATA",
              "size": 5305
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/WHEEL",
              "size": 94
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/licenses/LICENSE",
              "size": 1109
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/sboms/zizmor.cyclonedx.json",
              "size": 412028
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/RECORD",
              "size": 511
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "arm64",
        "delivery_class": "standalone",
        "executable": "zizmor-1.32.0.data/scripts/zizmor.exe",
        "executable_sha256": "be5cc3e316ce02aba3781642a2be118110d20f867c647d89d7bf703a71f2559c",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/zizmorcore/zizmor/blob/v1.32.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "913fd3943bc1358aa6e23b33fe01cc98bf67af23985258b8fbf24eaa2f8728ea",
        "size": 8654150,
        "tool": "zizmor",
        "upstream_version": "1.32.0",
        "url": "https://files.pythonhosted.org/packages/ff/74/4629954a4ccfcd3434509b5228f0357f934a16abc455cf1d2a1b4f7346cc/zizmor-1.32.0-py3-none-win_arm64.whl"
      },
      "windows_x86_64": {
        "abi_floor": {
          "kernel": null,
          "libc": null,
          "libstdcxx": null
        },
        "archive": {
          "format": "zip",
          "members": [
            {
              "is_executable": true,
              "mode": "0o755",
              "name": "zizmor-1.32.0.data/scripts/zizmor.exe",
              "size": 25298432
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/METADATA",
              "size": 5305
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/WHEEL",
              "size": 94
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/licenses/LICENSE",
              "size": 1109
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/sboms/zizmor.cyclonedx.json",
              "size": 412160
            },
            {
              "is_executable": false,
              "mode": "0o644",
              "name": "zizmor-1.32.0.dist-info/RECORD",
              "size": 511
            }
          ]
        },
        "checksum_source": "PyPI JSON API sha256 digest",
        "cpu": "x86_64",
        "delivery_class": "standalone",
        "executable": "zizmor-1.32.0.data/scripts/zizmor.exe",
        "executable_sha256": "03747fea2cc39cc4f282daee12391d7eab3bfb248bd6397444dd85cfd66db84c",
        "interpreter": null,
        "licenses": [
          {
            "name": "MIT",
            "source": "https://github.com/zizmorcore/zizmor/blob/v1.32.0/LICENSE"
          }
        ],
        "linkage": "dynamic",
        "needed_shared_libraries": [],
        "os": "windows",
        "runtime_files": [],
        "sha256": "9cd1dd7734042f40ca0faa2a31fb4e9033dede620d996af2f903744b8f04fca9",
        "size": 9194896,
        "tool": "zizmor",
        "upstream_version": "1.32.0",
        "url": "https://files.pythonhosted.org/packages/0f/1f/1ed88cac316f248c7851860bd209ce2a2abf1a2481d887b8a78619dd4a39/zizmor-1.32.0-py3-none-win_amd64.whl"
      }
    }
  }
}
""")
