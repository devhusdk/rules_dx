"""Generated from every <lang>/lang.json by //core/modules:lang_projections; refresh with `bazel run //core/modules:update_lang_projections`."""

visibility(["//ansible/...", "//core/...", "//haskell/...", "//julia/...", "//ocaml/...", "//ruby/...", "//tools/..."])

LANGS = json.decode("""{
  "android": {
    "ecosystems": [],
    "entry_points": [
      "android_java_library",
      "android_kotlin_library",
      "android_apk",
      "android_apk_set",
      "android_check",
      "android_sign",
      "android_adb_install",
      "android_adb_start",
      "android_adb_log"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "android",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "lint": [
          "android_sdk_aspect"
        ],
        "typecheck": [
          "android_sdk_aspect"
        ]
      },
      "bzl": "android/private/quality:android_sdk.bzl",
      "file_extensions": [],
      "licenses": [
        "android-sdk-license"
      ]
    },
    "setup": {
      "cc_toolchains": true,
      "licenses": [
        {
          "id": "android-sdk-license",
          "platforms": [
            "linux_x86_64",
            "macos_arm64",
            "windows_arm64",
            "windows_x86_64"
          ]
        }
      ]
    },
    "title": "Android",
    "tools": [],
    "unsupported": {
      "linux_arm64": "Google ships no Linux arm64 Android build-tools, platform-tools or NDK"
    }
  },
  "ansible": {
    "depcheck": "ansible",
    "ecosystems": [
      "ansible"
    ],
    "entry_points": [
      "ansible_library"
    ],
    "family": "core",
    "lockfiles": [
      "ansible.lock.json"
    ],
    "manifests": [
      "requirements.yml"
    ],
    "name": "ansible",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_ansible_format_aspect"
        ],
        "lint": [
          "real_ansible_lint_aspect"
        ]
      },
      "bzl": "ansible/private/quality:ansible.bzl",
      "classes": [
        "ansible"
      ],
      "file_extensions": [
        ".yaml",
        ".yml"
      ]
    },
    "semver": false,
    "setup": {
      "hubs": [
        {
          "ecosystem": "ansible",
          "extension": "@rules_dx//ansible:extensions.bzl",
          "hub": "ansible_collections",
          "imports": "provides",
          "lock": "ansible.lock.json",
          "manifest": "requirements.yml",
          "resolver": "@rules_dx//ansible/private/tools/lock",
          "state": null,
          "tag": "lock"
        }
      ]
    },
    "title": "Ansible",
    "tools": [
      "ansible_lint",
      "yamlfmt"
    ],
    "unsupported": {
      "windows_arm64": "cryptography, which ansible-core needs, ships no Windows arm64 wheel",
      "windows_x86_64": "ansible-lint does not find its ansible commands on Windows"
    }
  },
  "api_spec": {
    "docs": {
      "aspects": [
        "real_protobuf_docs_aspect"
      ],
      "bzl": "tools/docs/protobuf:aspect.bzl",
      "file_extensions": [
        ".proto"
      ]
    },
    "ecosystems": [],
    "entry_points": [
      "api_spec_go_client",
      "api_spec_library",
      "api_spec_python_client",
      "api_spec_rust_client",
      "api_spec_typescript_client",
      "api_spec_protobuf_doc_shard"
    ],
    "family": "generation",
    "lockfiles": [],
    "manifests": [],
    "name": "api_spec",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_protobuf_format_aspect"
        ],
        "lint": [
          "real_protobuf_lint_aspect"
        ],
        "typecheck": [
          "real_protobuf_typecheck_aspect"
        ]
      },
      "bzl": "core/quality:families/protobuf.bzl",
      "classes": [
        "api_spec",
        "api_spec_ref"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "redocly",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".proto"
      ]
    },
    "title": "OpenAPI and AsyncAPI",
    "tools": [
      "prettier",
      "redocly"
    ]
  },
  "apple": {
    "ecosystems": [],
    "entry_points": [
      "apple_ios_app",
      "apple_ios_app_test",
      "apple_ios_xcframework",
      "apple_ios_export",
      "apple_macos_app",
      "apple_macos_sign",
      "apple_macos_notarize",
      "apple_simulator_boot",
      "apple_simulator_install",
      "apple_simulator_launch",
      "apple_dynamic_xcframework_import"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "apple",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "macos_arm64"
    ],
    "setup": {
      "cc_toolchains": true,
      "licenses": [
        {
          "id": "apple-xcode-license",
          "platforms": [
            "macos_arm64"
          ]
        }
      ]
    },
    "title": "Apple",
    "tools": [],
    "unsupported": {
      "linux_arm64": "Apple toolchains (Xcode, codesign, iOS SDKs) run only on macOS",
      "linux_x86_64": "Apple toolchains (Xcode, codesign, iOS SDKs) run only on macOS",
      "windows_arm64": "Apple toolchains (Xcode, codesign, iOS SDKs) run only on macOS",
      "windows_x86_64": "Apple toolchains (Xcode, codesign, iOS SDKs) run only on macOS"
    }
  },
  "asciidoc": {
    "ecosystems": [],
    "entry_points": [
      "asciidoc_library"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "asciidoc",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "core/quality:families/core.bzl",
      "classes": [
        "asciidoc"
      ],
      "file_extensions": [
        ".adoc",
        ".asc",
        ".asciidoc"
      ]
    },
    "title": "AsciiDoc",
    "tools": [
      "lychee",
      "vale"
    ]
  },
  "astro": {
    "docs": {
      "aspects": [],
      "bzl": "tools/docs/components:aspect.bzl",
      "file_extensions": [
        ".astro"
      ]
    },
    "ecosystems": [
      "npm"
    ],
    "entry_points": [
      "astro_library",
      "astro_build",
      "astro_test",
      "astro_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "pnpm-lock.yaml"
    ],
    "manifests": [
      "package.json"
    ],
    "name": "astro",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "javascript/private/quality:js.bzl",
      "classes": [
        "astro"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "prettier"
        ],
        "lint": [
          "eslint",
          "typos"
        ],
        "typecheck": [
          "tsc"
        ]
      },
      "file_extensions": [
        ".astro"
      ]
    },
    "title": "Astro",
    "tools": [
      "eslint"
    ]
  },
  "avro": {
    "docs": {
      "aspects": [
        "real_avro_docs_aspect"
      ],
      "bzl": "tools/docs/avro:aspect.bzl",
      "file_extensions": [
        ".avdl",
        ".avsc"
      ]
    },
    "ecosystems": [],
    "entry_points": [
      "avro_library",
      "avro_cc_library",
      "avro_java_library",
      "avro_doc_shard"
    ],
    "family": "generation",
    "lockfiles": [],
    "manifests": [],
    "name": "avro",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "lint": [
          "real_avro_lint_aspect"
        ],
        "typecheck": [
          "real_avro_typecheck_aspect"
        ]
      },
      "bzl": "core/quality:families/avro.bzl",
      "classes": [
        "avro"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "avro_tools",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".avsc"
      ]
    },
    "title": "Avro",
    "tools": [
      "avro_tools",
      "prettier"
    ]
  },
  "bicep": {
    "ecosystems": [
      "bicep"
    ],
    "entry_points": [
      "bicep_library",
      "bicep_registry_module"
    ],
    "family": "core",
    "lockfiles": [
      "bicep.lock.json"
    ],
    "manifests": [
      "*.bicep"
    ],
    "name": "bicep",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_bicep_format_aspect"
        ],
        "lint": [
          "real_bicep_lint_aspect"
        ]
      },
      "bzl": "bicep/private/quality:bicep.bzl",
      "classes": [
        "bicep"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "bicep"
        ],
        "lint": [
          "bicep",
          "trivy_config",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".bicep",
        ".bicepparam"
      ]
    },
    "setup": {
      "hubs": [
        {
          "ecosystem": "bicep",
          "extension": "@rules_dx//bicep:extensions.bzl",
          "hub": "bicep",
          "imports": "provides",
          "lock": "bicep.lock.json",
          "manifest": "*.bicep",
          "resolver": "@rules_dx//bicep/private/tools/lock",
          "state": null,
          "tag": "lock"
        }
      ]
    },
    "title": "Bicep",
    "tools": [
      "bicep",
      "trivy_config"
    ]
  },
  "capnproto": {
    "ecosystems": [],
    "entry_points": [
      "capnproto_cc_library",
      "capnproto_java_library",
      "capnproto_library",
      "capnproto_rust_library"
    ],
    "family": "generation",
    "lockfiles": [],
    "manifests": [],
    "name": "capnproto",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "lint": [
          "real_capnp_lint_aspect"
        ],
        "typecheck": [
          "real_capnp_typecheck_aspect"
        ]
      },
      "bzl": "core/quality:families/capnproto.bzl",
      "classes": [
        "capnp"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "capnp",
          "typos"
        ],
        "typecheck": []
      },
      "family": "capnp",
      "file_extensions": [
        ".capnp"
      ]
    },
    "title": "Cap'n Proto",
    "tools": []
  },
  "cc": {
    "commands": {
      "clangd": "@rules_dx//cc/private/tools/context:clangd",
      "identity": "@rules_dx//cc/private/tools/context:identity",
      "identity_exec": "@rules_dx//cc/private/tools/context:identity_exec"
    },
    "depcheck": "cc",
    "docs": {
      "aspects": [
        "real_cc_docs_aspect"
      ],
      "bzl": "tools/docs/cc:aspect.bzl",
      "file_extensions": [
        ".c",
        ".cc",
        ".cpp",
        ".cu",
        ".cuh",
        ".cxx",
        ".h",
        ".hh",
        ".hpp",
        ".hxx",
        ".inl",
        ".ipp"
      ]
    },
    "ecosystems": [],
    "entry_points": [
      "cc_library",
      "cc_objc_library",
      "cc_binary",
      "cc_test",
      "cc_fuzz_test",
      "cc_bench",
      "cc_doc_shard"
    ],
    "family": "core",
    "limits": {
      "cc_gcc": {
        "platforms": [
          "linux_arm64",
          "linux_x86_64"
        ],
        "reason": "the pinned GCC runs on and builds for Linux x86_64 and Linux arm64 only",
        "title": "GCC"
      },
      "cc_msvc": {
        "platforms": [
          "windows_arm64",
          "windows_x86_64"
        ],
        "reason": "Microsoft cl.exe runs on and builds for Windows x86_64 and Windows arm64 only",
        "title": "MSVC"
      }
    },
    "lockfiles": [],
    "manifests": [],
    "name": "cc",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_cc_format_aspect"
        ],
        "lint": [
          "real_cc_lint_aspect"
        ],
        "typecheck": [
          "real_cc_typecheck_aspect"
        ]
      },
      "bzl": "cc/private/quality:cc.bzl",
      "classes": [
        "c",
        "cpp"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "clang_format"
        ],
        "lint": [
          "clang_tidy",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".c",
        ".cc",
        ".cpp",
        ".cu",
        ".cuh",
        ".cxx",
        ".h",
        ".hh",
        ".hpp",
        ".hxx",
        ".inl",
        ".ipp",
        ".m",
        ".mm"
      ]
    },
    "semver": false,
    "setup": {
      "cc_toolchains": true,
      "licenses": [
        {
          "id": "visual-studio-build-tools",
          "platforms": [
            "windows_arm64",
            "windows_x86_64"
          ]
        }
      ]
    },
    "title": "C and C++",
    "tools": [
      "clang_format",
      "clang_syntax",
      "clang_tidy"
    ],
    "unmanaged_lockfiles": {
      "vcpkg.json": "vcpkg"
    }
  },
  "cloudformation": {
    "ecosystems": [],
    "entry_points": [
      "cloudformation_library"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "cloudformation",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "lint": [
          "real_cloudformation_lint_aspect"
        ]
      },
      "bzl": "cloudformation/private/quality:cloudformation.bzl",
      "classes": [
        "cloudformation"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "cfn_lint",
          "trivy_config",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".yaml",
        ".yml",
        ".json",
        ".template"
      ]
    },
    "title": "CloudFormation",
    "tools": [
      "cfn_lint",
      "prettier",
      "trivy_config"
    ]
  },
  "cmake": {
    "ecosystems": [],
    "entry_points": [
      "cmake_library"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [
      "CMakeLists.txt"
    ],
    "name": "cmake",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_cmake_format_aspect"
        ],
        "lint": [
          "real_cmake_lint_aspect"
        ]
      },
      "bzl": "cmake/private/quality:cmake.bzl",
      "classes": [
        "cmake"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "cmakelint",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".cmake"
      ],
      "file_names": [
        "CMakeLists.txt"
      ]
    },
    "title": "CMake",
    "tools": [
      "cmakelint",
      "gersemi"
    ]
  },
  "csharp": {
    "commands": {
      "dotnet_tool": "@rules_dx//csharp/private/ide:dotnet_tool"
    },
    "depcheck": "csharp",
    "ecosystems": [
      "nuget"
    ],
    "entry_points": [
      "csharp_proto_library",
      "csharp_library",
      "csharp_binary",
      "csharp_test",
      "csharp_bench",
      "csharp_fuzz_test",
      "csharp_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "nuget.lock.json",
      "paket.lock"
    ],
    "manifests": [
      "paket.dependencies"
    ],
    "name": "csharp",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "dotnet/private/quality:dotnet.bzl",
      "classes": [
        "csharp"
      ],
      "file_extensions": [
        ".cs",
        ".csproj"
      ]
    },
    "semver": false,
    "setup": {
      "hubs": [
        {
          "ecosystem": "nuget",
          "extension": "@rules_dx//csharp:extensions.bzl",
          "hub": "nuget",
          "imports": "provides",
          "lock": "nuget.lock.json",
          "manifest": "paket.dependencies",
          "resolver": "@rules_dx//csharp/private/tools/lock",
          "state": "paket.lock",
          "tag": "lock"
        }
      ]
    },
    "title": "C#",
    "tools": [
      "csc",
      "csharpier",
      "roslyn"
    ]
  },
  "cuda": {
    "ecosystems": [],
    "entry_points": [
      "cuda_library",
      "cuda_binary",
      "cuda_test",
      "cuda_objects",
      "cuda_component_library",
      "cuda_doc_shard"
    ],
    "family": "core",
    "limits": {
      "cuda_windows": {
        "platforms": [
          "windows_arm64",
          "windows_x86_64"
        ],
        "reason": "nvcc compiles CUDA for Windows with Microsoft cl.exe, which runs on Windows only",
        "title": "CUDA for Windows"
      }
    },
    "lockfiles": [],
    "manifests": [],
    "name": "cuda",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "cc/private/quality:cc.bzl",
      "classes": [
        "cuda"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "clang_format"
        ],
        "lint": [
          "clang_tidy",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": []
    },
    "setup": {
      "cc_toolchains": true,
      "licenses": [
        {
          "id": "cuda-eula",
          "platforms": [
            "linux_arm64",
            "linux_x86_64",
            "windows_arm64",
            "windows_x86_64"
          ]
        }
      ]
    },
    "title": "CUDA",
    "tools": [
      "clang_format",
      "clang_tidy",
      "nvcc_syntax"
    ],
    "unsupported": {
      "macos_arm64": "NVIDIA ships no CUDA toolkit for macOS"
    }
  },
  "d": {
    "depcheck": "d",
    "docs": {
      "aspects": [
        "real_d_docs_aspect"
      ],
      "bzl": "tools/docs/d:aspect.bzl",
      "file_extensions": [
        ".d"
      ]
    },
    "ecosystems": [
      "dub"
    ],
    "entry_points": [
      "d_library",
      "d_binary",
      "d_test",
      "d_fuzz_test",
      "d_bench",
      "d_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "dub.selections.json"
    ],
    "manifests": [
      "dub.json"
    ],
    "name": "d",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_d_format_aspect"
        ],
        "lint": [
          "real_d_lint_aspect"
        ],
        "typecheck": [
          "real_d_typecheck_aspect"
        ]
      },
      "bzl": "d/private/quality:d.bzl",
      "classes": [
        "d"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "dscanner",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".d"
      ]
    },
    "semver": false,
    "setup": {
      "cc_toolchains": true,
      "hubs": [
        {
          "ecosystem": "dub",
          "extension": "@rules_dx//d:extensions.bzl",
          "hub": "dub",
          "imports": "provides",
          "lock": "dub.lock.json",
          "manifest": "dub.json",
          "resolver": "@rules_dx//d/private/tools/lock",
          "state": "dub.selections.json",
          "tag": "lock"
        }
      ]
    },
    "title": "D",
    "toolchains": {
      "constraints": {
        "os": {
          "windows": [
            "@llvm//constraints/windows/abi:msvc"
          ]
        }
      },
      "cross": [
        [
          "linux_arm64",
          "linux_x86_64"
        ],
        [
          "linux_x86_64",
          "linux_arm64"
        ],
        [
          "macos_arm64",
          "linux_arm64"
        ],
        [
          "windows_arm64",
          "windows_x86_64"
        ],
        [
          "windows_x86_64",
          "windows_arm64"
        ]
      ],
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "windows_arm64",
        "windows_x86_64"
      ],
      "side": "both",
      "target": "@dx_d_toolchains__{platform}//:toolchain",
      "type": "@rules_dx//d:toolchain_type"
    },
    "tools": [
      "ldc"
    ]
  },
  "dart": {
    "commands": {
      "dart": "@rules_dx//dart/private/tools:dart"
    },
    "depcheck": "dart",
    "docs": {
      "aspects": [
        "real_dart_docs_aspect"
      ],
      "bzl": "tools/docs/dart:aspect.bzl",
      "file_extensions": [
        ".dart"
      ]
    },
    "ecosystems": [
      "pub"
    ],
    "entry_points": [
      "dart_codegen",
      "dart_package_metadata",
      "dart_library",
      "dart_binary",
      "dart_test",
      "dart_bench",
      "dart_config",
      "dart_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "pubspec.lock"
    ],
    "manifests": [
      "pubspec.yaml"
    ],
    "name": "dart",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_dart_format_aspect"
        ],
        "lint": [
          "real_dart_lint_aspect"
        ],
        "typecheck": [
          "real_dart_typecheck_aspect"
        ]
      },
      "bzl": "dart/private/quality:dart.bzl",
      "classes": [
        "dart"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "dart"
        ],
        "lint": [
          "dart",
          "typos"
        ],
        "typecheck": [
          "dart"
        ]
      },
      "file_extensions": [
        ".dart"
      ]
    },
    "semver": true,
    "setup": {
      "hubs": [
        {
          "ecosystem": "pub",
          "extension": "@rules_dx//dart:extensions.bzl",
          "hub": "pub_deps",
          "imports": "name",
          "lock": "pubspec.lock",
          "manifest": "pubspec.yaml",
          "resolver": "@rules_dx//dart/private/tools/lock",
          "state": null,
          "tag": "from_lock"
        }
      ]
    },
    "title": "Dart",
    "tools": [
      "dart"
    ]
  },
  "dockerfile": {
    "ecosystems": [],
    "entry_points": [
      "dockerfile_library"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "dockerfile",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "lint": [
          "real_dockerfile_lint_aspect"
        ]
      },
      "bzl": "dockerfile/private/quality:dockerfile.bzl",
      "classes": [
        "dockerfile"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "hadolint",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".containerfile",
        ".dockerfile"
      ],
      "file_names": [
        "Containerfile",
        "Dockerfile"
      ]
    },
    "title": "Dockerfile",
    "tools": [
      "hadolint",
      "prettier"
    ]
  },
  "dotnet": {
    "docs": {
      "aspects": [
        "real_dotnet_docs_aspect"
      ],
      "bzl": "tools/docs/dotnet:aspect.bzl",
      "file_extensions": [
        ".cs",
        ".fs"
      ]
    },
    "ecosystems": [
      "nuget"
    ],
    "entry_points": [],
    "family": "core",
    "limits": {
      "dotnet_fuzz": {
        "platforms": [
          "linux_arm64",
          "linux_x86_64",
          "macos_arm64"
        ],
        "reason": "rules_dx builds the libfuzzer-dotnet driver for Linux and macOS only",
        "title": ".NET fuzzing"
      }
    },
    "lockfiles": [
      "paket.lock"
    ],
    "manifests": [
      "paket.dependencies"
    ],
    "name": "dotnet",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_dotnet_format_aspect"
        ],
        "lint": [
          "real_dotnet_lint_aspect"
        ],
        "typecheck": [
          "real_dotnet_typecheck_aspect"
        ]
      },
      "bzl": "dotnet/private/quality:dotnet.bzl",
      "file_extensions": []
    },
    "title": ".NET",
    "toolchains": {
      "extra": [
        {
          "name": "bootstrap",
          "target": "@dotnet_bootstrap_toolchains//:{dotnet}",
          "type": "@rules_dx//dotnet:bootstrap_toolchain_type"
        }
      ],
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "macos_x86_64",
        "windows_arm64",
        "windows_x86_64"
      ],
      "target": "@dotnet_toolchains//:{dotnet}",
      "type": "@rules_dx//dotnet:toolchain_type"
    },
    "tools": []
  },
  "elixir": {
    "commands": {
      "mix": "@rules_dx//elixir/private/tools:mix"
    },
    "depcheck": "elixir",
    "docs": {
      "aspects": [
        "real_beam_docs_aspect"
      ],
      "bzl": "tools/docs/beam:aspect.bzl",
      "file_extensions": [
        ".ex",
        ".exs"
      ]
    },
    "ecosystems": [
      "hex"
    ],
    "entry_points": [
      "elixir_app",
      "elixir_bench",
      "elixir_escript_archive",
      "elixir_escript_headers",
      "elixir_test",
      "elixir_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "hex.lock.json"
    ],
    "manifests": [
      "mix.exs"
    ],
    "name": "elixir",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_elixir_format_aspect"
        ],
        "lint": [
          "real_elixir_lint_aspect"
        ]
      },
      "bzl": "erlang/private/quality:beam.bzl",
      "classes": [
        "elixir"
      ],
      "file_extensions": [
        ".ex",
        ".exs"
      ]
    },
    "semver": false,
    "setup": {
      "hubs": [
        {
          "ecosystem": "hex",
          "extension": "@rules_dx//elixir:extensions.bzl",
          "hub": "hex",
          "imports": "provides",
          "lock": "hex.lock.json",
          "manifest": "mix.exs",
          "resolver": "@rules_dx//elixir/private/tools/lock",
          "state": "mix.lock",
          "tag": "lock"
        }
      ]
    },
    "title": "Elixir",
    "toolchains": {
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "windows_arm64",
        "windows_x86_64"
      ],
      "target": "@dx_elixir//:toolchain",
      "type": "@rules_dx//elixir:toolchain_type"
    },
    "tools": [
      "credo",
      "dialyzer",
      "elixirc",
      "mix_format"
    ]
  },
  "erlang": {
    "commands": {
      "rebar3": "@rules_dx//erlang/private/tools:rebar3"
    },
    "depcheck": "erlang",
    "docs": {
      "aspects": [
        "real_beam_docs_aspect"
      ],
      "bzl": "tools/docs/beam:aspect.bzl",
      "file_extensions": [
        ".erl",
        ".hrl"
      ]
    },
    "ecosystems": [
      "hex"
    ],
    "entry_points": [
      "erlang_app",
      "erlang_bench",
      "erlang_bytecode",
      "erlang_ct_suite_test",
      "erlang_erlc_opts",
      "erlang_escript_archive",
      "erlang_eunit_test",
      "erlang_nif",
      "erlang_release",
      "erlang_test_app",
      "erlang_xrl_yrl",
      "erlang_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "mix.lock"
    ],
    "manifests": [
      "mix.exs"
    ],
    "name": "erlang",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_erlang_format_aspect"
        ],
        "lint": [
          "real_erlang_lint_aspect"
        ],
        "typecheck": [
          "real_erlang_typecheck_aspect"
        ]
      },
      "bzl": "erlang/private/quality:beam.bzl",
      "classes": [
        "erlang"
      ],
      "file_extensions": [
        ".erl",
        ".hrl"
      ]
    },
    "semver": false,
    "title": "Erlang",
    "toolchains": {
      "extra": [
        {
          "name": "otp",
          "side": "exec",
          "target": "@dx_erlang_toolchains__{platform}//:toolchain",
          "type": "@rules_dx//erlang:exec_toolchain_type"
        }
      ],
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "windows_arm64",
        "windows_x86_64"
      ],
      "side": "target",
      "target": "@dx_erlang_toolchains__{platform}//:toolchain",
      "type": "@rules_dx//erlang:toolchain_type"
    },
    "tools": [
      "dialyzer",
      "elvis",
      "erlc",
      "erlfmt"
    ]
  },
  "flatbuffers": {
    "ecosystems": [],
    "entry_points": [
      "flatbuffers_library",
      "flatbuffers_cc_library",
      "flatbuffers_java_library",
      "flatbuffers_rust_library",
      "flatbuffers_conform_test"
    ],
    "family": "generation",
    "lockfiles": [],
    "manifests": [],
    "name": "flatbuffers",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "lint": [
          "real_flatbuffers_lint_aspect"
        ],
        "typecheck": [
          "real_flatbuffers_typecheck_aspect"
        ]
      },
      "bzl": "core/quality:families/flatbuffers.bzl",
      "classes": [
        "flatbuffers"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "flatc",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".fbs"
      ]
    },
    "title": "FlatBuffers",
    "tools": [
      "flatc"
    ]
  },
  "flutter": {
    "ecosystems": [
      "pub"
    ],
    "entry_points": [
      "flutter_gen_l10n",
      "flutter_library",
      "flutter_test",
      "flutter_application",
      "flutter_font_family",
      "flutter_font",
      "flutter_web_app",
      "flutter_web_bundle",
      "flutter_android_app",
      "flutter_ios_app"
    ],
    "family": "core",
    "lockfiles": [
      "pubspec.lock"
    ],
    "manifests": [
      "pubspec.yaml"
    ],
    "name": "flutter",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_x86_64"
    ],
    "setup": {
      "cc_toolchains": true
    },
    "title": "Flutter",
    "tools": [],
    "unsupported": {
      "windows_arm64": "rules_flutter 0.4.1 and Flutter 3.50.0 ship no Windows arm64 host SDK (flutter/private/toolchains_repo.bzl HOST_PLATFORMS)"
    }
  },
  "fortran": {
    "depcheck": "fortran",
    "docs": {
      "aspects": [
        "real_fortran_docs_aspect"
      ],
      "bzl": "tools/docs/fortran:aspect.bzl",
      "file_extensions": [
        ".f",
        ".f03",
        ".f08",
        ".f90",
        ".f95"
      ]
    },
    "ecosystems": [
      "fpm"
    ],
    "entry_points": [
      "fortran_library",
      "fortran_binary",
      "fortran_test",
      "fortran_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "fpm.lock.json"
    ],
    "manifests": [
      "fpm.toml"
    ],
    "name": "fortran",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64"
    ],
    "quality": {
      "aspects": {
        "lint": [
          "real_fortran_lint_aspect"
        ],
        "typecheck": [
          "real_fortran_typecheck_aspect"
        ]
      },
      "bzl": "fortran/private/quality:fortran.bzl",
      "classes": [
        "fortran"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "fortitude",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".f",
        ".f03",
        ".f08",
        ".f90",
        ".f95"
      ]
    },
    "semver": false,
    "setup": {
      "cc_toolchains": true,
      "hubs": [
        {
          "ecosystem": "fpm",
          "extension": "@rules_dx//fortran:extensions.bzl",
          "hub": "fpm",
          "imports": "provides",
          "lock": "fpm.lock.json",
          "manifest": "fpm.toml",
          "resolver": "@rules_dx//fortran/private/tools/lock",
          "state": null,
          "tag": "lock"
        }
      ]
    },
    "title": "Fortran",
    "toolchains": {
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64"
      ],
      "side": "both",
      "target": "@dx_fortran_toolchains__{platform}//:toolchain",
      "type": "@rules_dx//fortran:toolchain_type"
    },
    "tools": [
      "fortitude"
    ],
    "unsupported": {
      "windows_arm64": "flang-releases v21.1.8 ships no Windows arm64 build",
      "windows_x86_64": "the flang-releases v21.1.8 Windows x86_64 build ships no flang-21.exe, and flang-rt does not compile with clang-cl"
    }
  },
  "fsharp": {
    "commands": {
      "dotnet_tool": "@rules_dx//fsharp/private/ide:dotnet_tool"
    },
    "depcheck": "fsharp",
    "ecosystems": [
      "nuget"
    ],
    "entry_points": [
      "fsharp_library",
      "fsharp_binary",
      "fsharp_test",
      "fsharp_bench",
      "fsharp_fuzz_test",
      "fsharp_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "paket.lock"
    ],
    "manifests": [
      "paket.dependencies"
    ],
    "name": "fsharp",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "dotnet/private/quality:dotnet.bzl",
      "classes": [
        "fsharp"
      ],
      "file_extensions": [
        ".fs",
        ".fsproj",
        ".fsx"
      ]
    },
    "semver": false,
    "title": "F#",
    "tools": [
      "fantomas",
      "fsc",
      "fsharplint"
    ]
  },
  "go": {
    "commands": {
      "go": "@rules_dx//go/private/tools:go",
      "gopackagesdriver": "@rules_dx//go/private/ide:gopackagesdriver"
    },
    "depcheck": "go",
    "docs": {
      "aspects": [
        "real_go_docs_aspect"
      ],
      "bzl": "tools/docs/go:aspect.bzl",
      "file_extensions": [
        ".go"
      ]
    },
    "ecosystems": [
      "go"
    ],
    "entry_points": [
      "go_library",
      "go_binary",
      "go_test",
      "go_fuzz_test",
      "go_bench",
      "go_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "go.sum"
    ],
    "manifests": [
      "go.mod"
    ],
    "name": "go",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_go_format_aspect"
        ],
        "lint": [
          "real_go_lint_aspect"
        ],
        "typecheck": [
          "real_go_typecheck_aspect"
        ]
      },
      "bzl": "go/private/quality:go.bzl",
      "classes": [
        "go"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "gofumpt"
        ],
        "lint": [
          "errcheck",
          "govet",
          "staticcheck",
          "typos"
        ],
        "typecheck": [
          "gotype"
        ]
      },
      "file_extensions": [
        ".go"
      ]
    },
    "semver": true,
    "setup": {
      "hubs": [
        {
          "ecosystem": "go",
          "extension": "@rules_dx//go:extensions.bzl",
          "hub": "*",
          "imports": "name",
          "lock": "go.sum",
          "manifest": "go.mod",
          "resolver": null,
          "state": null,
          "tag": "from_file"
        }
      ]
    },
    "title": "Go",
    "tools": [
      "errcheck",
      "gofumpt",
      "gotype",
      "govet",
      "staticcheck"
    ]
  },
  "haskell": {
    "depcheck": "haskell",
    "docs": {
      "aspects": [
        "real_haskell_docs_aspect"
      ],
      "bzl": "tools/docs/haskell:aspect.bzl",
      "file_extensions": [
        ".hs"
      ]
    },
    "ecosystems": [
      "cabal"
    ],
    "entry_points": [
      "haskell_library",
      "haskell_binary",
      "haskell_test",
      "haskell_bench",
      "haskell_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "cabal.project.freeze"
    ],
    "manifests": [
      "cabal.project"
    ],
    "name": "haskell",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_haskell_format_aspect"
        ],
        "lint": [
          "real_haskell_lint_aspect"
        ],
        "typecheck": [
          "real_haskell_typecheck_aspect"
        ]
      },
      "bzl": "haskell/private/quality:haskell.bzl",
      "classes": [
        "haskell"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".hs"
      ]
    },
    "semver": false,
    "setup": {
      "cc_toolchains": true,
      "hubs": [
        {
          "ecosystem": "cabal",
          "extension": "@rules_dx//haskell:extensions.bzl",
          "hub": "hackage",
          "imports": "name",
          "lock": "cabal.lock.json",
          "manifest": "cabal.project",
          "resolver": "@rules_dx//haskell/private/tools/lock",
          "sources": [
            "*.cabal",
            "stack.yaml.lock"
          ],
          "state": "cabal.project.freeze",
          "tag": "lock",
          "toolchain_inputs": [
            "@rules_dx//haskell:ghc_version"
          ]
        }
      ]
    },
    "title": "Haskell",
    "toolchains": {
      "cross": [
        [
          "linux_arm64",
          "linux_x86_64"
        ],
        [
          "linux_x86_64",
          "linux_arm64"
        ],
        [
          "macos_arm64",
          "linux_arm64"
        ]
      ],
      "extra": [
        {
          "name": "cc",
          "platforms": [
            "windows_x86_64"
          ],
          "side": "both",
          "target": "@dx_haskell_toolchains__{platform}//:cc-compiler-mingw64",
          "target_settings": [
            "@rules_dx//config:toolchains_on",
            "@rules_dx//haskell/private/toolchain:ghc_mingw_enabled"
          ],
          "type": "@bazel_tools//tools/cpp:toolchain_type"
        }
      ],
      "libc": [
        "musl"
      ],
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "windows_x86_64"
      ],
      "side": "both",
      "target": "@dx_haskell_toolchains__{platform}//:toolchain-impl",
      "target_settings": [
        "@rules_dx//config:toolchains_on"
      ],
      "type": "@rules_dx//haskell:toolchain_type"
    },
    "tools": [
      "hlint",
      "ormolu",
      "weeder"
    ],
    "unmanaged_lockfiles": {
      "stack.yaml.lock": "hackage"
    },
    "unsupported": {
      "windows_arm64": "GHC 9.12.5 ships no Windows arm64 bindist"
    }
  },
  "helm": {
    "ecosystems": [],
    "entry_points": [
      "helm_library"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [
      "Chart.yaml"
    ],
    "name": "helm",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "kubernetes/private/quality:kubernetes.bzl",
      "classes": [
        "helm"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "helm",
          "trivy_config",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [],
      "file_names": [
        "Chart.yaml"
      ]
    },
    "title": "Helm",
    "tools": [
      "helm",
      "prettier",
      "trivy_config"
    ]
  },
  "java": {
    "commands": {
      "java_tool": "@rules_dx//java/private/ide:java_tool"
    },
    "depcheck": "java",
    "docs": {
      "aspects": [
        "real_jvm_docs_aspect"
      ],
      "bzl": "tools/docs/jvm:aspect.bzl",
      "file_extensions": [
        ".java"
      ]
    },
    "ecosystems": [
      "maven"
    ],
    "entry_points": [
      "java_library",
      "java_binary",
      "java_test",
      "java_fuzz_test",
      "java_bench",
      "java_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "maven_install.json"
    ],
    "manifests": [
      "libs.versions.toml"
    ],
    "name": "java",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_jvm_format_aspect"
        ],
        "lint": [
          "real_jvm_lint_aspect",
          "real_pkl_lint_aspect"
        ],
        "typecheck": [
          "real_jvm_typecheck_aspect"
        ]
      },
      "bzl": "java/private/quality:jvm.bzl",
      "classes": [
        "java"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "google_java_format"
        ],
        "lint": [
          "pmd",
          "spotbugs",
          "typos"
        ],
        "typecheck": [
          "javac"
        ]
      },
      "file_extensions": [
        ".java"
      ]
    },
    "semver": false,
    "setup": {
      "flags": [
        "build --experimental_strict_java_deps=error",
        "build --javacopt=-Xlint:all"
      ],
      "hubs": [
        {
          "ecosystem": "maven",
          "extension": "@rules_dx//java:extensions.bzl",
          "hub": "maven",
          "imports": "provides",
          "lock": "maven_install.json",
          "manifest": "libs.versions.toml",
          "resolver": "@rules_dx//java/private/tools/lock",
          "state": null,
          "tag": "from_toml"
        }
      ]
    },
    "title": "Java",
    "tools": [
      "google_java_format",
      "javac",
      "pmd",
      "spotbugs"
    ]
  },
  "javascript": {
    "depcheck": "js",
    "docs": {
      "aspects": [
        "real_javascript_docs_aspect"
      ],
      "bzl": "tools/docs/javascript:aspect.bzl",
      "file_extensions": [
        ".cjs",
        ".js",
        ".jsx",
        ".mjs"
      ]
    },
    "ecosystems": [
      "npm"
    ],
    "entry_points": [
      "javascript_library",
      "javascript_wasm_bindgen_library",
      "javascript_binary",
      "javascript_test",
      "javascript_bench",
      "javascript_fuzz_test",
      "javascript_web_app",
      "javascript_web_bundle",
      "javascript_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "pnpm-lock.yaml"
    ],
    "manifests": [
      "package.json"
    ],
    "name": "javascript",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_js_prettier_format_aspect",
          "real_js_remark_format_aspect"
        ],
        "lint": [
          "real_js_eslint_lint_aspect",
          "real_js_gplint_lint_aspect",
          "real_js_graphql_eslint_lint_aspect",
          "real_js_redocly_lint_aspect",
          "real_js_stylelint_lint_aspect"
        ],
        "typecheck": [
          "real_js_graphql_eslint_typecheck_aspect",
          "real_js_typecheck_aspect"
        ]
      },
      "bzl": "javascript/private/quality:js.bzl",
      "classes": [
        "javascript",
        "jsx"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "biome"
        ],
        "lint": [
          "biome",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".cjs",
        ".js",
        ".jsx",
        ".mjs"
      ]
    },
    "semver": true,
    "setup": {
      "hubs": [
        {
          "ecosystem": "npm",
          "extension": "@rules_dx//javascript:extensions.bzl",
          "hub": "npm",
          "imports": "name",
          "lock": "pnpm-lock.yaml",
          "manifest": "package.json",
          "resolver": null,
          "state": null,
          "tag": "npm_translate_lock"
        },
        {
          "ecosystem": "pnpm",
          "extension": "@rules_dx//javascript:extensions.bzl",
          "hub": "pnpm",
          "imports": "name",
          "lock": null,
          "manifest": "package.json",
          "resolver": null,
          "state": null,
          "tag": null
        }
      ]
    },
    "title": "JavaScript",
    "tools": [
      "biome",
      "eslint"
    ]
  },
  "julia": {
    "commands": {
      "pkg_update": "@rules_dx//julia/private/tools:pkg_update"
    },
    "depcheck": "julia",
    "docs": {
      "aspects": [
        "real_julia_docs_aspect"
      ],
      "bzl": "tools/docs/julia:aspect.bzl",
      "file_extensions": [
        ".jl"
      ]
    },
    "ecosystems": [
      "julia"
    ],
    "entry_points": [
      "julia_library",
      "julia_binary",
      "julia_test",
      "julia_standalone_binary",
      "julia_bench",
      "julia_pkg_resolve",
      "julia_pkg_resolve_test",
      "julia_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "Manifest.bazel.json"
    ],
    "manifests": [
      "Project.toml"
    ],
    "name": "julia",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_julia_format_aspect"
        ],
        "lint": [
          "real_julia_lint_aspect"
        ],
        "typecheck": [
          "real_julia_typecheck_aspect"
        ]
      },
      "bzl": "julia/private/quality:julia.bzl",
      "classes": [
        "julia"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "julialint",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".jl"
      ]
    },
    "semver": false,
    "setup": {
      "cc_toolchains": true,
      "hubs": [
        {
          "ecosystem": "julia",
          "extension": "@rules_dx//julia:extensions.bzl",
          "hub": "julia",
          "imports": "name",
          "lock": "Manifest.bazel.json",
          "manifest": "Project.toml",
          "resolver": null,
          "state": "Manifest.toml",
          "tag": "from_manifest"
        }
      ]
    },
    "title": "Julia",
    "tools": [
      "julia_format",
      "julialint"
    ],
    "unsupported": {
      "windows_arm64": "julialang.org and rules_julia 0.8.0 ship no Windows arm64 Julia build"
    }
  },
  "kotlin": {
    "depcheck": "kotlin",
    "docs": {
      "aspects": [
        "real_kotlin_docs_aspect"
      ],
      "bzl": "tools/docs/kotlin:aspect.bzl",
      "file_extensions": [
        ".kt"
      ]
    },
    "ecosystems": [
      "maven"
    ],
    "entry_points": [
      "kotlin_library",
      "kotlin_binary",
      "kotlin_test",
      "kotlin_bench",
      "kotlin_fuzz_test",
      "kotlin_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "maven_install.json"
    ],
    "manifests": [
      "libs.versions.toml"
    ],
    "name": "kotlin",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_kotlin_format_aspect"
        ],
        "lint": [
          "real_kotlin_lint_aspect"
        ],
        "typecheck": [
          "real_kotlin_typecheck_aspect"
        ]
      },
      "bzl": "kotlin/private/quality:kotlin.bzl",
      "classes": [
        "kotlin"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "ktfmt"
        ],
        "lint": [
          "detekt",
          "typos"
        ],
        "typecheck": [
          "kotlinc"
        ]
      },
      "file_extensions": [
        ".kt",
        ".kts"
      ]
    },
    "semver": false,
    "title": "Kotlin",
    "tools": [
      "detekt",
      "kotlinc",
      "ktfmt"
    ]
  },
  "kubernetes": {
    "ecosystems": [],
    "entry_points": [
      "kubernetes_library",
      "kubernetes_schemas"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "kubernetes",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspect_yaml_keys": [
        "apiVersion",
        "kind"
      ],
      "aspects": {
        "lint": [
          "real_kubernetes_lint_aspect"
        ]
      },
      "bzl": "kubernetes/private/quality:kubernetes.bzl",
      "classes": [
        "kubernetes"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "kubeconform",
          "trivy_config",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".json",
        ".yaml",
        ".yml"
      ]
    },
    "title": "Kubernetes",
    "tools": [
      "kubeconform",
      "trivy_config",
      "yamlfmt"
    ]
  },
  "lua": {
    "depcheck": "lua",
    "docs": {
      "aspects": [
        "real_lua_docs_aspect"
      ],
      "bzl": "tools/docs/lua:aspect.bzl",
      "file_extensions": [
        ".lua"
      ]
    },
    "ecosystems": [
      "luarocks"
    ],
    "entry_points": [
      "lua_library",
      "lua_binary",
      "lua_test",
      "lua_bench"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [
      "*.rockspec"
    ],
    "name": "lua",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_lua_format_aspect"
        ],
        "lint": [
          "real_lua_lint_aspect"
        ],
        "typecheck": [
          "real_lua_typecheck_aspect"
        ]
      },
      "bzl": "lua/private/quality:lua.bzl",
      "classes": [
        "lua"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "selene",
          "typos"
        ],
        "typecheck": [
          "luals"
        ]
      },
      "file_extensions": [
        ".lua"
      ]
    },
    "semver": false,
    "setup": {
      "cc_toolchains": true,
      "hubs": [
        {
          "ecosystem": "luarocks",
          "extension": "@rules_dx//lua:extensions.bzl",
          "hub": "rocks",
          "imports": "provides",
          "lock": "luarocks.lock.json",
          "manifest": "*.rockspec",
          "resolver": "@rules_dx//lua/private/tools/lock",
          "state": null,
          "tag": "lock"
        }
      ]
    },
    "title": "Lua",
    "toolchains": {
      "target": "@rules_dx//lua/private/toolchain:lua",
      "type": "@rules_dx//lua:toolchain_type"
    },
    "tools": [
      "selene",
      "stylua"
    ]
  },
  "make": {
    "ecosystems": [],
    "entry_points": [
      "make_library"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "make",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_make_format_aspect"
        ],
        "lint": [
          "real_make_lint_aspect"
        ]
      },
      "bzl": "make/private/quality:make.bzl",
      "classes": [
        "make"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "checkmake",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".mk"
      ],
      "file_names": [
        "GNUmakefile",
        "Makefile",
        "makefile"
      ]
    },
    "title": "Make",
    "tools": [
      "checkmake",
      "mbake"
    ]
  },
  "mdx": {
    "docs": {
      "aspects": [],
      "bzl": "tools/docs/components:aspect.bzl",
      "file_extensions": [
        ".mdx"
      ]
    },
    "ecosystems": [
      "npm"
    ],
    "entry_points": [
      "mdx_library",
      "mdx_build",
      "mdx_test",
      "mdx_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "pnpm-lock.yaml"
    ],
    "manifests": [
      "package.json"
    ],
    "name": "mdx",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "javascript/private/quality:js.bzl",
      "classes": [
        "mdx"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "remark"
        ],
        "lint": [
          "eslint",
          "lychee",
          "typos"
        ],
        "typecheck": [
          "tsc"
        ]
      },
      "file_extensions": [
        ".mdx"
      ]
    },
    "title": "MDX",
    "tools": [
      "eslint",
      "lychee",
      "remark"
    ]
  },
  "msix": {
    "ecosystems": [],
    "entry_points": [
      "msix_package",
      "msix_sign"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "msix",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "windows_arm64",
      "windows_x86_64"
    ],
    "setup": {
      "licenses": [
        {
          "id": "windows-sdk-buildtools",
          "platforms": [
            "windows_arm64",
            "windows_x86_64"
          ]
        }
      ]
    },
    "title": "MSIX",
    "toolchains": {
      "platforms": [
        "windows_arm64",
        "windows_x86_64"
      ],
      "target": "@dx_msix_tools//:{msix}",
      "type": "@rules_dx//msix:toolchain_type"
    },
    "tools": [],
    "unsupported": {
      "linux_arm64": "MakeAppx and SignTool from the Windows SDK run only on Windows",
      "linux_x86_64": "MakeAppx and SignTool from the Windows SDK run only on Windows",
      "macos_arm64": "MakeAppx and SignTool from the Windows SDK run only on Windows"
    }
  },
  "ocaml": {
    "commands": {
      "opam": "@rules_dx//ocaml/private/tools:opam"
    },
    "depcheck": "ocaml",
    "docs": {
      "aspects": [
        "real_ocaml_docs_aspect"
      ],
      "bzl": "tools/docs/ocaml:aspect.bzl",
      "file_extensions": [
        ".ml",
        ".mli"
      ]
    },
    "ecosystems": [
      "opam"
    ],
    "entry_points": [
      "ocaml_lex",
      "ocaml_module",
      "ocaml_signature",
      "ocaml_library",
      "ocaml_binary",
      "ocaml_test",
      "ocaml_fuzz_test",
      "ocaml_bench",
      "ocaml_dune_library",
      "ocaml_doc_shard"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [
      "*.opam"
    ],
    "name": "ocaml",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_ocaml_format_aspect"
        ],
        "lint": [
          "real_ocaml_lint_aspect"
        ],
        "typecheck": [
          "real_ocaml_typecheck_aspect"
        ]
      },
      "bzl": "ocaml/private/quality:ocaml.bzl",
      "classes": [
        "ocaml"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "topiary"
        ],
        "lint": [
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".ml",
        ".mli"
      ]
    },
    "semver": false,
    "setup": {
      "cc_toolchains": true,
      "hubs": [
        {
          "ecosystem": "opam",
          "extension": "@rules_dx//ocaml:extensions.bzl",
          "hub": "opam",
          "imports": "provides",
          "lock": "opam.lock.json",
          "manifest": "*.opam",
          "resolver": "@rules_dx//ocaml/private/tools/lock",
          "state": "*.opam.locked",
          "tag": "lock"
        }
      ]
    },
    "title": "OCaml",
    "toolchains": {
      "extra": [
        {
          "name": "vm",
          "side": "exec",
          "target": "@dx_ocaml_toolchains__{os}_{cpu}//:vm",
          "type": "@rules_dx//ocaml:exec_toolchain_type"
        }
      ],
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64"
      ],
      "side": "both",
      "target": "@dx_ocaml_toolchains__{os}_{cpu}//:{emitter}",
      "type": "@rules_dx//ocaml:toolchain_type",
      "variants": {
        "emitter": {
          "sys": {
            "target_settings": [
              "@rules_dx//ocaml/private/toolchain:emitter_sys"
            ]
          },
          "vm": {
            "target_settings": [
              "@rules_dx//ocaml/private/toolchain:emitter_vm"
            ]
          }
        }
      }
    },
    "tools": [
      "topiary",
      "zanuda"
    ],
    "unsupported": {
      "windows_arm64": "conda-forge ships no win-arm64 OCaml package",
      "windows_x86_64": "conda-forge win-64 OCaml stops at 5.3.0, below the pinned 5.5.2"
    }
  },
  "perl": {
    "commands": {
      "carton": "@rules_dx//perl/private/tools:carton"
    },
    "depcheck": "perl",
    "docs": {
      "aspects": [
        "real_perl_docs_aspect"
      ],
      "bzl": "tools/docs/perl:aspect.bzl",
      "file_extensions": [
        ".pl",
        ".pm"
      ]
    },
    "ecosystems": [
      "cpan"
    ],
    "entry_points": [
      "perl_library",
      "perl_binary",
      "perl_test",
      "perl_bench",
      "perl_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "cpanfile.snapshot"
    ],
    "manifests": [
      "cpanfile"
    ],
    "name": "perl",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_perl_format_aspect"
        ],
        "lint": [
          "real_perl_lint_aspect"
        ]
      },
      "bzl": "perl/private/quality:perl.bzl",
      "classes": [
        "perl"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "perlcritic",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".pl",
        ".pm"
      ]
    },
    "semver": false,
    "setup": {
      "hubs": [
        {
          "ecosystem": "cpan",
          "extension": "@rules_dx//perl:extensions.bzl",
          "hub": "cpan",
          "imports": "provides",
          "lock": "cpan.lock.json",
          "manifest": "cpanfile",
          "resolver": "@rules_dx//perl/private/tools/lock",
          "state": "cpanfile.snapshot",
          "tag": "lock"
        }
      ]
    },
    "title": "Perl",
    "toolchains": {
      "extra": [
        {
          "name": "linux",
          "platforms": [
            "linux_arm64",
            "linux_x86_64"
          ],
          "side": "exec",
          "target": "@dx_perl_toolchains//:{perl}_{flavor}",
          "type": "@rules_dx//perl:exec_toolchain_type",
          "variants": {
            "flavor": {
              "gnu": {
                "target_settings": [
                  "@rules_dx//perl:xs_enabled"
                ]
              },
              "musl": {},
              "musl_static": {
                "target_settings": [
                  "@rules_dx//perl:xs_disabled"
                ]
              }
            }
          }
        },
        {
          "name": "macos",
          "platforms": [
            "macos_arm64",
            "macos_x86_64"
          ],
          "side": "target",
          "target": "@dx_perl_toolchains//:{perl}",
          "type": "@rules_dx//perl:toolchain_type"
        },
        {
          "name": "macos",
          "platforms": [
            "macos_arm64",
            "macos_x86_64"
          ],
          "side": "exec",
          "target": "@dx_perl_toolchains//:{perl}",
          "type": "@rules_dx//perl:exec_toolchain_type"
        },
        {
          "name": "windows_msvc",
          "platforms": [
            "windows_arm64",
            "windows_x86_64"
          ],
          "side": "target",
          "target": "@dx_perl_toolchains//:{perl}_msvc",
          "type": "@rules_dx//perl:toolchain_type"
        },
        {
          "name": "windows_msvc",
          "platforms": [
            "windows_arm64",
            "windows_x86_64"
          ],
          "side": "exec",
          "target": "@dx_perl_toolchains//:{perl}_msvc",
          "type": "@rules_dx//perl:exec_toolchain_type"
        },
        {
          "name": "windows_x86_64_gnu",
          "platforms": [
            "windows_x86_64"
          ],
          "side": "target",
          "target": "@dx_perl_toolchains//:{perl}_gnu",
          "type": "@rules_dx//perl:toolchain_type"
        },
        {
          "name": "windows_x86_64_gnu",
          "platforms": [
            "windows_x86_64"
          ],
          "side": "exec",
          "target": "@dx_perl_toolchains//:{perl}_gnu",
          "type": "@rules_dx//perl:exec_toolchain_type"
        },
        {
          "name": "windows_x86_64_strawberry",
          "platforms": [
            "windows_x86_64"
          ],
          "side": "target",
          "target": "@dx_perl_toolchains//:{perl}_strawberry",
          "target_settings": [
            "@rules_dx//config:toolchains_on",
            "@rules_dx//perl:distribution_strawberry"
          ],
          "type": "@rules_dx//perl:toolchain_type"
        },
        {
          "name": "windows_x86_64_strawberry",
          "platforms": [
            "windows_x86_64"
          ],
          "side": "exec",
          "target": "@dx_perl_toolchains//:{perl}_strawberry",
          "target_settings": [
            "@rules_dx//config:toolchains_on",
            "@rules_dx//perl:distribution_strawberry"
          ],
          "type": "@rules_dx//perl:exec_toolchain_type"
        }
      ],
      "platforms": [
        "linux_arm64",
        "linux_x86_64"
      ],
      "side": "target",
      "target": "@dx_perl_toolchains//:{perl}_{flavor}",
      "target_settings": [
        "@rules_dx//config:toolchains_on",
        "@rules_dx//perl:distribution_perl"
      ],
      "type": "@rules_dx//perl:toolchain_type",
      "variants": {
        "flavor": {
          "gnu": {
            "target_settings": [
              "@rules_dx//perl:xs_enabled"
            ]
          },
          "musl": {},
          "musl_static": {
            "target_settings": [
              "@rules_dx//perl:xs_disabled"
            ]
          }
        }
      }
    },
    "tools": [
      "perlcritic",
      "perltidy"
    ]
  },
  "php": {
    "commands": {
      "composer": "@rules_dx//php/private/tools:composer"
    },
    "depcheck": "php",
    "docs": {
      "aspects": [
        "real_php_docs_aspect"
      ],
      "bzl": "tools/docs/php:aspect.bzl",
      "file_extensions": [
        ".php"
      ]
    },
    "ecosystems": [
      "composer"
    ],
    "entry_points": [
      "php_library",
      "php_binary",
      "php_test",
      "php_bench"
    ],
    "family": "core",
    "lockfiles": [
      "composer.lock"
    ],
    "manifests": [
      "composer.json"
    ],
    "name": "php",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "lint": [
          "real_php_lint_aspect"
        ],
        "typecheck": [
          "real_php_typecheck_aspect"
        ]
      },
      "bzl": "core/quality:families/php.bzl",
      "classes": [
        "php"
      ],
      "file_extensions": [
        ".php"
      ]
    },
    "semver": false,
    "setup": {
      "cc_toolchains": true,
      "hubs": [
        {
          "ecosystem": "composer",
          "extension": "@rules_dx//php:extensions.bzl",
          "hub": "composer",
          "imports": "provides",
          "lock": "composer.lock.json",
          "manifest": "composer.json",
          "resolver": "@rules_dx//php/private/tools/lock",
          "state": "composer.lock",
          "tag": "lock"
        }
      ]
    },
    "title": "PHP",
    "toolchains": {
      "extra": [
        {
          "name": "php",
          "side": "exec",
          "target": "@dx_php_toolchains__{platform}//:toolchain",
          "type": "@rules_dx//php:exec_toolchain_type"
        }
      ],
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "windows_x86_64"
      ],
      "side": "target",
      "target": "@dx_php_toolchains__{platform}//:toolchain",
      "type": "@rules_dx//php:toolchain_type"
    },
    "tools": [
      "phpcs",
      "phpstan",
      "prettier"
    ],
    "unsupported": {
      "windows_arm64": "static-php-cli and windows.php.net ship no Windows arm64 PHP 8.5 build"
    }
  },
  "powershell": {
    "depcheck": "powershell",
    "docs": {
      "aspects": [
        "real_powershell_docs_aspect"
      ],
      "bzl": "tools/docs/powershell:aspect.bzl",
      "file_extensions": [
        ".ps1",
        ".psd1",
        ".psm1"
      ]
    },
    "ecosystems": [
      "powershell"
    ],
    "entry_points": [
      "powershell_library",
      "powershell_binary",
      "powershell_test",
      "powershell_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "powershell.lock.json"
    ],
    "manifests": [
      "PSGallery.requirements.psd1"
    ],
    "name": "powershell",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_powershell_format_aspect"
        ],
        "lint": [
          "real_powershell_lint_aspect"
        ]
      },
      "bzl": "powershell/private/quality:powershell.bzl",
      "classes": [
        "powershell"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "psscriptanalyzer"
        ],
        "lint": [
          "psscriptanalyzer",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".ps1",
        ".psd1",
        ".psm1"
      ]
    },
    "semver": false,
    "setup": {
      "hubs": [
        {
          "ecosystem": "powershell",
          "extension": "@rules_dx//powershell:extensions.bzl",
          "hub": "psgallery",
          "imports": "provides",
          "lock": "powershell.lock.json",
          "manifest": "PSGallery.requirements.psd1",
          "resolver": "@rules_dx//powershell/private/tools/lock",
          "state": null,
          "tag": "lock"
        }
      ]
    },
    "title": "PowerShell",
    "toolchains": {
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "macos_x86_64",
        "windows_arm64",
        "windows_x86_64"
      ],
      "side": "target",
      "target": "@dx_powershell_toolchains__{platform}//:toolchain",
      "type": "@rules_dx//powershell:toolchain_type"
    },
    "tools": [
      "psscriptanalyzer"
    ]
  },
  "python": {
    "commands": {
      "python_interpreter": "@rules_dx//cli/update:python_interpreter",
      "python_tool": "@rules_dx//python/private/ide:python_tool"
    },
    "depcheck": "python",
    "docs": {
      "aspects": [
        "real_python_docs_aspect"
      ],
      "bzl": "tools/docs/python:aspect.bzl",
      "file_extensions": [
        ".py",
        ".pyi"
      ]
    },
    "ecosystems": [
      "uv"
    ],
    "entry_points": [
      "python_library",
      "python_binary",
      "python_test",
      "python_fuzz_test",
      "python_bench",
      "python_grpc_library",
      "python_doc_shard"
    ],
    "family": "python",
    "lockfiles": [
      "uv.lock"
    ],
    "manifests": [
      "pyproject.toml"
    ],
    "name": "python",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_python_format_aspect"
        ],
        "lint": [
          "real_python_lint_aspect"
        ],
        "typecheck": [
          "real_python_typecheck_aspect"
        ]
      },
      "bzl": "python/private/quality:python.bzl",
      "classes": [
        "python",
        "python_stub"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "ruff"
        ],
        "lint": [
          "ruff",
          "typos"
        ],
        "typecheck": [
          "ty"
        ]
      },
      "file_extensions": [
        ".py",
        ".pyi"
      ]
    },
    "semver": false,
    "setup": {
      "flags": [
        "common --modify_execution_info=PySdist.*=+block-network",
        "build --test_env=PYTHONWARNINGS=error"
      ],
      "hubs": [
        {
          "ecosystem": "uv",
          "extension": "@rules_dx//python:extensions.bzl",
          "hub": "pypi",
          "imports": "name",
          "lock": "uv.lock",
          "manifest": "pyproject.toml",
          "resolver": null,
          "state": null,
          "tag": "project"
        }
      ]
    },
    "title": "Python",
    "tools": [
      "pydoclint",
      "ruff",
      "ty"
    ],
    "unmanaged_lockfiles": {
      "Pipfile.lock": "pypi",
      "poetry.lock": "pypi"
    }
  },
  "qt": {
    "ecosystems": [],
    "entry_points": [
      "qt_frameworks",
      "qt_cc_library",
      "qt_qml_module",
      "qt_cc_binary",
      "qt_cc_test",
      "qt_rust_cc_library",
      "qt_bundle",
      "qt_rust_library"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "qt",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "cc/private/quality:cc.bzl",
      "classes": [
        "qml"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "qmllint",
          "typos"
        ],
        "typecheck": []
      },
      "family": "qml",
      "file_extensions": [
        ".qml"
      ]
    },
    "setup": {
      "cc_toolchains": true
    },
    "title": "Qt",
    "tools": [
      "qmlformat",
      "qmllint"
    ]
  },
  "rego": {
    "ecosystems": [],
    "entry_points": [
      "rego_library",
      "rego_test"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "rego",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_rego_format_aspect"
        ],
        "lint": [
          "real_rego_lint_aspect"
        ],
        "typecheck": [
          "real_rego_typecheck_aspect"
        ]
      },
      "bzl": "rego/private/quality:rego.bzl",
      "classes": [
        "rego"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "regal",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".rego"
      ]
    },
    "title": "Rego",
    "tools": [
      "opa",
      "regal"
    ]
  },
  "rst": {
    "ecosystems": [],
    "entry_points": [
      "rst_library"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "rst",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "title": "reStructuredText",
    "tools": [
      "docstrfmt",
      "lychee",
      "vale"
    ]
  },
  "ruby": {
    "depcheck": "ruby",
    "docs": {
      "aspects": [
        "real_ruby_docs_aspect"
      ],
      "bzl": "tools/docs/ruby:aspect.bzl",
      "file_extensions": [
        ".rb"
      ]
    },
    "ecosystems": [
      "ruby"
    ],
    "entry_points": [
      "ruby_library",
      "ruby_binary",
      "ruby_test",
      "ruby_bench",
      "ruby_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "Gemfile.lock"
    ],
    "manifests": [
      "Gemfile"
    ],
    "name": "ruby",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_ruby_format_aspect"
        ],
        "lint": [
          "real_ruby_lint_aspect"
        ],
        "typecheck": [
          "real_ruby_typecheck_aspect"
        ]
      },
      "bzl": "ruby/private/quality:ruby.bzl",
      "classes": [
        "ruby"
      ],
      "file_extensions": [
        ".rb",
        ".rbs"
      ]
    },
    "semver": false,
    "setup": {
      "hubs": [
        {
          "ecosystem": "ruby",
          "extension": "@rules_dx//ruby:extensions.bzl",
          "hub": "gems",
          "imports": "provides",
          "lock": "ruby.lock.json",
          "manifest": "Gemfile",
          "resolver": "@rules_dx//ruby/private/tools/lock",
          "state": "Gemfile.lock",
          "tag": "lock"
        }
      ]
    },
    "title": "Ruby",
    "toolchains": {
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "macos_x86_64",
        "windows_arm64",
        "windows_x86_64"
      ],
      "target": "@dx_ruby_toolchains//:{ruby}",
      "type": "@rules_dx//ruby:toolchain_type"
    },
    "tools": [
      "rubocop",
      "sorbet"
    ]
  },
  "rust": {
    "commands": {
      "discover": "@rules_dx//rust/private/ide:discover",
      "flycheck": "@rules_dx//rust/private/ide:flycheck"
    },
    "depcheck": "rust",
    "docs": {
      "aspects": [
        "real_rust_docs_aspect"
      ],
      "bzl": "tools/docs/rust:aspect.bzl",
      "file_extensions": [
        ".rs"
      ]
    },
    "ecosystems": [
      "cargo"
    ],
    "entry_points": [
      "rust_library",
      "rust_binary",
      "rust_test",
      "rust_bench",
      "rust_proc_macro",
      "rust_shared_library",
      "rust_static_library",
      "rust_fuzz_test",
      "rust_build_script",
      "rust_docs_site"
    ],
    "family": "core",
    "limits": {
      "rust_browser_test": {
        "platforms": [
          "linux_x86_64"
        ],
        "reason": "rules_dx runs browser tests in Firefox on Linux x86_64 only",
        "title": "rust_wasm_bindgen_test"
      },
      "rust_fuzz": {
        "platforms": [
          "linux_arm64",
          "linux_x86_64",
          "macos_arm64",
          "windows_x86_64"
        ],
        "reason": "rules_dx links the Microsoft AddressSanitizer runtime for Windows x86_64 only",
        "title": "rust_fuzz_test"
      }
    },
    "lockfiles": [
      "Cargo.lock"
    ],
    "manifests": [
      "Cargo.toml"
    ],
    "name": "rust",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_rust_format_aspect"
        ],
        "lint": [
          "real_rust_lint_aspect"
        ],
        "typecheck": [
          "real_rust_typecheck_aspect"
        ]
      },
      "bzl": "rust/private/quality:rust.bzl",
      "classes": [
        "rust"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "rustfmt"
        ],
        "lint": [
          "clippy",
          "typos"
        ],
        "typecheck": [
          "rustc"
        ]
      },
      "file_extensions": [
        ".rs"
      ]
    },
    "semver": true,
    "setup": {
      "cc_toolchains": true,
      "flags": [
        "build --@rules_dx//config:clippy_output_diagnostics=true",
        "build --@rules_dx//config:rustc_output_diagnostics=true",
        "build:windows --@rules_dx//config:toolchain_linker_preference=rust",
        "build --@rules_dx//config:transitive_srcs_in_inputs=true",
        "build --@rules_dx//config:extra_rustc_flags=--deny=warnings",
        "build --@rules_dx//config:extra_exec_rustc_flags=--deny=warnings",
        "build --@rules_dx//config:cc_common_supports_path_mapping=true"
      ],
      "hubs": [
        {
          "ecosystem": "cargo",
          "extension": "@rules_dx//rust:extensions.bzl",
          "hub": "crates",
          "imports": "name",
          "lock": "Cargo.lock",
          "manifest": "Cargo.toml",
          "resolver": null,
          "state": null,
          "tag": "from_cargo"
        }
      ]
    },
    "title": "Rust",
    "tools": [
      "clippy",
      "rustc",
      "rustfmt"
    ]
  },
  "scala": {
    "depcheck": "scala",
    "docs": {
      "aspects": [
        "real_scala_docs_aspect"
      ],
      "bzl": "tools/docs/scala:aspect.bzl",
      "file_extensions": [
        ".scala"
      ]
    },
    "ecosystems": [
      "maven"
    ],
    "entry_points": [
      "scala_library",
      "scala_binary",
      "scala_test",
      "scala_fuzz_test",
      "scala_bench",
      "scala_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "maven_install.json"
    ],
    "manifests": [
      "libs.versions.toml"
    ],
    "name": "scala",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_scala_format_aspect"
        ],
        "lint": [
          "real_scala_lint_aspect"
        ],
        "typecheck": [
          "real_scala_typecheck_aspect"
        ]
      },
      "bzl": "scala/private/quality:scala.bzl",
      "classes": [
        "scala"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "scalafmt"
        ],
        "lint": [
          "scalafix",
          "typos"
        ],
        "typecheck": [
          "scalac"
        ]
      },
      "file_extensions": [
        ".sc",
        ".scala"
      ]
    },
    "semver": false,
    "title": "Scala",
    "tools": [
      "scalac",
      "scalafix",
      "scalafmt"
    ]
  },
  "sql": {
    "ecosystems": [],
    "entry_points": [
      "sql_library"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "sql",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_sql_format_aspect"
        ],
        "lint": [
          "real_sql_lint_aspect"
        ]
      },
      "bzl": "sql/private/quality:sql.bzl",
      "classes": [
        "sql"
      ],
      "file_extensions": [
        ".sql"
      ]
    },
    "title": "SQL",
    "tools": [
      "sqlfluff"
    ],
    "unsupported": {
      "windows_arm64": "unknown"
    }
  },
  "svelte": {
    "docs": {
      "aspects": [],
      "bzl": "tools/docs/components:aspect.bzl",
      "file_extensions": [
        ".svelte"
      ]
    },
    "ecosystems": [
      "npm"
    ],
    "entry_points": [
      "svelte_library",
      "svelte_build",
      "svelte_test",
      "svelte_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "pnpm-lock.yaml"
    ],
    "manifests": [
      "package.json"
    ],
    "name": "svelte",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "javascript/private/quality:js.bzl",
      "classes": [
        "svelte"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "prettier"
        ],
        "lint": [
          "eslint",
          "typos"
        ],
        "typecheck": [
          "tsc"
        ]
      },
      "file_extensions": [
        ".svelte"
      ]
    },
    "title": "Svelte",
    "tools": [
      "eslint"
    ]
  },
  "swift": {
    "commands": {
      "swift": "@rules_dx//swift/private/tools:swift"
    },
    "depcheck": "swift",
    "docs": {
      "aspects": [
        "real_swift_docs_aspect"
      ],
      "bzl": "tools/docs/swift:aspect.bzl",
      "file_extensions": [
        ".swift"
      ]
    },
    "ecosystems": [
      "swiftpm"
    ],
    "entry_points": [
      "swift_interop_hint",
      "swift_library",
      "swift_library_group",
      "swift_binary",
      "swift_test",
      "swift_fuzz_test",
      "swift_bench",
      "swift_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "Package.resolved"
    ],
    "manifests": [
      "Package.swift"
    ],
    "name": "swift",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_swift_format_aspect"
        ],
        "lint": [
          "real_swift_lint_aspect"
        ],
        "typecheck": [
          "real_swift_typecheck_aspect"
        ]
      },
      "bzl": "swift/private/quality:swift.bzl",
      "classes": [
        "swift"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "swift_format"
        ],
        "lint": [
          "swift_lint",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".swift"
      ]
    },
    "semver": false,
    "setup": {
      "cc_toolchains": true,
      "hubs": [
        {
          "ecosystem": "swiftpm",
          "extension": "@rules_dx//swift:extensions.bzl",
          "hub": "swiftpkg",
          "imports": "provides",
          "lock": "swiftpm.lock.json",
          "manifest": "Package.swift",
          "resolver": "@rules_dx//swift/private/tools/lock",
          "state": "Package.resolved",
          "tag": "lock"
        }
      ]
    },
    "title": "Swift",
    "toolchains": {
      "external": [
        "macos_arm64"
      ],
      "extra": [
        {
          "name": "windows",
          "platforms": [
            "windows_arm64",
            "windows_x86_64"
          ],
          "side": "both",
          "target": "@dx_swift_windows_{swift}//:swift_toolchain_exec",
          "type": "@rules_swift//toolchains:toolchain_type"
        }
      ],
      "pairs": "all",
      "platforms": [
        "linux_arm64",
        "linux_x86_64"
      ],
      "side": "both",
      "target": "@dx_swift_toolchain_impl//:swift_toolchain_{exec_swift}_{swift}",
      "target_settings": [
        "@rules_dx//config:toolchains_on"
      ],
      "type": "@rules_swift//toolchains:toolchain_type"
    },
    "tools": [
      "swift_format",
      "swift_lint"
    ]
  },
  "terraform": {
    "ecosystems": [],
    "entry_points": [
      "terraform_library",
      "terraform_provider"
    ],
    "family": "core",
    "limits": {
      "terraform_provider": {
        "reason": "the Terraform lock file has no archive of the provider for this platform",
        "title": "This Terraform provider"
      }
    },
    "lockfiles": [
      "terraform.lock.json",
      ".terraform.lock.hcl"
    ],
    "manifests": [
      "*.tf"
    ],
    "name": "terraform",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_terraform_format_aspect"
        ],
        "lint": [
          "real_terraform_lint_aspect"
        ],
        "typecheck": [
          "real_terraform_typecheck_aspect"
        ]
      },
      "bzl": "terraform/private/quality:terraform.bzl",
      "classes": [
        "terraform"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "tflint",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".tf",
        ".tfvars"
      ]
    },
    "setup": {
      "hubs": [
        {
          "ecosystem": "terraform",
          "extension": "@rules_dx//terraform:extensions.bzl",
          "hub": "dx_terraform_providers",
          "imports": "provides",
          "lock": "terraform.lock.json",
          "manifest": "*.tf",
          "resolver": "@rules_dx//terraform/private/tools/lock",
          "sources": [
            "*.tf.json"
          ],
          "state": ".terraform.lock.hcl",
          "tag": "lock"
        }
      ]
    },
    "title": "Terraform",
    "tools": [
      "terraform",
      "tflint",
      "trivy_config"
    ]
  },
  "thrift": {
    "ecosystems": [],
    "entry_points": [
      "thrift_library",
      "thrift_cc_library",
      "thrift_java_library",
      "thrift_rust_library"
    ],
    "family": "generation",
    "lockfiles": [],
    "manifests": [],
    "name": "thrift",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "lint": [
          "real_thrift_lint_aspect"
        ],
        "typecheck": [
          "real_thrift_typecheck_aspect"
        ]
      },
      "bzl": "core/quality:families/thrift.bzl",
      "classes": [
        "thrift"
      ],
      "defaults": {
        "audit": [],
        "format": [],
        "lint": [
          "thrift",
          "typos"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".thrift"
      ]
    },
    "title": "Thrift",
    "tools": [
      "thrift"
    ]
  },
  "typescript": {
    "commands": {
      "tsdk": "@rules_dx//typescript/private/ide:tsdk"
    },
    "depcheck": "ts",
    "docs": {
      "aspects": [
        "real_typescript_docs_aspect"
      ],
      "bzl": "tools/docs/typescript:aspect.bzl",
      "file_extensions": [
        ".cts",
        ".mts",
        ".ts",
        ".tsx"
      ]
    },
    "ecosystems": [
      "npm"
    ],
    "entry_points": [
      "typescript_library",
      "typescript_proto_library",
      "typescript_binary",
      "typescript_test",
      "typescript_bench",
      "typescript_fuzz_test",
      "typescript_playwright_test",
      "typescript_config",
      "typescript_doc_shard"
    ],
    "family": "core",
    "limits": {
      "typescript_playwright": {
        "platforms": [
          "linux_arm64",
          "linux_x86_64",
          "macos_arm64"
        ],
        "reason": "rules_dx has no Chromium pin for this platform",
        "title": "typescript_playwright_test"
      }
    },
    "lockfiles": [
      "pnpm-lock.yaml"
    ],
    "manifests": [
      "package.json"
    ],
    "name": "typescript",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "javascript/private/quality:js.bzl",
      "classes": [
        "tsx",
        "typescript"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "biome"
        ],
        "lint": [
          "biome",
          "typos"
        ],
        "typecheck": [
          "tsc"
        ]
      },
      "file_extensions": [
        ".cts",
        ".mts",
        ".ts",
        ".tsx"
      ]
    },
    "semver": true,
    "title": "TypeScript",
    "tools": [
      "biome",
      "eslint"
    ]
  },
  "vue": {
    "docs": {
      "aspects": [
        "real_components_docs_aspect"
      ],
      "bzl": "tools/docs/components:aspect.bzl",
      "file_extensions": [
        ".vue"
      ]
    },
    "ecosystems": [
      "npm"
    ],
    "entry_points": [
      "vue_library",
      "vue_build",
      "vue_test",
      "vue_doc_shard"
    ],
    "family": "core",
    "lockfiles": [
      "pnpm-lock.yaml"
    ],
    "manifests": [
      "package.json"
    ],
    "name": "vue",
    "pins": [],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "bzl": "javascript/private/quality:js.bzl",
      "classes": [
        "vue"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "prettier"
        ],
        "lint": [
          "eslint",
          "typos"
        ],
        "typecheck": [
          "tsc"
        ]
      },
      "file_extensions": [
        ".vue"
      ]
    },
    "title": "Vue",
    "tools": [
      "eslint"
    ]
  },
  "zig": {
    "depcheck": "zig",
    "docs": {
      "aspects": [
        "real_zig_docs_aspect"
      ],
      "bzl": "tools/docs/zig:aspect.bzl",
      "file_extensions": [
        ".zig"
      ]
    },
    "ecosystems": [
      "zig"
    ],
    "entry_points": [
      "zig_library",
      "zig_binary",
      "zig_test",
      "zig_bench",
      "zig_doc_shard"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [
      "build.zig.zon"
    ],
    "name": "zig",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64",
      "macos_arm64",
      "windows_arm64",
      "windows_x86_64"
    ],
    "quality": {
      "aspects": {
        "format": [
          "real_zig_format_aspect"
        ],
        "lint": [
          "real_zig_lint_aspect"
        ],
        "typecheck": [
          "real_zig_typecheck_aspect"
        ]
      },
      "bzl": "zig/private/quality:zig.bzl",
      "classes": [
        "zig"
      ],
      "defaults": {
        "audit": [],
        "format": [
          "zig_fmt"
        ],
        "lint": [
          "typos",
          "zig_ast_check"
        ],
        "typecheck": []
      },
      "file_extensions": [
        ".zig"
      ]
    },
    "semver": false,
    "setup": {
      "hubs": [
        {
          "ecosystem": "zig",
          "extension": "@rules_dx//zig:extensions.bzl",
          "hub": "zig",
          "imports": "provides",
          "lock": "zig.lock.json",
          "manifest": "build.zig.zon",
          "resolver": "@rules_dx//zig/private/tools/lock",
          "state": null,
          "tag": "lock"
        }
      ]
    },
    "title": "Zig",
    "toolchains": {
      "extra": [
        {
          "name": "default",
          "side": "target",
          "target": "@rules_zig//zig/target:{zig}-{zig_abi}",
          "type": "@rules_dx//zig:target_toolchain_type"
        },
        {
          "name": "abi_linux",
          "platforms": [
            "linux_arm64",
            "linux_x86_64"
          ],
          "side": "target",
          "target": "@rules_zig//zig/target:{zig}-{abi}",
          "type": "@rules_dx//zig:target_toolchain_type",
          "variants": {
            "abi": {
              "gnu": {
                "constraints": [
                  "@rules_dx//zig:abi_gnu"
                ]
              },
              "musl": {
                "constraints": [
                  "@rules_dx//zig:abi_musl"
                ]
              },
              "none": {
                "constraints": [
                  "@rules_dx//zig:abi_none"
                ]
              }
            }
          }
        },
        {
          "name": "abi_macos",
          "platforms": [
            "macos_arm64",
            "macos_x86_64"
          ],
          "side": "target",
          "target": "@rules_zig//zig/target:{zig}-{abi}",
          "type": "@rules_dx//zig:target_toolchain_type",
          "variants": {
            "abi": {
              "none": {
                "constraints": [
                  "@rules_dx//zig:abi_none"
                ]
              }
            }
          }
        },
        {
          "name": "abi_windows",
          "platforms": [
            "windows_arm64",
            "windows_x86_64"
          ],
          "side": "target",
          "target": "@rules_zig//zig/target:{zig}-{abi}",
          "type": "@rules_dx//zig:target_toolchain_type",
          "variants": {
            "abi": {
              "gnu": {
                "constraints": [
                  "@rules_dx//zig:abi_gnu"
                ]
              },
              "none": {
                "constraints": [
                  "@rules_dx//zig:abi_none"
                ]
              }
            }
          }
        },
        {
          "name": "wasm",
          "platforms": [
            "wasip1_wasm32",
            "web_wasm32"
          ],
          "side": "target",
          "target": "@rules_dx//zig/private/wasm:{platform}",
          "type": "@rules_dx//zig:target_toolchain_type"
        }
      ],
      "platforms": [
        "linux_arm64",
        "linux_x86_64",
        "macos_arm64",
        "macos_x86_64",
        "windows_arm64",
        "windows_x86_64"
      ],
      "target": "@zig_0.17.1_{zig}//:zig_toolchain",
      "target_settings": [
        "@rules_dx//config:toolchains_on"
      ],
      "type": "@rules_dx//zig:toolchain_type"
    },
    "tools": [
      "zig_fmt"
    ]
  }
}""")

CORE_FAMILIES = json.decode("""{
  "core": {
    "classes": [
      "github_workflow"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "yamlfmt"
      ],
      "lint": [
        "actionlint",
        "zizmor"
      ],
      "typecheck": []
    }
  },
  "css": {
    "classes": [
      "css",
      "less",
      "scss"
    ]
  },
  "cue": {
    "classes": [
      "cue"
    ]
  },
  "gherkin": {
    "classes": [
      "gherkin"
    ]
  },
  "go_module": {
    "classes": [
      "go_module"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "modfmt"
      ],
      "lint": [
        "typos"
      ],
      "typecheck": []
    }
  },
  "graphql": {
    "classes": [
      "graphql"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "prettier"
      ],
      "lint": [
        "typos"
      ],
      "typecheck": []
    }
  },
  "html": {
    "classes": [
      "html"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "prettier"
      ],
      "lint": [
        "typos"
      ],
      "typecheck": []
    }
  },
  "html_template": {
    "classes": [
      "html_template"
    ]
  },
  "json": {
    "classes": [
      "json",
      "json5",
      "jsonc"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "biome"
      ],
      "lint": [
        "biome"
      ],
      "typecheck": []
    }
  },
  "jsonnet": {
    "classes": [
      "jsonnet"
    ]
  },
  "jupyter": {
    "classes": [
      "jupyter"
    ],
    "defaults": {
      "audit": [],
      "format": [],
      "lint": [
        "notebook_outputs",
        "typos"
      ],
      "typecheck": []
    }
  },
  "latex": {
    "classes": [
      "latex"
    ]
  },
  "markdown": {
    "classes": [
      "markdown"
    ],
    "defaults": {
      "audit": [],
      "format": [],
      "lint": [
        "lychee",
        "markdown_check",
        "typos"
      ],
      "typecheck": []
    }
  },
  "nix": {
    "classes": [
      "nix"
    ],
    "defaults": {
      "audit": [],
      "format": [],
      "lint": [
        "deadnix",
        "typos"
      ],
      "typecheck": []
    }
  },
  "objc": {
    "classes": [
      "objc",
      "objcpp"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "clang_format"
      ],
      "lint": [
        "typos"
      ],
      "typecheck": [
        "clang_syntax"
      ]
    }
  },
  "oci_image": {
    "classes": [
      "oci_image"
    ],
    "defaults": {
      "audit": [],
      "format": [],
      "lint": [
        "trivy_image_config"
      ],
      "typecheck": [
        "container_structure_test"
      ]
    }
  },
  "pkl": {
    "classes": [
      "pkl"
    ]
  },
  "protobuf": {
    "classes": [
      "protobuf"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "buf"
      ],
      "lint": [
        "buf",
        "typos"
      ],
      "typecheck": []
    }
  },
  "rst": {
    "classes": [
      "rst"
    ]
  },
  "shell": {
    "classes": [
      "shell"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "shfmt"
      ],
      "lint": [
        "shellcheck",
        "typos"
      ],
      "typecheck": []
    }
  },
  "starlark": {
    "classes": [
      "starlark"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "buildifier"
      ],
      "lint": [
        "buildifier",
        "typos"
      ],
      "typecheck": []
    }
  },
  "text": {
    "classes": [
      "text"
    ],
    "defaults": {
      "audit": [],
      "format": [],
      "lint": [
        "keep_sorted",
        "typos"
      ],
      "typecheck": []
    }
  },
  "toml": {
    "classes": [
      "toml"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "tombi"
      ],
      "lint": [
        "tombi",
        "typos"
      ],
      "typecheck": []
    }
  },
  "typst": {
    "classes": [
      "typst"
    ]
  },
  "xml": {
    "classes": [
      "xml"
    ],
    "defaults": {
      "audit": [],
      "format": [],
      "lint": [
        "typos",
        "xml_check"
      ],
      "typecheck": []
    }
  },
  "yaml": {
    "classes": [
      "yaml"
    ],
    "defaults": {
      "audit": [],
      "format": [
        "yamlfmt"
      ],
      "lint": [
        "yamllint"
      ],
      "typecheck": []
    }
  }
}""")

NON_LANGUAGES = json.decode("""{
  "appimage": {
    "ecosystems": [],
    "entry_points": [
      "AppImageInfo",
      "appimage_package"
    ],
    "family": "core",
    "lockfiles": [],
    "manifests": [],
    "name": "appimage",
    "pins": [
      "pins.json"
    ],
    "platforms": [
      "linux_arm64",
      "linux_x86_64"
    ],
    "title": "AppImage",
    "tools": [],
    "unsupported": {
      "macos_arm64": "AppImage is a Linux format",
      "windows_arm64": "AppImage is a Linux format",
      "windows_x86_64": "AppImage is a Linux format"
    }
  }
}""")
