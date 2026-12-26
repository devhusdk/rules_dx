"""Generated from platforms/platforms.json by //core/modules:lang_projections; refresh with `bazel run //core/modules:update_lang_projections`."""

visibility("public")

PLATFORMS = json.decode("""{
  "android_arm32": {
    "c": "armv7a-linux-androideabi",
    "constraints": [
      "@platforms//os:android",
      "@platforms//cpu:armv7"
    ],
    "cpu": "arm32",
    "host": false,
    "libc": {},
    "os": "android",
    "owner": "android",
    "rust": "armv7-linux-androideabi",
    "supported": false
  },
  "android_arm64": {
    "c": "aarch64-linux-android",
    "constraints": [
      "@platforms//os:android",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "host": false,
    "libc": {},
    "os": "android",
    "owner": "android",
    "rust": "aarch64-linux-android",
    "supported": false
  },
  "android_x86_64": {
    "c": "x86_64-linux-android",
    "constraints": [
      "@platforms//os:android",
      "@platforms//cpu:x86_64"
    ],
    "cpu": "x86_64",
    "host": false,
    "libc": {},
    "os": "android",
    "owner": "android",
    "rust": "x86_64-linux-android",
    "supported": false
  },
  "ios_arm64": {
    "c": "arm64-apple-ios",
    "constraints": [
      "@platforms//os:ios",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "host": false,
    "libc": {},
    "os": "ios",
    "owner": "apple",
    "rust": "aarch64-apple-ios",
    "supported": false
  },
  "ios_sim_arm64": {
    "c": "arm64-apple-ios-simulator",
    "constraints": [
      "@platforms//os:ios",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "host": false,
    "libc": {},
    "os": "ios",
    "owner": "apple",
    "rust": "aarch64-apple-ios-sim",
    "supported": false
  },
  "ios_sim_x86_64": {
    "c": "x86_64-apple-ios-simulator",
    "constraints": [
      "@platforms//os:ios",
      "@platforms//cpu:x86_64"
    ],
    "cpu": "x86_64",
    "host": false,
    "libc": {},
    "os": "ios",
    "owner": "apple",
    "rust": "x86_64-apple-ios",
    "supported": false
  },
  "linux_arm64": {
    "c": "aarch64-unknown-linux-gnu",
    "constraints": [
      "@platforms//os:linux",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "host": true,
    "libc": {
      "musl": {
        "c": "aarch64-unknown-linux-musl",
        "constraints": [
          "@aspect_rules_js//platforms/libc:musl",
          "@llvm//constraints/libc:musl",
          "@rules_rs//rs/platforms/constraints:musl"
        ],
        "rust": "aarch64-unknown-linux-musl"
      }
    },
    "names": {
      "cuda": "linux-sbsa",
      "dotnet": "arm64-unknown-linux-gnu",
      "go": "linux_arm64",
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
    "os": "linux",
    "owner": "core",
    "rust": "aarch64-unknown-linux-gnu",
    "supported": true
  },
  "linux_x86_64": {
    "c": "x86_64-unknown-linux-gnu",
    "constraints": [
      "@platforms//os:linux",
      "@platforms//cpu:x86_64"
    ],
    "cpu": "x86_64",
    "host": true,
    "libc": {
      "musl": {
        "c": "x86_64-unknown-linux-musl",
        "constraints": [
          "@aspect_rules_js//platforms/libc:musl",
          "@llvm//constraints/libc:musl",
          "@rules_rs//rs/platforms/constraints:musl"
        ],
        "rust": "x86_64-unknown-linux-musl"
      }
    },
    "names": {
      "cuda": "linux-x86_64",
      "dotnet": "x86_64-unknown-linux-gnu",
      "go": "linux_amd64",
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
    "os": "linux",
    "owner": "core",
    "rust": "x86_64-unknown-linux-gnu",
    "supported": true
  },
  "macos_arm64": {
    "c": "aarch64-apple-darwin",
    "constraints": [
      "@platforms//os:osx",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "host": true,
    "libc": {},
    "names": {
      "dotnet": "aarch64-apple-darwin",
      "go": "darwin_arm64",
      "msix": "arm64",
      "ndk": "darwin-x86_64",
      "perl": "aarch64_macos",
      "protoc": "osx_aarch_64",
      "release": "macos_aarch64",
      "ruby": "arm64_darwin",
      "zig": "aarch64-macos",
      "zig_abi": "none"
    },
    "os": "macos",
    "owner": "core",
    "rust": "aarch64-apple-darwin",
    "supported": true
  },
  "macos_x86_64": {
    "c": "x86_64-apple-darwin",
    "constraints": [
      "@platforms//os:osx",
      "@platforms//cpu:x86_64"
    ],
    "cpu": "x86_64",
    "host": true,
    "issue": 20578,
    "libc": {},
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
    "os": "macos",
    "owner": "core",
    "rust": "x86_64-apple-darwin",
    "supported": false,
    "unsupported": "Intel Macs run in CI only; no language or tool is qualified there yet"
  },
  "wasip1_wasm32": {
    "c": "wasm32-wasip1",
    "constraints": [
      "@platforms//os:wasi",
      "@platforms//cpu:wasm32"
    ],
    "cpu": "wasm32",
    "host": false,
    "libc": {},
    "os": "wasip1",
    "owner": "core",
    "rust": "wasm32-wasip1",
    "supported": false
  },
  "web_wasm32": {
    "c": "wasm32-unknown-unknown",
    "constraints": [
      "@platforms//os:none",
      "@platforms//cpu:wasm32"
    ],
    "cpu": "wasm32",
    "host": false,
    "libc": {},
    "os": "web",
    "owner": "core",
    "rust": "wasm32-unknown-unknown",
    "supported": false
  },
  "windows_arm64": {
    "c": "aarch64-pc-windows-msvc",
    "constraints": [
      "@platforms//os:windows",
      "@platforms//cpu:aarch64"
    ],
    "cpu": "arm64",
    "emulated_by": "windows_x86_64",
    "host": true,
    "libc": {},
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
    "os": "windows",
    "owner": "core",
    "rust": "aarch64-pc-windows-msvc",
    "supported": true
  },
  "windows_x86_64": {
    "c": "x86_64-pc-windows-msvc",
    "constraints": [
      "@platforms//os:windows",
      "@platforms//cpu:x86_64"
    ],
    "cpu": "x86_64",
    "host": true,
    "libc": {},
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
    "os": "windows",
    "owner": "core",
    "rust": "x86_64-pc-windows-msvc",
    "supported": true
  }
}""")

OS_CONSTRAINTS = json.decode("""{
  "android": [
    "@platforms//os:android"
  ],
  "ios": [
    "@platforms//os:ios"
  ],
  "linux": [
    "@platforms//os:linux"
  ],
  "macos": [
    "@platforms//os:osx"
  ],
  "wasip1": [
    "@platforms//os:wasi"
  ],
  "web": [
    "@platforms//os:none",
    "@platforms//cpu:wasm32"
  ],
  "windows": [
    "@platforms//os:windows"
  ]
}""")

CPU_CONSTRAINTS = json.decode("""{
  "arm32": "@platforms//cpu:armv7",
  "arm64": "@platforms//cpu:aarch64",
  "wasm32": "@platforms//cpu:wasm32",
  "x86_64": "@platforms//cpu:x86_64"
}""")

EMULATED_BY = json.decode("""{
  "windows_arm64": "windows_x86_64"
}""")

GLIBC_FLOOR = "2.28"

HOST_GLIBC_FLOOR = "2.35"

MIN_OS_FLOOR = json.decode("""{
  "android": "31",
  "ios": "17.0",
  "macos": "14.0"
}""")

HOST_PLATFORMS = ["linux_arm64", "linux_x86_64", "macos_arm64", "macos_x86_64", "windows_arm64", "windows_x86_64"]

SUPPORTED_PLATFORMS = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]
