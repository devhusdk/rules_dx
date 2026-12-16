"""Generated from platforms/platforms.json by //core/modules:lang_projections; refresh with `bazel run //core/modules:update_lang_projections`."""

visibility("public")

PLATFORMS = json.decode("""{
  "android_arm32": {
    "constraints": [
      "@platforms//os:android",
      "@platforms//cpu:armv7"
    ],
    "cpu": "arm32",
    "os": "android"
  },
  "android_arm64": {
    "constraints": [
      "@platforms//os:android",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "os": "android"
  },
  "android_x86_64": {
    "constraints": [
      "@platforms//os:android",
      "@platforms//cpu:x86_64"
    ],
    "cpu": "x86_64",
    "os": "android"
  },
  "ios_arm64": {
    "constraints": [
      "@platforms//os:ios",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "os": "ios"
  },
  "ios_sim_arm64": {
    "constraints": [
      "@platforms//os:ios",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "os": "ios"
  },
  "ios_sim_x86_64": {
    "constraints": [
      "@platforms//os:ios",
      "@platforms//cpu:x86_64"
    ],
    "cpu": "x86_64",
    "os": "ios"
  },
  "linux_arm64": {
    "constraints": [
      "@platforms//os:linux",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "names": {
      "cuda": "linux-sbsa",
      "dotnet": "arm64-unknown-linux-gnu",
      "go": "linux_arm64",
      "llvm": "linux_aarch64_gnu.2.28",
      "msix": "arm64",
      "perl": "aarch64_linux",
      "protoc": "linux_aarch_64",
      "release": "linux_aarch64",
      "ruby": "arm64_linux",
      "swift": "aarch64",
      "uname": "aarch64",
      "zig": "aarch64-linux",
      "zig_abi": "gnu"
    },
    "os": "linux"
  },
  "linux_x86_64": {
    "constraints": [
      "@platforms//os:linux",
      "@platforms//cpu:x86_64"
    ],
    "cpu": "x86_64",
    "names": {
      "cuda": "linux-x86_64",
      "dotnet": "x86_64-unknown-linux-gnu",
      "go": "linux_amd64",
      "llvm": "linux_x86_64_gnu.2.28",
      "msix": "x64",
      "ndk": "linux-x86_64",
      "perl": "x86_64_linux",
      "protoc": "linux_x86_64",
      "release": "linux_x86_64",
      "ruby": "x86_64_linux",
      "swift": "x86_64",
      "uname": "x86_64",
      "zig": "x86_64-linux",
      "zig_abi": "gnu"
    },
    "os": "linux"
  },
  "macos_arm64": {
    "constraints": [
      "@platforms//os:osx",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "names": {
      "dotnet": "aarch64-apple-darwin",
      "go": "darwin_arm64",
      "llvm": "macos_aarch64",
      "msix": "arm64",
      "ndk": "darwin-x86_64",
      "perl": "aarch64_macos",
      "protoc": "osx_aarch_64",
      "release": "macos_aarch64",
      "ruby": "arm64_darwin",
      "zig": "aarch64-macos",
      "zig_abi": "none"
    },
    "os": "macos"
  },
  "macos_x86_64": {
    "constraints": [
      "@platforms//os:osx",
      "@platforms//cpu:x86_64"
    ],
    "cpu": "x86_64",
    "names": {
      "dotnet": "x86_64-apple-darwin",
      "go": "darwin_amd64",
      "msix": "x64",
      "ndk": "darwin-x86_64",
      "perl": "x86_64_macos",
      "protoc": "osx_x86_64",
      "release": "macos_x86_64",
      "ruby": "x86_64_darwin",
      "zig": "x86_64-macos",
      "zig_abi": "none"
    },
    "os": "macos"
  },
  "wasip1_wasm32": {
    "constraints": [
      "@platforms//os:wasi",
      "@platforms//cpu:wasm32"
    ],
    "cpu": "wasm32",
    "os": "wasip1"
  },
  "web_wasm32": {
    "constraints": [
      "@platforms//os:none",
      "@platforms//cpu:wasm32"
    ],
    "cpu": "wasm32",
    "os": "web"
  },
  "windows_arm64": {
    "constraints": [
      "@platforms//os:windows",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "names": {
      "cuda": "windows-arm64",
      "dotnet": "arm64-pc-windows-msvc",
      "go": "windows_arm64",
      "msix": "arm64",
      "ndk": "windows-x86_64",
      "perl": "aarch64_windows",
      "protoc": "win64",
      "release": "windows_aarch64",
      "ruby": "arm64_windows",
      "swift": "aarch64",
      "zig": "aarch64-windows",
      "zig_abi": "gnu"
    },
    "os": "windows"
  },
  "windows_x86_64": {
    "constraints": [
      "@platforms//os:windows",
      "@platforms//cpu:x86_64"
    ],
    "cpu": "x86_64",
    "names": {
      "cuda": "windows-x86_64",
      "dotnet": "x86_64-pc-windows-msvc",
      "go": "windows_amd64",
      "msix": "x64",
      "ndk": "windows-x86_64",
      "perl": "x86_64_windows",
      "protoc": "win64",
      "release": "windows_x86_64",
      "ruby": "x86_64_windows",
      "swift": "x86_64",
      "zig": "x86_64-windows",
      "zig_abi": "gnu"
    },
    "os": "windows"
  }
}""")

HOST_PLATFORMS = ["linux_arm64", "linux_x86_64", "macos_arm64", "macos_x86_64", "windows_arm64", "windows_x86_64"]
