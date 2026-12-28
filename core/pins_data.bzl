"""Generated from every dx_pins tag by //core/modules:pins_data; refresh with dx run //core/modules:update_pins_data."""

load("//core/pins:dx_android.bzl", _dx_android = "DATA")
load("//core/pins:dx_appimage.bzl", _dx_appimage = "DATA")
load("//core/pins:dx_apple.bzl", _dx_apple = "DATA")
load("//core/pins:dx_bep.bzl", _dx_bep = "DATA")
load("//core/pins:dx_cc_gcc.bzl", _dx_cc_gcc = "DATA")
load("//core/pins:dx_cosign.bzl", _dx_cosign = "DATA")
load("//core/pins:dx_cuda.bzl", _dx_cuda = "DATA")
load("//core/pins:dx_d.bzl", _dx_d = "DATA")
load("//core/pins:dx_deploy.bzl", _dx_deploy = "DATA")
load("//core/pins:dx_doxygen.bzl", _dx_doxygen = "DATA")
load("//core/pins:dx_elixir.bzl", _dx_elixir = "DATA")
load("//core/pins:dx_erlang.bzl", _dx_erlang = "DATA")
load("//core/pins:dx_fortran.bzl", _dx_fortran = "DATA")
load("//core/pins:dx_haskell.bzl", _dx_haskell = "DATA")
load("//core/pins:dx_jammy.bzl", _dx_jammy = "DATA")
load("//core/pins:dx_julia.bzl", _dx_julia = "DATA")
load("//core/pins:dx_msix.bzl", _dx_msix = "DATA")
load("//core/pins:dx_ocaml.bzl", _dx_ocaml = "DATA")
load("//core/pins:dx_patchelf.bzl", _dx_patchelf = "DATA")
load("//core/pins:dx_playwright.bzl", _dx_playwright = "DATA")
load("//core/pins:dx_portable_git.bzl", _dx_portable_git = "DATA")
load("//core/pins:dx_python.bzl", _dx_python = "DATA")
load("//core/pins:dx_qt.bzl", _dx_qt = "DATA")
load("//core/pins:dx_ruby.bzl", _dx_ruby = "DATA")
load("//core/pins:dx_rust.bzl", _dx_rust = "DATA")
load("//core/pins:dx_sbom.bzl", _dx_sbom = "DATA")
load("//core/pins:dx_seven_zip.bzl", _dx_seven_zip = "DATA")

visibility("//...")

PINS = {
    "dx_cmake": {
        "cells": {
            "linux_arm64": {
                "binary": "bin/cmake",
                "executable": True,
                "sha256": "3bec208f11ed96c173032eeaf97937c54dd246acefee22acd7794a6b4e70d536",
                "strip_prefix": "cmake-4.5.1-linux-aarch64",
                "urls": [
                    "https://github.com/Kitware/CMake/releases/download/v4.5.1/cmake-4.5.1-linux-aarch64.tar.gz",
                ],
            },
            "linux_x86_64": {
                "binary": "bin/cmake",
                "executable": True,
                "sha256": "83b71181fb62b4fe8f26067a9321448572e7a43bd04ff6c7f54a24c33698f16d",
                "strip_prefix": "cmake-4.5.1-linux-x86_64",
                "urls": [
                    "https://github.com/Kitware/CMake/releases/download/v4.5.1/cmake-4.5.1-linux-x86_64.tar.gz",
                ],
            },
            "macos_arm64": {
                "binary": "bin/cmake",
                "executable": True,
                "sha256": "e1fb288543e4eb2a410e385ecebc64323bda51f0205782f2b094ccd5d572ca2d",
                "strip_prefix": "cmake-4.5.1-macos-universal/CMake.app/Contents",
                "urls": [
                    "https://github.com/Kitware/CMake/releases/download/v4.5.1/cmake-4.5.1-macos-universal.tar.gz",
                ],
            },
            "windows_arm64": {
                "binary": "bin/cmake.exe",
                "sha256": "6782f11382941bb85c406eb3bd32a702222d8956535ae9cec5ee77395be2cc78",
                "strip_prefix": "cmake-4.5.1-windows-arm64",
                "urls": [
                    "https://github.com/Kitware/CMake/releases/download/v4.5.1/cmake-4.5.1-windows-arm64.zip",
                ],
            },
            "windows_x86_64": {
                "binary": "bin/cmake.exe",
                "sha256": "bfe6eadb245dc8213e0d3feea316b520cb2aae92f5667ffd76059ba6b05c430c",
                "strip_prefix": "cmake-4.5.1-windows-x86_64",
                "urls": [
                    "https://github.com/Kitware/CMake/releases/download/v4.5.1/cmake-4.5.1-windows-x86_64.zip",
                ],
            },
        },
        "version": "4.5.1",
    },
    "dx_coreutils": {
        "cells": {
            "linux_arm64": {
                "binary": "coreutils",
                "executable": True,
                "sha256": "614a0224ea49f85020cfc30ca980599965fa8501131f9588db4fa41c125a7805",
                "strip_prefix": "coreutils-0.12.0-aarch64-unknown-linux-musl",
                "urls": [
                    "https://github.com/uutils/coreutils/releases/download/0.12.0/coreutils-0.12.0-aarch64-unknown-linux-musl.tar.gz",
                ],
            },
            "linux_x86_64": {
                "binary": "coreutils",
                "executable": True,
                "sha256": "9b555b01457279bcc3e46753f0ef324fd3d02a0535111200a4632d1297263b54",
                "strip_prefix": "coreutils-0.12.0-x86_64-unknown-linux-musl",
                "urls": [
                    "https://github.com/uutils/coreutils/releases/download/0.12.0/coreutils-0.12.0-x86_64-unknown-linux-musl.tar.gz",
                ],
            },
            "macos_arm64": {
                "binary": "coreutils",
                "executable": True,
                "sha256": "7caea447564405b3eb50cce2a89d314df07d1b7a67090dc4cc7c82eba7014052",
                "strip_prefix": "coreutils-0.12.0-aarch64-apple-darwin",
                "urls": [
                    "https://github.com/uutils/coreutils/releases/download/0.12.0/coreutils-0.12.0-aarch64-apple-darwin.tar.gz",
                ],
            },
            "macos_x86_64": {
                "binary": "coreutils",
                "executable": True,
                "sha256": "a845b274f91c23b779f097e15045f4bf7cbcf99d6e62e6878d9db816e6887586",
                "strip_prefix": "coreutils-0.12.0-x86_64-apple-darwin",
                "urls": [
                    "https://github.com/uutils/coreutils/releases/download/0.12.0/coreutils-0.12.0-x86_64-apple-darwin.tar.gz",
                ],
            },
            "windows_arm64": {
                "binary": "coreutils.exe",
                "sha256": "3ee5621c16ccb290ac3a419613afc14879f1e81db7cdb21a0034e32c71eec565",
                "strip_prefix": "coreutils-0.12.0-aarch64-pc-windows-msvc",
                "urls": [
                    "https://github.com/uutils/coreutils/releases/download/0.12.0/coreutils-0.12.0-aarch64-pc-windows-msvc.zip",
                ],
            },
            "windows_x86_64": {
                "binary": "coreutils.exe",
                "sha256": "45d6760c136ef42cdba1e2dbb492b0858be98099d6c7fb3e300a3adcfbc54cfe",
                "strip_prefix": "coreutils-0.12.0-x86_64-pc-windows-msvc",
                "urls": [
                    "https://github.com/uutils/coreutils/releases/download/0.12.0/coreutils-0.12.0-x86_64-pc-windows-msvc.zip",
                ],
            },
        },
        "version": "0.12.0",
    },
    "dx_fortran_toolchains": {
        "archives": {
            "flang_rt": {
                "sha256": "f9e10ffc4fa8ef620094085a6d9e6c63749726ce5e6b7e343d4819b3ad3df04c",
                "strip_prefix": "llvm-project-23.1.8.src",
                "urls": [
                    "https://github.com/hermeticbuild/llvm-redist/releases/download/llvmorg-23.1.8-r1/llvm-project-23.1.8.src.tar.zst",
                ],
                "version": "23.1.8",
            },
            "rules_fortran": {
                "sha256": "94328baa9c49617dcd9f203b4d1bbacdb5b04e939ea08d21023ce3bb940aedfa",
                "strip_prefix": "rules_fortran-366f16ba04e0f6560b319b85db17132a273223f1",
                "urls": [
                    "https://github.com/miinso/rules_fortran/archive/366f16ba04e0f6560b319b85db17132a273223f1.tar.gz",
                ],
                "version": "366f16ba04e0f6560b319b85db17132a273223f1",
            },
        },
        "cells": {
            "linux_arm64": {
                "binary": "bin/flang",
                "sha256": "ef4041e6585efd995a77ab1e19b7b7b7018ce3ab2ee291517b75f896921946e3",
                "urls": [
                    "https://github.com/hermeticbuild/hermetic-llvm/releases/download/llvm-23.1.8-1/flang-toolchain-23.1.8-linux-arm64-musl.tar.zst",
                ],
            },
            "linux_x86_64": {
                "binary": "bin/flang",
                "sha256": "036da7da829b91634ba149d6dc24125e5ce444186100449b1aa9aaa81eb88a34",
                "urls": [
                    "https://github.com/hermeticbuild/hermetic-llvm/releases/download/llvm-23.1.8-1/flang-toolchain-23.1.8-linux-amd64-musl.tar.zst",
                ],
            },
            "macos_arm64": {
                "binary": "bin/flang",
                "sha256": "834aa021c639cc2e202a29b2210521b0f7a8fc16c406a181af55072fab77195f",
                "urls": [
                    "https://github.com/hermeticbuild/hermetic-llvm/releases/download/llvm-23.1.8-1/flang-toolchain-23.1.8-darwin-arm64.tar.zst",
                ],
            },
        },
        "version": "23.1.8",
    },
    "dx_grpc_java_plugin": {
        "archives": {
            "dx_error_prone": {
                "sha256": "0b5a5cbf2b0c99137dcd654e9cf38d3abd9a9aaac1e7e58b059d0a5215f5196b",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/com/google/errorprone/error_prone_core/2.49.0/error_prone_core-2.49.0-with-dependencies.jar",
                ],
                "version": "2.49.0",
            },
            "dx_error_prone_dataflow": {
                "sha256": "10434fba4e53f55fa9c76904cde414b918932548c9dfc4e2d634ac05ff7a7d10",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/io/github/eisop/dataflow-errorprone/3.41.0-eisop1/dataflow-errorprone-3.41.0-eisop1.jar",
                ],
                "version": "3.41.0-eisop1",
            },
            "dx_gradle": {
                "sha256": "b2e9488498a2495d12f499d55c9a16fc48b1961ef051d384e13276e333de9f9b",
                "type": "file",
                "urls": [
                    "https://services.gradle.org/distributions/gradle-9.9.4-bin.zip",
                ],
                "version": "9.9.4",
            },
            "dx_gradle_wrapper": {
                "sha256": "621008afc4f5d59357fcf06ffa644dd5aade5e091bdc363742710445f73cdaf8",
                "type": "jar",
                "urls": [
                    "https://raw.githubusercontent.com/gradle/gradle/v9.9.4/gradle/wrapper/gradle-wrapper.jar",
                ],
                "version": "9.9.4",
            },
            "dx_java17_classes_linux_arm64": {
                "sha256": "aa21c1ce1ae19bd95538f94c177cd0392c697687c669a21bdd32b151fba58a80",
                "strip_prefix": "jdk-17.0.21.1-lite",
                "urls": [
                    "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-linux-aarch64-lite.tar.gz",
                ],
                "version": "17.0.21.1+5",
            },
            "dx_java17_classes_linux_x86_64": {
                "sha256": "fc3336f354d26d8ebd28f19a945cf3e0139a32087b313e5384620e2da4a9178c",
                "strip_prefix": "jdk-17.0.21.1-lite",
                "urls": [
                    "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-linux-amd64-lite.tar.gz",
                ],
                "version": "17.0.21.1+5",
            },
            "dx_java17_classes_macos_arm64": {
                "sha256": "05258e8488589f790f26401885cff6ffc244bf41c0ad65e089851e4685eb8040",
                "strip_prefix": "jdk-17.0.21.1-lite.jdk",
                "urls": [
                    "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-macos-aarch64-lite.tar.gz",
                ],
                "version": "17.0.21.1+5",
            },
            "dx_java17_classes_macos_x86_64": {
                "sha256": "4a6927a3f707a76ed90944bada9211b8ac4a76bf51d9c60287e62bc78dcfbd73",
                "strip_prefix": "jdk-17.0.21.1-lite.jdk",
                "urls": [
                    "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-macos-amd64-lite.tar.gz",
                ],
                "version": "17.0.21.1+5",
            },
            "dx_java17_classes_windows_arm64": {
                "sha256": "3a49b32476a0f4cffa22b8f3d3926731a06fc461736b4f1eac6aa1ba3a384649",
                "strip_prefix": "jdk-17.0.21.1-lite",
                "urls": [
                    "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-windows-aarch64-lite.zip",
                ],
                "version": "17.0.21.1+5",
            },
            "dx_java17_classes_windows_x86_64": {
                "sha256": "508582e96487cd22290e51ace43f6d3387308ac79a08c96e8b433324cbda8989",
                "strip_prefix": "jdk-17.0.21.1-lite",
                "urls": [
                    "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-windows-amd64-lite.zip",
                ],
                "version": "17.0.21.1+5",
            },
            "dx_javabuilder_blaze_javac_main": {
                "path": "src/java_tools/buildjar/java/com/google/devtools/build/buildjar/javac/BlazeJavacMain.java",
                "sha256": "ae01eb63303689401d2ce36dba2668d1feb253ce3a8fba1ccaef2e8b23edc6f1",
                "type": "file",
                "urls": [
                    "https://raw.githubusercontent.com/bazelbuild/bazel/03f98ec855ba2cddafcff3b199b3dc87a89dc98d/src/java_tools/buildjar/java/com/google/devtools/build/buildjar/javac/BlazeJavacMain.java",
                ],
                "version": "v23.0",
            },
            "dx_javabuilder_build_request": {
                "path": "src/java_tools/buildjar/java/com/google/devtools/build/buildjar/JavaLibraryBuildRequest.java",
                "sha256": "15d495c367c0dc986f044717b5e43088f684747a95db5aaba750cef8dddde595",
                "type": "file",
                "urls": [
                    "https://raw.githubusercontent.com/bazelbuild/bazel/03f98ec855ba2cddafcff3b199b3dc87a89dc98d/src/java_tools/buildjar/java/com/google/devtools/build/buildjar/JavaLibraryBuildRequest.java",
                ],
                "version": "v23.0",
            },
            "dx_javabuilder_jacoco_processor": {
                "path": "src/java_tools/buildjar/java/com/google/devtools/build/buildjar/instrumentation/JacocoInstrumentationProcessor.java",
                "sha256": "965c043753d2c9410fdf475ad8237dcfe47f282d6f3ceb544fb29cc21ba3730b",
                "type": "file",
                "urls": [
                    "https://raw.githubusercontent.com/bazelbuild/bazel/03f98ec855ba2cddafcff3b199b3dc87a89dc98d/src/java_tools/buildjar/java/com/google/devtools/build/buildjar/instrumentation/JacocoInstrumentationProcessor.java",
                ],
                "version": "v23.0",
            },
            "dx_jazzer": {
                "sha256": "8bdeac017bcd3d9473c9772fac62111c4df830188571def1d001a1b743a62b2f",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/com/code-intelligence/jazzer/0.30.0/jazzer-0.30.0.jar",
                ],
                "version": "0.30.0",
            },
            "dx_jazzer_api": {
                "sha256": "d36a725cfedcb7f3590206866cc2836f84d12afccf7c98912f5c720e4d2208d7",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/com/code-intelligence/jazzer-api/0.30.0/jazzer-api-0.30.0.jar",
                ],
                "version": "0.30.0",
            },
            "dx_jmh_asm": {
                "sha256": "0df97574914aee92fd349d0cb4e00f3345d45b2c239e0bb50f0a90ead47888e0",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/ow2/asm/asm/9.0/asm-9.0.jar",
                ],
                "version": "9.0",
            },
            "dx_jmh_commons_math3": {
                "sha256": "1e56d7b058d28b65abd256b8458e3885b674c1d588fa43cd7d1cbb9c7ef2b308",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/apache/commons/commons-math3/3.6.1/commons-math3-3.6.1.jar",
                ],
                "version": "3.6.1",
            },
            "dx_jmh_core": {
                "sha256": "dc0eaf2bbf0036a70b60798c785d6e03a9daf06b68b8edb0f1ba9eb3421baeb3",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-core/1.37/jmh-core-1.37.jar",
                ],
                "version": "1.37",
            },
            "dx_jmh_generator_annprocess": {
                "sha256": "6a5604b5b804e0daca1145df1077609321687734a8b49387e49f10557c186c77",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-generator-annprocess/1.37/jmh-generator-annprocess-1.37.jar",
                ],
                "version": "1.37",
            },
            "dx_jmh_generator_asm": {
                "sha256": "de29bacc5c3a413215800f57de9017fdda1b3cb6e5359ea0c84ebe13c9610222",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-generator-asm/1.37/jmh-generator-asm-1.37.jar",
                ],
                "version": "1.37",
            },
            "dx_jmh_generator_bytecode": {
                "sha256": "619b3d15a5e8bfc4ec49d3b7a64dbed053a0ca8625820a49a4f869d1b8c71d09",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-generator-bytecode/1.37/jmh-generator-bytecode-1.37.jar",
                ],
                "version": "1.37",
            },
            "dx_jmh_generator_reflection": {
                "sha256": "a0421dbbe5e77690df2dfdef98618b62852d816bbb814c5cbd0b4d464bff32b0",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-generator-reflection/1.37/jmh-generator-reflection-1.37.jar",
                ],
                "version": "1.37",
            },
            "dx_jmh_jopt_simple": {
                "sha256": "df26cc58f235f477db07f753ba5a3ab243ebe5789d9f89ecf68dd62ea9a66c28",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/net/sf/jopt-simple/jopt-simple/5.0.4/jopt-simple-5.0.4.jar",
                ],
                "version": "5.0.4",
            },
            "dx_junit_apiguardian_api": {
                "sha256": "b509448ac506d607319f182537f0b35d71007582ec741832a1f111e5b5b70b38",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/apiguardian/apiguardian-api/1.1.2/apiguardian-api-1.1.2.jar",
                ],
                "version": "1.1.2",
            },
            "dx_junit_platform_commons": {
                "sha256": "a4774ae923c109544034aeae7c762cf017fbcdd1342403ba90e0921984b608c3",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/junit/platform/junit-platform-commons/6.1.3/junit-platform-commons-6.1.3.jar",
                ],
                "version": "6.1.3",
            },
            "dx_junit_platform_engine": {
                "sha256": "21ad7ad3a35beda16387979317be1833a72a71d812f9a66ee4b9a7bafb56334c",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/junit/platform/junit-platform-engine/6.1.3/junit-platform-engine-6.1.3.jar",
                ],
                "version": "6.1.3",
            },
            "dx_junit_platform_launcher": {
                "sha256": "1dec64b1fc0b7c47a11302aa5b4d37d8160c041b396e27067709ce775601a7b6",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/junit/platform/junit-platform-launcher/6.1.3/junit-platform-launcher-6.1.3.jar",
                ],
                "version": "6.1.3",
            },
            "dx_pmd_core_src": {
                "sha256": "dc789e1ad76b2857d56a6d3dfa49c0a2e9c496326844e3beb77fe488f67d38e3",
                "type": "zip",
                "urls": [
                    "https://maven-central.storage-download.googleapis.com/maven2/net/sourceforge/pmd/pmd-core/7.29.0/pmd-core-7.29.0-sources.jar",
                    "https://repo1.maven.org/maven2/net/sourceforge/pmd/pmd-core/7.29.0/pmd-core-7.29.0-sources.jar",
                ],
                "version": "7.29.0",
            },
            "dx_sbt_launch": {
                "sha256": "0468fd6c76774fed16639f62354796102b49199bf1f2b6371a0e1449f20d1c75",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/scala-sbt/sbt-launch/2.1.4/sbt-launch-2.1.4.jar",
                ],
                "version": "2.1.4",
            },
            "dx_sbt_test_interface": {
                "sha256": "15f70b38bb95f3002fec9aea54030f19bb4ecfbad64c67424b5e5fea09cd749e",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/scala-sbt/test-interface/1.0/test-interface-1.0.jar",
                ],
                "version": "1.0",
            },
            "dx_thrift_commons_lang3": {
                "sha256": "4eeeae8d20c078abb64b015ec158add383ac581571cddc45c68f0c9ae0230720",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/apache/commons/commons-lang3/3.18.0/commons-lang3-3.18.0.jar",
                ],
                "version": "3.18.0",
            },
            "dx_thrift_slf4j": {
                "sha256": "7b751d952061954d5abfed7181c1f645d336091b679891591d63329c622eb832",
                "type": "jar",
                "urls": [
                    "https://repo1.maven.org/maven2/org/slf4j/slf4j-api/2.0.17/slf4j-api-2.0.17.jar",
                ],
                "version": "2.0.17",
            },
        },
        "cells": {
            "linux_arm64": {
                "binary": "protoc-gen-grpc-java",
                "sha256": "d9357761b4e69ddc7abec3d3a80e1096b5eda3e25d6ed6d0b1ead07066600a86",
                "urls": [
                    "https://repo1.maven.org/maven2/io/grpc/protoc-gen-grpc-java/1.84.0/protoc-gen-grpc-java-1.84.0-linux-aarch_64.exe",
                ],
            },
            "linux_x86_64": {
                "binary": "protoc-gen-grpc-java",
                "sha256": "907c2d4efc2bae9b21cada75c31b36f3821e15b7be96311e214a6be65bcd20aa",
                "urls": [
                    "https://repo1.maven.org/maven2/io/grpc/protoc-gen-grpc-java/1.84.0/protoc-gen-grpc-java-1.84.0-linux-x86_64.exe",
                ],
            },
            "macos_arm64": {
                "binary": "protoc-gen-grpc-java",
                "sha256": "49aab9e56a30a8484e9c32d36be12a351d5783e00bdaafe9ec2c2fd8c9029504",
                "urls": [
                    "https://repo1.maven.org/maven2/io/grpc/protoc-gen-grpc-java/1.84.0/protoc-gen-grpc-java-1.84.0-osx-aarch_64.exe",
                ],
            },
            "macos_x86_64": {
                "binary": "protoc-gen-grpc-java",
                "sha256": "49aab9e56a30a8484e9c32d36be12a351d5783e00bdaafe9ec2c2fd8c9029504",
                "urls": [
                    "https://repo1.maven.org/maven2/io/grpc/protoc-gen-grpc-java/1.84.0/protoc-gen-grpc-java-1.84.0-osx-x86_64.exe",
                ],
            },
            "windows_x86_64": {
                "binary": "protoc-gen-grpc-java.exe",
                "sha256": "1d0b584f436c2521542a98914d8e6c42ba0aa5d86b459bc632e4c3884a3b5d4d",
                "urls": [
                    "https://repo1.maven.org/maven2/io/grpc/protoc-gen-grpc-java/1.84.0/protoc-gen-grpc-java-1.84.0-windows-x86_64.exe",
                ],
            },
        },
        "version": "1.84.0",
    },
    "dx_luals": {
        "archives": {
            "dx_ldoc": {
                "sha256": "4469cd74c8c7f51d3b9ce802d2239ba2b09d3d3a11273c3a5abdf273a0a53531",
                "strip_prefix": "ldoc-1.5.0",
                "urls": [
                    "https://github.com/lunarmodules/LDoc/archive/refs/tags/v1.5.0.tar.gz",
                ],
                "version": "1.5.0",
            },
            "dx_luacats_busted": {
                "sha256": "c33499e7be61511ac48f4815777c3df55322d0ee61fd92c223921999e5543ce8",
                "strip_prefix": "busted-5ed85d0e016a5eb5eca097aa52905eedf1b180f1",
                "urls": [
                    "https://github.com/LuaCATS/busted/archive/5ed85d0e016a5eb5eca097aa52905eedf1b180f1.tar.gz",
                ],
                "version": "5ed85d0e016a5eb5eca097aa52905eedf1b180f1",
            },
            "dx_luacats_luassert": {
                "sha256": "236ee34400c553924803a0ce155d3b7d6f0fe4e5577f5eb34b91f96e9f42cea5",
                "strip_prefix": "luassert-d3528bb679302cbfdedefabb37064515ab95f7b9",
                "urls": [
                    "https://github.com/LuaCATS/luassert/archive/d3528bb679302cbfdedefabb37064515ab95f7b9.tar.gz",
                ],
                "version": "d3528bb679302cbfdedefabb37064515ab95f7b9",
            },
            "dx_luacov": {
                "sha256": "791a4a93a21b7288b1555cda8b7ad1ee0540ea606bd5dcc1028e76eeaec0e3d3",
                "strip_prefix": "luacov-0.17.0",
                "urls": [
                    "https://github.com/lunarmodules/luacov/archive/refs/tags/v0.17.0.tar.gz",
                ],
                "version": "0.17.0",
            },
            "dx_luacov_reporter_lcov": {
                "sha256": "e450b209e54eea225546e8bdc5bb10bb9ba2e6d26200cfd7818031f6ef3c4640",
                "strip_prefix": "luacov-reporter-lcov-0.2",
                "urls": [
                    "https://github.com/daurnimator/luacov-reporter-lcov/archive/refs/tags/v0.2.tar.gz",
                ],
                "version": "0.2",
            },
            "dx_luafilesystem": {
                "sha256": "1142c1876e999b3e28d1c236bf21ffd9b023018e336ac25120fb5373aade1450",
                "strip_prefix": "luafilesystem-1_9_0",
                "urls": [
                    "https://github.com/lunarmodules/luafilesystem/archive/refs/tags/v1_9_0.tar.gz",
                ],
                "version": "1_9_0",
            },
            "dx_penlight": {
                "sha256": "b7a2c3e65799a649d29e9927a337f99cca2a5fc46367a0ce101435be74e53b39",
                "strip_prefix": "Penlight-1.15.0",
                "urls": [
                    "https://github.com/lunarmodules/Penlight/archive/refs/tags/1.15.0.tar.gz",
                ],
                "version": "1.15.0",
            },
            "lua_app_inspect": {
                "sha256": "43386a613f9916186af4919f36392d8b8dad8c4428a5f8c85ebac80acba71eeb",
                "strip_prefix": "inspect.lua-3.1.3",
                "urls": [
                    "https://github.com/kikito/inspect.lua/archive/refs/tags/v3.1.3.tar.gz",
                ],
                "version": "3.1.3",
            },
        },
        "cells": {
            "linux_arm64": {
                "binary": "bin/lua-language-server",
                "sha256": "17b8e401a874440adeb649e5024c364f2bb9d15156c74a40e56d1ae9a1b2e4f2",
                "urls": [
                    "https://github.com/LuaLS/lua-language-server/releases/download/3.19.2/lua-language-server-3.19.2-linux-arm64.tar.gz",
                ],
            },
            "linux_x86_64": {
                "binary": "bin/lua-language-server",
                "sha256": "93ad326b10f6c00911dd8c450fa098332dbd8f9f45d1052f5636a2d54479b947",
                "urls": [
                    "https://github.com/LuaLS/lua-language-server/releases/download/3.19.2/lua-language-server-3.19.2-linux-x64.tar.gz",
                ],
            },
            "macos_arm64": {
                "binary": "bin/lua-language-server",
                "sha256": "79149584320a23bd5fcd5bc31f47a1975acd8a4560a0e89036bb1016fa61687f",
                "urls": [
                    "https://github.com/LuaLS/lua-language-server/releases/download/3.19.2/lua-language-server-3.19.2-darwin-arm64.tar.gz",
                ],
            },
            "macos_x86_64": {
                "binary": "bin/lua-language-server",
                "sha256": "6f2174ece5ec63bcd9d5b22b2c902445c1cd9045fafe48c62602448ebf4c09cc",
                "urls": [
                    "https://github.com/LuaLS/lua-language-server/releases/download/3.19.2/lua-language-server-3.19.2-darwin-x64.tar.gz",
                ],
            },
            "windows_x86_64": {
                "binary": "bin/lua-language-server.exe",
                "sha256": "4a3dc851b3b31e7b75a23f645d1ba4a2137579a55f5fa4edbb17a3e2a6254044",
                "urls": [
                    "https://github.com/LuaLS/lua-language-server/releases/download/3.19.2/lua-language-server-3.19.2-win32-x64.zip",
                ],
            },
        },
        "version": "3.19.2",
    },
    "dx_msys2": {
        "cells": {
            "windows_x86_64": {
                "binary": "usr/bin/bash.exe",
                "files": {
                    "etc/fstab": "none / cygdrive binary,posix=0,noacl,user 0 0\nnone /tmp usertemp binary,posix=0,noacl 0 0\n",
                },
                "overlays": [
                    {
                        "sha256": "7902c8ce3d4dd69a0f5e98dc9d5c83c17b23314ba486169db57ef6e2835ce3b6",
                        "type": "tar.zst",
                        "urls": [
                            "https://repo.msys2.org/msys/x86_64/diffutils-3.12-1-x86_64.pkg.tar.zst",
                        ],
                    },
                ],
                "sha256": "8a2095647afbf799d113d0cae35f7544589d059819042635504e75bd2179bd02",
                "strip_prefix": "msys64",
                "urls": [
                    "https://github.com/msys2/msys2-installer/releases/download/2026-09-27/msys2-base-x86_64-20260927.tar.zst",
                ],
            },
        },
        "version": "20260927",
    },
    "dx_ninja": {
        "archives": {
            "rules_foreign_cc": {
                "sha256": "3d089c46c1bbd7da10446de457ae3cfbe7b0cfae8836d6225f62a15c90134caa",
                "strip_prefix": "rules_foreign_cc-0.17.0",
                "urls": [
                    "https://github.com/bazel-contrib/rules_foreign_cc/releases/download/0.17.0/rules_foreign_cc-0.17.0.tar.gz",
                ],
                "version": "0.17.0",
            },
        },
        "cells": {
            "linux_arm64": {
                "binary": "ninja",
                "executable": True,
                "sha256": "fd2cacc8050a7f12a16a2e48f9e06fca5c14fc4c2bee2babb67b58be17a607fc",
                "urls": [
                    "https://github.com/ninja-build/ninja/releases/download/v1.13.2/ninja-linux-aarch64.zip",
                ],
            },
            "linux_x86_64": {
                "binary": "ninja",
                "executable": True,
                "sha256": "5749cbc4e668273514150a80e387a957f933c6ed3f5f11e03fb30955e2bbead6",
                "urls": [
                    "https://github.com/ninja-build/ninja/releases/download/v1.13.2/ninja-linux.zip",
                ],
            },
            "macos_arm64": {
                "binary": "ninja",
                "executable": True,
                "sha256": "c99048673aa765960a99cf10c6ddb9f1fad506099ff0a0e137ad8960a88f321b",
                "urls": [
                    "https://github.com/ninja-build/ninja/releases/download/v1.13.2/ninja-mac.zip",
                ],
            },
            "windows_arm64": {
                "binary": "ninja.exe",
                "sha256": "e52f0bdef9dfb1003229dbd6508a508c4073fd017247002adc66e5e806cb0391",
                "urls": [
                    "https://github.com/ninja-build/ninja/releases/download/v1.13.2/ninja-winarm64.zip",
                ],
            },
            "windows_x86_64": {
                "binary": "ninja.exe",
                "sha256": "07fc8261b42b20e71d1720b39068c2e14ffcee6396b76fb7a795fb460b78dc65",
                "urls": [
                    "https://github.com/ninja-build/ninja/releases/download/v1.13.2/ninja-win.zip",
                ],
            },
        },
        "version": "1.13.2",
    },
    "dx_php": {
        "cells": {
            "linux_arm64": {
                "binary": "php",
                "sha256": "47e89b7b4c0e1be57f7c4726a4c23e4c24897778617e5c085d06357bb6e66011",
                "urls": [
                    "https://dl.static-php.dev/v3/php-bin/gnu-bulk/php-8.5.13-cli-linux-aarch64.tar.gz",
                ],
            },
            "linux_x86_64": {
                "binary": "php",
                "sha256": "b7401f41caa5025ee513fe88604063adb7cc2ae60facdcfc08d7dfcd1147c13e",
                "urls": [
                    "https://dl.static-php.dev/v3/php-bin/gnu-bulk/php-8.5.13-cli-linux-x86_64.tar.gz",
                ],
            },
            "macos_arm64": {
                "binary": "php",
                "sha256": "b701da79416f1953d1adf967c14e92f5a555a2f3d179e43a4f81071695180d6a",
                "urls": [
                    "https://dl.static-php.dev/v3/php-bin/bulk/php-8.5.13-cli-macos-aarch64.tar.gz",
                ],
            },
            "windows_x86_64": {
                "binary": "php.exe",
                "sha256": "91c01427f7de2a1c8c65b56c70b48d5a815281f91cb0b1a0a2c9253c78212322",
                "urls": [
                    "https://dl.static-php.dev/v3/php-bin/spc-max/php-8.5.13-cli-win.zip",
                ],
            },
        },
        "coverage": {
            "windows_x86_64": {
                "pcov": {
                    "sha256": "76001f4f517d42661ff4590bf310ce717aed07fb168de8a63ce7627e9c65e933",
                    "urls": [
                        "https://downloads.php.net/~windows/pecl/releases/pcov/1.0.12/php_pcov-1.0.12-8.5-nts-vs17-x64.zip",
                    ],
                    "version": "1.0.12",
                },
                "php": {
                    "sha256": "4ae6c72bc0ca4f6b8f3e9b107874bae0135699f3aabe6c26a1f6103d040eea97",
                    "urls": [
                        "https://downloads.php.net/~windows/releases/php-8.5.13-nts-Win32-vs17-x64.zip",
                        "https://downloads.php.net/~windows/releases/archives/php-8.5.13-nts-Win32-vs17-x64.zip",
                    ],
                },
            },
        },
        "headers": {
            "linux_arm64": {
                "inner": "pkg-php-8.5.13-h4eb66f1_3.tar.zst",
                "sha256": "4c71a6ca517a512dd661f8504a0a1ddae002f8432afa22b7aab32f0f6f939b72",
                "urls": [
                    "https://conda.anaconda.org/conda-forge/linux-aarch64/php-8.5.13-h4eb66f1_3.conda",
                ],
            },
            "linux_x86_64": {
                "inner": "pkg-php-8.5.13-h3109272_3.tar.zst",
                "sha256": "6ad283c4f81bec0cec31f32bfd63e12dc05ebe6969c7fce0616d4b549d81f82d",
                "urls": [
                    "https://conda.anaconda.org/conda-forge/linux-64/php-8.5.13-h3109272_3.conda",
                ],
            },
            "macos_arm64": {
                "inner": "pkg-php-8.5.13-hb0530d1_3.tar.zst",
                "sha256": "2b3f9549194c429bed5844f1b30457454450dafad2803732ad4181ccc89b1eef",
                "urls": [
                    "https://conda.anaconda.org/conda-forge/osx-arm64/php-8.5.13-hb0530d1_3.conda",
                ],
            },
        },
        "pcov": {
            "sha256": "23255c8c9335a9636ccb743f5302436a97a582a0bbde9869485be911bbc15da8",
            "urls": [
                "https://pecl.php.net/get/pcov-1.0.12.tgz",
            ],
            "version": "1.0.12",
        },
        "pcre2": {
            "inner": "pkg-pcre2-10.47-h8b3dc9c_1.tar.zst",
            "sha256": "9ebb10a4eb3be51ae67d85c679f5a7a50cb040ed25c783e6331a225ea09991d4",
            "urls": [
                "https://conda.anaconda.org/conda-forge/linux-64/pcre2-10.47-h8b3dc9c_1.conda",
            ],
        },
        "tools": {
            "composer": {
                "sha256": "564e8ef1c09f08d3e3244b652e61379ee5153a8ea014debce0490ac9f81ec8de",
                "urls": [
                    "https://getcomposer.org/download/2.11.4/composer.phar",
                ],
                "version": "2.11.4",
            },
            "phpbench": {
                "sha256": "68563bfbef7eb3af8ebf6b62ce80c9646ab61c9b1ce0011b57fb947f73ac3b37",
                "urls": [
                    "https://github.com/phpbench/phpbench/releases/download/1.7.0/phpbench.phar",
                ],
                "version": "1.7.0",
            },
            "phpcs": {
                "sha256": "4b010cd21d8bc8a17e2504792e3c77ef8259126f24caf7eafe7eddef1fa871e9",
                "urls": [
                    "https://github.com/PHPCSStandards/PHP_CodeSniffer/releases/download/4.0.4/phpcs.phar",
                ],
                "version": "4.0.4",
            },
            "phpdocumentor": {
                "sha256": "fe1e7c23ba3329aa6f19ac3c807446159a431a195ec5d9163b0c281a15105207",
                "urls": [
                    "https://github.com/phpDocumentor/phpDocumentor/releases/download/v3.10.0/phpDocumentor.phar",
                ],
                "version": "3.10.0",
            },
            "phpstan": {
                "sha256": "4b3ed7850a20b092331bd1040e4f54a1d3c0559b4cf006431073997ebcb4324b",
                "urls": [
                    "https://github.com/phpstan/phpstan/releases/download/2.3.5/phpstan.phar",
                ],
                "version": "2.3.5",
            },
            "phpstan_deprecation_rules": {
                "sha256": "25407cfd8da516aaedc53fbad5f42f31587e5bc98e544649e4957a21582c3b47",
                "strip_prefix": "phpstan-deprecation-rules-2.0.7",
                "urls": [
                    "https://github.com/phpstan/phpstan-deprecation-rules/archive/refs/tags/2.0.7.tar.gz",
                ],
                "version": "2.0.7",
            },
            "phpstan_strict_rules": {
                "sha256": "26262cc118f6b4fefdeb8f0f8dc972d47285a09e2c7818c379f78c51cd0f8d5b",
                "strip_prefix": "phpstan-strict-rules-2.1.1",
                "urls": [
                    "https://github.com/phpstan/phpstan-strict-rules/archive/refs/tags/2.1.1.tar.gz",
                ],
                "version": "2.1.1",
            },
            "phpunit": {
                "sha256": "f7301b5c8c7e36c520e60ad5d698a5c7bb56a4e0090acdbc877e64d2e91dd820",
                "urls": [
                    "https://phar.phpunit.de/phpunit-13.4.6.phar",
                ],
                "version": "13.4.6",
            },
            "unused_public": {
                "sha256": "12b24273cc1745c2ab8ba1f49dbb7f5984296bb41fd1fac0de8cb30cfde72543",
                "strip_prefix": "unused-public-2.2.1",
                "urls": [
                    "https://github.com/TomasVotruba/unused-public/archive/refs/tags/2.2.1.tar.gz",
                ],
                "version": "2.2.1",
            },
            "webmozart_assert": {
                "sha256": "4dc1ffd9e4060770b1a8dd582427ce2394bd5164557cf07ce55928e00eeab184",
                "strip_prefix": "assert-2.5.0",
                "urls": [
                    "https://github.com/webmozart/assert/archive/refs/tags/2.5.0.tar.gz",
                ],
                "version": "2.5.0",
            },
        },
        "version": "8.5.13",
    },
    "dx_powershell_toolchains": {
        "archives": {
            "psscriptanalyzer": {
                "output": "PSScriptAnalyzer",
                "sha256": "14e634c828eb98efb9f40b2918ba90f139ed5eccdf663a2a747736d996995d60",
                "type": "zip",
                "urls": [
                    "https://www.powershellgallery.com/api/v2/package/PSScriptAnalyzer/1.25.0",
                ],
                "version": "1.25.0",
            },
            "rules_powershell": {
                "sha256": "b00cdbd34bc8788ab0ada1e596305a7999df604b804cfafbeaf6a5326432a65b",
                "urls": [
                    "https://github.com/periareon/rules_powershell/releases/download/0.4.0/rules_powershell-0.4.0.tar.gz",
                ],
                "version": "0.4.0",
            },
        },
        "cells": {
            "linux_arm64": {
                "binary": "pwsh",
                "executable": True,
                "sha256": "02eb9991af447c7e7fe881acde195961afd397c40b8eb1c2b3856b84ec2d85f2",
                "urls": [
                    "https://github.com/PowerShell/PowerShell/releases/download/v7.6.9/powershell-7.6.9-linux-arm64.tar.gz",
                ],
            },
            "linux_x86_64": {
                "binary": "pwsh",
                "executable": True,
                "sha256": "1da6d6d6035d651f20e70ddee7c4c15ac6ab8b9fb40ee92240d91263f28a884b",
                "urls": [
                    "https://github.com/PowerShell/PowerShell/releases/download/v7.6.9/powershell-7.6.9-linux-x64.tar.gz",
                ],
            },
            "macos_arm64": {
                "binary": "pwsh",
                "executable": True,
                "sha256": "a1c7e98ac403da4be5ba75c1c5855af272de7787a91d478c4267466fe58fc1af",
                "urls": [
                    "https://github.com/PowerShell/PowerShell/releases/download/v7.6.9/powershell-7.6.9-osx-arm64.tar.gz",
                ],
            },
            "macos_x86_64": {
                "binary": "pwsh",
                "executable": True,
                "sha256": "a5aa2308a7e9664510a5c93d5b337fd524ff7dc14b8a637fb6144a2bbaa298ae",
                "urls": [
                    "https://github.com/PowerShell/PowerShell/releases/download/v7.6.9/powershell-7.6.9-osx-x64.tar.gz",
                ],
            },
            "windows_arm64": {
                "binary": "pwsh.exe",
                "sha256": "2157fb002178e606c2a5532c56647118d90d029742f04d4900a71e3b478c2363",
                "urls": [
                    "https://github.com/PowerShell/PowerShell/releases/download/v7.6.9/PowerShell-7.6.9-win-arm64.zip",
                ],
            },
            "windows_x86_64": {
                "binary": "pwsh.exe",
                "sha256": "ce7484804c0f0ad4dda10c958e71acdaf7eebfb22505c1b480f89e0e9f1da94d",
                "urls": [
                    "https://github.com/PowerShell/PowerShell/releases/download/v7.6.9/PowerShell-7.6.9-win-x64.zip",
                ],
            },
        },
        "version": "7.6.9",
    },
    "dx_sorbet": {
        "archives": {
            "benchmark-ips": {
                "sha256": "07a1a9f3c6105ecaf68c174fc3fbcddd71a0e9ada6236ae03093a0dcfd812d59",
                "urls": [
                    "https://rubygems.org/downloads/benchmark-ips-2.15.1.gem",
                ],
                "version": "2.15.1",
            },
            "bundler": {
                "sha256": "a25675ffbd055ae1186766cc1e120b4cf62588e88abb59b99c57e22b1c55c9eb",
                "urls": [
                    "https://rubygems.org/downloads/bundler-2.6.9.gem",
                ],
                "version": "2.6.9",
            },
            "dx_libclang_linux_arm64": {
                "sha256": "54dda940a4a0491a9d1532bf071ea3ef26e6dbaf03b5000ed94dd7174e8f9592",
                "type": "zip",
                "urls": [
                    "https://files.pythonhosted.org/packages/3c/3d/f0ac1150280d8d20d059608cf2d5ff61b7c3b7f7bcf9c0f425ab92df769a/libclang-18.1.1-py2.py3-none-manylinux2014_aarch64.whl",
                ],
                "version": "18.1.1",
            },
            "dx_libclang_linux_x86_64": {
                "sha256": "c533091d8a3bbf7460a00cb6c1a71da93bffe148f172c7d03b1c31fbf8aa2a0b",
                "type": "zip",
                "urls": [
                    "https://files.pythonhosted.org/packages/1d/fc/716c1e62e512ef1c160e7984a73a5fc7df45166f2ff3f254e71c58076f7c/libclang-18.1.1-py2.py3-none-manylinux2010_x86_64.whl",
                ],
                "version": "18.1.1",
            },
            "dx_libclang_macos_arm64": {
                "sha256": "83ce5045d101b669ac38e6da8e58765f12da2d3aafb3b9b98d88b286a60964d8",
                "type": "zip",
                "urls": [
                    "https://files.pythonhosted.org/packages/db/ed/1df62b44db2583375f6a8a5e2ca5432bbdc3edb477942b9b7c848c720055/libclang-18.1.1-py2.py3-none-macosx_11_0_arm64.whl",
                ],
                "version": "18.1.1",
            },
            "dx_libclang_macos_x86_64": {
                "sha256": "6f14c3f194704e5d09769108f03185fce7acaf1d1ae4bbb2f30a72c2400cb7c5",
                "type": "zip",
                "urls": [
                    "https://files.pythonhosted.org/packages/e2/e5/fc61bbded91a8830ccce94c5294ecd6e88e496cc85f6704bf350c0634b70/libclang-18.1.1-py2.py3-none-macosx_10_9_x86_64.whl",
                ],
                "version": "18.1.1",
            },
            "dx_libclang_windows_arm64": {
                "sha256": "3f0e1f49f04d3cd198985fea0511576b0aee16f9ff0e0f0cad7f9c57ec3c20e8",
                "type": "zip",
                "urls": [
                    "https://files.pythonhosted.org/packages/71/cf/e01dc4cc79779cd82d77888a88ae2fa424d93b445ad4f6c02bfc18335b70/libclang-18.1.1-py2.py3-none-win_arm64.whl",
                ],
                "version": "18.1.1",
            },
            "dx_libclang_windows_x86_64": {
                "sha256": "4dd2d3b82fab35e2bf9ca717d7b63ac990a3519c7e312f19fa8e86dcc712f7fb",
                "type": "zip",
                "urls": [
                    "https://files.pythonhosted.org/packages/0b/2d/3f480b1e1d31eb3d6de5e3ef641954e5c67430d5ac93b7fa7e07589576c7/libclang-18.1.1-py2.py3-none-win_amd64.whl",
                ],
                "version": "18.1.1",
            },
            "rules_ruby": {
                "sha256": "146cc29f7837de61b30d6cc3dc44ecdd530f1c1244ab05ec9bce3c48fe0c3513",
                "strip_prefix": "rules_ruby-82a5df325c8b68d7f08d78293fd541047503ddac",
                "urls": [
                    "https://github.com/bazel-contrib/rules_ruby/archive/82a5df325c8b68d7f08d78293fd541047503ddac.tar.gz",
                ],
                "version": "82a5df325c8b68d7f08d78293fd541047503ddac",
            },
            "simplecov": {
                "sha256": "2a22ec1759f1b8db60881a2e038758956fc69ef93ed669be0bde0678de6d0e85",
                "urls": [
                    "https://rubygems.org/downloads/simplecov-1.3.2.gem",
                ],
                "version": "1.3.2",
            },
            "simplecov-lcov": {
                "sha256": "7a77a31e200a595ed4b0249493056efd0c920601f53d2ef135ca34ee796346cd",
                "urls": [
                    "https://rubygems.org/downloads/simplecov-lcov-0.9.0.gem",
                ],
                "version": "0.9.0",
            },
        },
        "cells": {
            "linux_arm64": {
                "binary": "libexec/sorbet",
                "sha256": "c11209b61e1637483a0f8c8c77aa743cde464e78b82765e4b4b99177dced70c1",
                "type": "gem",
                "urls": [
                    "https://rubygems.org/downloads/sorbet-static-0.6.13650-aarch64-linux.gem",
                ],
            },
            "linux_x86_64": {
                "binary": "libexec/sorbet",
                "sha256": "5ca09d834d0c6cc916a92f65c22013e58e0d6ec56b3d68381f60e3dea30958ea",
                "type": "gem",
                "urls": [
                    "https://rubygems.org/downloads/sorbet-static-0.6.13650-x86_64-linux.gem",
                ],
            },
            "macos_arm64": {
                "binary": "libexec/sorbet",
                "sha256": "bd0d9e60f4acf2fd3c919d3129e6ef4a5da33eb05c84c2388f965f925d90b621",
                "type": "gem",
                "urls": [
                    "https://rubygems.org/downloads/sorbet-static-0.6.13650-universal-darwin.gem",
                ],
            },
            "macos_x86_64": {
                "binary": "libexec/sorbet",
                "sha256": "bd0d9e60f4acf2fd3c919d3129e6ef4a5da33eb05c84c2388f965f925d90b621",
                "type": "gem",
                "urls": [
                    "https://rubygems.org/downloads/sorbet-static-0.6.13650-universal-darwin.gem",
                ],
            },
        },
        "portable_ruby": {
            "sha256": {
                "llvm-mingw-20261104-ucrt-aarch64.zip": "7d7f8387a8706639b0b47a629d6e23f8b3ef9acce67e9832b8cd4c5bb2816eab",
                "make-4.4.1-3-x86_64.pkg.tar.zst": "af0bdba17f06fe037f0194069adaa31a8fe45f1a11381501896aea1fae37bd5d",
                "ruby-3.4.12.arm64_darwin.tar.gz": "690e1eb8bb715a136029a62a60de50d5b463e275666a81246ca09a1e8f8ac1c2",
                "ruby-3.4.12.arm64_linux.tar.gz": "e36011c92255185e2e76f409cc1011bb652425bec6bb6e2800aadfb2e1494566",
                "ruby-3.4.12.x86_64_darwin.tar.gz": "4927c3f886fd89e37bcec36cc7f9f4b0367c6f81381912a0327aafa916971778",
                "ruby-3.4.12.x86_64_linux.tar.gz": "885185fabbc01bf695550d7375e610ae85084f5340474c837e5d00ec6c6cc234",
                "rubyinstaller-3.4.12-1-arm.7z": "6462eea40a8399420708518b82d121eec0d24daf5bb64abdf238a54d85362d29",
                "rubyinstaller-3.4.12-1-x64.7z": "3806f164377824bcb17e1cf39b17d967e2bdc01e8547ce0254cd786dbe2cfe13",
                "winlibs-x86_64-posix-seh-gcc-16.2.0-mingw-w64ucrt-14.0.0-r3.zip": "3c69305081e4a647144339a936244fcf7d3d9e558319e1ad7be2cd2886d4b6a1",
            },
            "version": "3.4.12",
        },
        "version": "0.6.13650",
    },
    "dx_swift_format": {
        "cells": {
            "macos_arm64": {
                "binary": "bin/swift-format",
                "ghcr_scope": "repository:homebrew/core/swift-format:pull",
                "sha256": "a4890bc578594b94782ec0e434097a467a1a8e94271b504e0430326a6db55fb2",
                "strip_prefix": "swift-format/604.0.0",
                "type": "tar.gz",
                "urls": [
                    "https://ghcr.io/v2/homebrew/core/swift-format/blobs/sha256:a4890bc578594b94782ec0e434097a467a1a8e94271b504e0430326a6db55fb2",
                ],
            },
        },
        "swift_linux": {
            "cells": {
                "linux_arm64": {
                    "sha256": "2f56ac2f5aa647beb85b27b637f0ba9653413ee26894570ca33434ec041d92cc",
                    "urls": [
                        "https://download.swift.org/swift-6.4.2-release/ubuntu2204-aarch64/swift-6.4.2-RELEASE/swift-6.4.2-RELEASE-ubuntu22.04-aarch64.tar.gz",
                    ],
                },
                "linux_x86_64": {
                    "sha256": "c3081b1817117c66e4764d2a148357d997200048922c778b0f08c795833ae06d",
                    "urls": [
                        "https://download.swift.org/swift-6.4.2-release/ubuntu2204/swift-6.4.2-RELEASE/swift-6.4.2-RELEASE-ubuntu22.04.tar.gz",
                    ],
                },
            },
            "version": "6.4.2",
        },
        "swift_macos": {
            "cells": {
                "macos_arm64": {
                    "sha256": "0a7d8489900d21dbf5f0187cb570e646a4c0226d0ddef2cbde8c7f54dfe79736",
                    "urls": [
                        "https://download.swift.org/swift-6.4.2-release/xcode/swift-6.4.2-RELEASE/swift-6.4.2-RELEASE-osx.pkg",
                    ],
                },
                "macos_x86_64": {
                    "sha256": "0a7d8489900d21dbf5f0187cb570e646a4c0226d0ddef2cbde8c7f54dfe79736",
                    "urls": [
                        "https://download.swift.org/swift-6.4.2-release/xcode/swift-6.4.2-RELEASE/swift-6.4.2-RELEASE-osx.pkg",
                    ],
                },
            },
            "version": "6.4.2",
        },
        "swift_windows": {
            "cells": {
                "windows_arm64": {
                    "sha256": "e4e5fdb6ca88b18ac430fbce3de35dd80e2249a84a484a02272d82d89f2c7969",
                    "urls": [
                        "https://download.swift.org/swift-6.4.2-release/windows10-arm64/swift-6.4.2-RELEASE/swift-6.4.2-RELEASE-windows10-arm64.exe",
                    ],
                },
                "windows_x86_64": {
                    "sha256": "8fe5d31ca1153dfe6be3a76de0b93347fd42a27599671e9f9ade23a3648e7184",
                    "urls": [
                        "https://download.swift.org/swift-6.4.2-release/windows10/swift-6.4.2-RELEASE/swift-6.4.2-RELEASE-windows10.exe",
                    ],
                },
            },
            "version": "6.4.2",
        },
        "version": "604.0.0",
    },
}

DATA = {
    "dx_android": _dx_android,
    "dx_appimage": _dx_appimage,
    "dx_apple": _dx_apple,
    "dx_bep": _dx_bep,
    "dx_cc_gcc": _dx_cc_gcc,
    "dx_cosign": _dx_cosign,
    "dx_cuda": _dx_cuda,
    "dx_d": _dx_d,
    "dx_deploy": _dx_deploy,
    "dx_doxygen": _dx_doxygen,
    "dx_elixir": _dx_elixir,
    "dx_erlang": _dx_erlang,
    "dx_fortran": _dx_fortran,
    "dx_haskell": _dx_haskell,
    "dx_jammy": _dx_jammy,
    "dx_julia": _dx_julia,
    "dx_msix": _dx_msix,
    "dx_ocaml": _dx_ocaml,
    "dx_patchelf": _dx_patchelf,
    "dx_playwright": _dx_playwright,
    "dx_portable_git": _dx_portable_git,
    "dx_python": _dx_python,
    "dx_qt": _dx_qt,
    "dx_ruby": _dx_ruby,
    "dx_rust": _dx_rust,
    "dx_sbom": _dx_sbom,
    "dx_seven_zip": _dx_seven_zip,
}

QUALITY_NAMES = [
    "dx_quality_pins",
    "dx_quality_tools",
]

ARCHIVES = {
    "apicompat_tool": {
        "sha256": "5b2684fd9984e706d33b5731484db04b87b6848c0bf2fd506c2920f9c714fe64",
        "type": "zip",
        "urls": [
            "https://api.nuget.org/v3-flatcontainer/microsoft.dotnet.apicompat.tool/11.0.101/microsoft.dotnet.apicompat.tool.11.0.101.nupkg",
        ],
        "version": "11.0.101",
    },
    "c_app_cjson": {
        "sha256": "7fa616e3046edfa7a28a32d5f9eacfd23f92900fe1f8ccd988c1662f30454562",
        "strip_prefix": "cJSON-1.7.19",
        "urls": [
            "https://github.com/DaveGamble/cJSON/archive/refs/tags/v1.7.19.tar.gz",
        ],
        "version": "1.7.19",
    },
    "cargo_semver_checks_linux_arm64": {
        "cpu": "aarch64",
        "exe": "cargo-semver-checks",
        "os": "linux",
        "sha256": "a7355f6d36edab9f76ea3fe565b9f5727394ca64f6ad751b8be24ac65a902136",
        "urls": [
            "https://github.com/obi1kenobi/cargo-semver-checks/releases/download/v0.51.0/cargo-semver-checks-aarch64-unknown-linux-musl.tar.gz",
        ],
        "version": "v0.51.0",
    },
    "cargo_semver_checks_linux_x86_64": {
        "cpu": "x86_64",
        "exe": "cargo-semver-checks",
        "os": "linux",
        "sha256": "396c8508d973c83de52660943a057e971b586f7511c3ba695762373452b43d5b",
        "urls": [
            "https://github.com/obi1kenobi/cargo-semver-checks/releases/download/v0.51.0/cargo-semver-checks-x86_64-unknown-linux-musl.tar.gz",
        ],
        "version": "v0.51.0",
    },
    "cargo_semver_checks_macos_arm64": {
        "cpu": "aarch64",
        "exe": "cargo-semver-checks",
        "os": "macos",
        "sha256": "3cec5da41eee9a3336d75ad43d1f30a5c9680818f4ba209024786f452cabab5b",
        "urls": [
            "https://github.com/obi1kenobi/cargo-semver-checks/releases/download/v0.51.0/cargo-semver-checks-aarch64-apple-darwin.tar.gz",
        ],
        "version": "v0.51.0",
    },
    "cargo_semver_checks_windows_x86_64": {
        "cpu": "x86_64",
        "exe": "cargo-semver-checks.exe",
        "os": "windows",
        "sha256": "9bd49e09c7487c323a9f4479c5d2b0b50d29a45662ba28344b7a0f5423eb0444",
        "urls": [
            "https://github.com/obi1kenobi/cargo-semver-checks/releases/download/v0.51.0/cargo-semver-checks-x86_64-pc-windows-msvc.tar.gz",
        ],
        "version": "v0.51.0",
    },
    "conan_linux_arm64": {
        "cpu": "aarch64",
        "exe": "bin/conan",
        "os": "linux",
        "sha256": "1779d4b5fc62697a03bfb24b9ea502faf28cfb1a2801e243c192934446caf255",
        "urls": [
            "https://github.com/conan-io/conan/releases/download/2.34.0/conan-2.34.0-linux-aarch64.tgz",
        ],
        "version": "2.34.0",
    },
    "conan_linux_x86_64": {
        "cpu": "x86_64",
        "exe": "bin/conan",
        "os": "linux",
        "sha256": "655177bf39c901ea6b532e02f55813eb03abaced931b5627307f1c8edc3627b6",
        "urls": [
            "https://github.com/conan-io/conan/releases/download/2.34.0/conan-2.34.0-linux-x86_64.tgz",
        ],
        "version": "2.34.0",
    },
    "conan_macos_arm64": {
        "cpu": "aarch64",
        "exe": "bin/conan",
        "os": "macos",
        "sha256": "09f06ed0d4a0debb37020698741fdcd6917fe295fe1c6a14878809b23c00fe6c",
        "urls": [
            "https://github.com/conan-io/conan/releases/download/2.34.0/conan-2.34.0-macos-arm64.tgz",
        ],
        "version": "2.34.0",
    },
    "conan_macos_x86_64": {
        "cpu": "x86_64",
        "exe": "bin/conan",
        "os": "macos",
        "sha256": "9884e36f3aff37d69932a8e5b1dfc19737c684862049604eb419ec71203f2abb",
        "urls": [
            "https://github.com/conan-io/conan/releases/download/2.34.0/conan-2.34.0-macos-x86_64.tgz",
        ],
        "version": "2.34.0",
    },
    "conan_windows_arm64": {
        "cpu": "aarch64",
        "exe": "conan.exe",
        "os": "windows",
        "sha256": "4d55a8aec484eba2d1f005cd23347c28353b620cd601ed15fa3f39a1b3a2d9d7",
        "urls": [
            "https://github.com/conan-io/conan/releases/download/2.34.0/conan-2.34.0-windows-arm64.zip",
        ],
        "version": "2.34.0",
    },
    "conan_windows_x86_64": {
        "cpu": "x86_64",
        "exe": "conan.exe",
        "os": "windows",
        "sha256": "4e8c75dfb5f9913fe3eec6c0c982986f13041eae6e8c3b116268489b21951232",
        "urls": [
            "https://github.com/conan-io/conan/releases/download/2.34.0/conan-2.34.0-windows-x86_64.zip",
        ],
        "version": "2.34.0",
    },
    "cosign_linux_arm64": {
        "asset": "cosign_3.1.4_arm64.deb",
        "cpu": "aarch64",
        "exe": "usr/bin/cosign-linux-arm64",
        "executable_sha256": "ade83b7aac62e131cacfe96d958948b2150cc9efec46a570a2649b8e27dedad2",
        "os": "linux",
        "sha256": "ccd63f2710d7fd4becd9f3db93b4bec15e154893fe7aa8260136575092398561",
        "type": "deb",
        "urls": [
            "https://github.com/sigstore/cosign/releases/download/v3.1.4/cosign_3.1.4_arm64.deb",
        ],
        "version": "v3.1.4",
    },
    "cosign_linux_x86_64": {
        "asset": "cosign_3.1.4_amd64.deb",
        "cpu": "x86_64",
        "exe": "usr/bin/cosign-linux-amd64",
        "executable_sha256": "424e2c97d0b45fd7a6b608a87f090f35633f4c23ece5f092d48bba11aaf4bbfa",
        "os": "linux",
        "sha256": "6db74c0ad58e69fca184bf0c6c4be40304aa12ab81b4b672042f91979934d547",
        "type": "deb",
        "urls": [
            "https://github.com/sigstore/cosign/releases/download/v3.1.4/cosign_3.1.4_amd64.deb",
        ],
        "version": "v3.1.4",
    },
    "cosign_macos_arm64": {
        "asset": "cosign-darwin-arm64",
        "cpu": "aarch64",
        "exe": "cosign",
        "executable": True,
        "os": "macos",
        "path": "cosign",
        "sha256": "9f9b8cd557cf2e5b3df3373a00baa005a86b02391e3e06dd0ce37b3a1533d3a4",
        "type": "file",
        "urls": [
            "https://github.com/sigstore/cosign/releases/download/v3.1.4/cosign-darwin-arm64",
        ],
        "version": "v3.1.4",
    },
    "cosign_windows_x86_64": {
        "asset": "cosign-windows-amd64.exe",
        "cpu": "x86_64",
        "exe": "cosign.exe",
        "executable": True,
        "os": "windows",
        "path": "cosign.exe",
        "sha256": "cbe953787074611f1334cbf37dc1cf953995bb8c45398eb4fc7bb781d29c1f2a",
        "type": "file",
        "urls": [
            "https://github.com/sigstore/cosign/releases/download/v3.1.4/cosign-windows-amd64.exe",
        ],
        "version": "v3.1.4",
    },
    "cpp_app_fmt": {
        "sha256": "449374d74f31b67796dece454d59b93e6f1538efcce0e9ac78000c98142c139e",
        "strip_prefix": "fmt-12.2.1",
        "urls": [
            "https://github.com/fmtlib/fmt/archive/refs/tags/12.2.1.tar.gz",
        ],
        "version": "12.2.1",
    },
    "cuda_redistrib_json": {
        "path": "redistrib.json",
        "sha256": "015b97aa3977d4d0bade1631b226b6d4cbe48751cc841aad9193295df7f9047a",
        "type": "file",
        "urls": [
            "https://developer.download.nvidia.com/compute/cuda/redist/redistrib_13.4.2.json",
        ],
        "version": "13.4.2",
    },
    "dx_aspnetcore_ref": {
        "sha256": "536a5e42351c018a34915986a9f6798845f879d0cca01454037ad8625af478d1",
        "type": "zip",
        "urls": [
            "https://api.nuget.org/v3-flatcontainer/microsoft.aspnetcore.app.ref/11.0.1/microsoft.aspnetcore.app.ref.11.0.1.nupkg",
        ],
        "version": "11.0.1",
    },
    "dx_avro_cpp": {
        "sha256": "449722c442ec9514d8e6933f9c7ccf2e0544cb75c951c25b804ea1d8e73d12bb",
        "strip_prefix": "avro-src-1.12.2/lang/c++",
        "urls": [
            "https://archive.apache.org/dist/avro/avro-1.12.2/avro-src-1.12.2.tar.gz",
        ],
        "version": "1.12.2",
    },
    "dx_capnproto": {
        "sha256": "b293b30426b0cb7cf528a24c118ba484aaf9fbed887b723aded02ce4f369bfa2",
        "strip_prefix": "capnproto-1.6.1/c++",
        "urls": [
            "https://github.com/capnproto/capnproto/archive/refs/tags/v1.6.1.tar.gz",
        ],
        "version": "1.6.1",
    },
    "dx_capnproto_java": {
        "sha256": "904525c4433fb1779bbc4face11887b016f949f1b019755b1886c5f367f4c091",
        "strip_prefix": "capnproto-java-0.1.16",
        "urls": [
            "https://github.com/capnproto/capnproto-java/archive/refs/tags/v0.1.16.tar.gz",
        ],
        "version": "0.1.16",
    },
    "dx_capnproto_rust": {
        "sha256": "5251a6e7d6e52617c33bfaa523a3abd862307720c481779c24c2162d342d63f5",
        "strip_prefix": "capnproto-rust-capnp-v0.27.3",
        "urls": [
            "https://github.com/capnproto/capnproto-rust/archive/refs/tags/capnp-v0.27.3.tar.gz",
        ],
        "version": "0.27.3",
    },
    "dx_csharpier": {
        "sha256": "87089e1284137004f2299219ec241258034f06ffa9112860e9c0d75391087b15",
        "type": "zip",
        "urls": [
            "https://api.nuget.org/v3-flatcontainer/csharpier/1.3.0/csharpier.1.3.0.nupkg",
        ],
        "version": "1.3.0",
    },
    "dx_d_containers": {
        "sha256": "5e256b84bbdbd2bd625cba0472ea27a1fde6d673d37a85fe971a20d52874acaa",
        "strip_prefix": "containers-0.9.0",
        "urls": [
            "https://github.com/dlang-community/containers/archive/refs/tags/v0.9.0.tar.gz",
        ],
        "version": "0.9.0",
    },
    "dx_d_dcd": {
        "sha256": "9e592f8deede2cee92a687053dd9797cd4edb385818263279b79815e52df3976",
        "strip_prefix": "DCD-0.19.4",
        "urls": [
            "https://github.com/dlang-community/DCD/archive/refs/tags/v0.19.4.tar.gz",
        ],
        "version": "0.19.4",
    },
    "dx_d_dscanner": {
        "sha256": "6397d15eb3e2dc6b82dba4c830793db9299b6f4025099f16b0c5482bd39651a2",
        "strip_prefix": "D-Scanner-0.16.0-beta.5",
        "urls": [
            "https://github.com/dlang-community/D-Scanner/archive/refs/tags/v0.16.0-beta.5.tar.gz",
        ],
        "version": "0.16.0-beta.5",
    },
    "dx_d_inifiled": {
        "sha256": "6b6993968c8a9351c3bddb570f9f2c8dc6f36235c5a351faea03b6bb71a6d84d",
        "strip_prefix": "inifiled-2.0.0",
        "urls": [
            "https://github.com/burner/inifiled/archive/refs/tags/v2.0.0.tar.gz",
        ],
        "version": "2.0.0",
    },
    "dx_d_ldc": {
        "sha256": "d655aad0daf0ce9a17b2ffffb947bb79ec6968bc7fb88bc918316dbe78c616e7",
        "strip_prefix": "ldc-1.43.0-src",
        "urls": [
            "https://github.com/ldc-developers/ldc/releases/download/v1.43.0/ldc-1.43.0-src.tar.gz",
        ],
        "version": "1.43.0",
    },
    "dx_d_libddoc": {
        "sha256": "9e5657de8aea225f622a00b5cb5ca9f1dac091dd98970152d65876a92669e18e",
        "strip_prefix": "libddoc-0.8.0",
        "urls": [
            "https://github.com/dlang-community/libddoc/archive/refs/tags/v0.8.0.tar.gz",
        ],
        "version": "0.8.0",
    },
    "dx_d_libdparse": {
        "sha256": "83825fda4ce67cac49e1bfdce0051a9e2499a5fadbf3a7f4d0853b487eaebc82",
        "strip_prefix": "libdparse-0.25.1",
        "urls": [
            "https://github.com/dlang-community/libdparse/archive/refs/tags/v0.25.1.tar.gz",
        ],
        "version": "0.25.1",
    },
    "dx_elvis": {
        "sha256": "f5df9d5dd9aac9830e7c3dd4a5f0fc3cbc519c139980b8b8dd4736433e98ffa1",
        "strip_prefix": "elvis-6.0.1",
        "urls": [
            "https://github.com/inaka/elvis/archive/refs/tags/6.0.1.tar.gz",
        ],
        "version": "6.0.1",
    },
    "dx_elvis_core": {
        "sha256": "8c447ced3621a8b6c2728c174d0a23f710dc477b5612453d82e27e9c6ed0921b",
        "strip_prefix": "elvis_core-6.0.1",
        "urls": [
            "https://github.com/inaka/elvis_core/archive/refs/tags/6.0.1.tar.gz",
        ],
        "version": "6.0.1",
    },
    "dx_erlang_getopt": {
        "sha256": "e5a4ec9c6312ec5a850dea13ffa2cd50850e694fd79597cf76acb548287134d9",
        "strip_prefix": "getopt-1.0.3",
        "urls": [
            "https://github.com/jcomellas/getopt/archive/refs/tags/v1.0.3.tar.gz",
        ],
        "version": "1.0.3",
    },
    "dx_erlfmt": {
        "sha256": "c7205f3a28dac589c623f21546d63d5b04cc669545d03485cb88552de0117f43",
        "strip_prefix": "erlfmt-1.8.0",
        "urls": [
            "https://github.com/WhatsApp/erlfmt/archive/refs/tags/v1.8.0.tar.gz",
        ],
        "version": "1.8.0",
    },
    "dx_error_prone": {
        "sha256": "0b5a5cbf2b0c99137dcd654e9cf38d3abd9a9aaac1e7e58b059d0a5215f5196b",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/com/google/errorprone/error_prone_core/2.49.0/error_prone_core-2.49.0-with-dependencies.jar",
        ],
        "version": "2.49.0",
    },
    "dx_error_prone_dataflow": {
        "sha256": "10434fba4e53f55fa9c76904cde414b918932548c9dfc4e2d634ac05ff7a7d10",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/io/github/eisop/dataflow-errorprone/3.41.0-eisop1/dataflow-errorprone-3.41.0-eisop1.jar",
        ],
        "version": "3.41.0-eisop1",
    },
    "dx_fantomas": {
        "sha256": "193c41974c98ca57bc79769626e47e11fbecbbb47a1c15b2a0b28802ba721310",
        "type": "zip",
        "urls": [
            "https://api.nuget.org/v3-flatcontainer/fantomas/8.1.1/fantomas.8.1.1.nupkg",
        ],
        "version": "8.1.1",
    },
    "dx_flatbuffers": {
        "sha256": "e08a67d118193cde575ad720f8c153984cfa2309971343cf7196612e689cb301",
        "strip_prefix": "flatbuffers-26.12.11",
        "urls": [
            "https://github.com/google/flatbuffers/archive/refs/tags/v26.12.11.tar.gz",
        ],
        "version": "26.12.11",
    },
    "dx_flatbuffers_bitflags": {
        "sha256": "3ded4057c258ba199e2d26386d3af3780957ecaee6c4ef4041c6b4b8b97c0b06",
        "strip_prefix": "bitflags-2.13.2",
        "type": "tar.gz",
        "urls": [
            "https://static.crates.io/crates/bitflags/bitflags-2.13.2.crate",
        ],
        "version": "2.13.2",
    },
    "dx_flatbuffers_java": {
        "sha256": "e08a67d118193cde575ad720f8c153984cfa2309971343cf7196612e689cb301",
        "strip_prefix": "flatbuffers-26.12.11/java/src/main/java",
        "urls": [
            "https://github.com/google/flatbuffers/archive/refs/tags/v26.12.11.tar.gz",
        ],
        "version": "26.12.11",
    },
    "dx_flatbuffers_rust": {
        "sha256": "e08a67d118193cde575ad720f8c153984cfa2309971343cf7196612e689cb301",
        "strip_prefix": "flatbuffers-26.12.11/rust/flatbuffers",
        "urls": [
            "https://github.com/google/flatbuffers/archive/refs/tags/v26.12.11.tar.gz",
        ],
        "version": "26.12.11",
    },
    "dx_fsharp_core": {
        "sha256": "c08223a9d32beb5282ea43676aa8475fe5dd45b91bd5637c41b9f9f0056b6e3f",
        "type": "zip",
        "urls": [
            "https://api.nuget.org/v3-flatcontainer/fsharp.core/11.0.102/fsharp.core.11.0.102.nupkg",
        ],
        "version": "11.0.102",
    },
    "dx_gazelle_cc": {
        "sha256": "413aa8fb75dcb9ff6218de3e46a33c410a1cae007a0e41b70180adfc63381aec",
        "strip_prefix": "gazelle_cc-0.6.0",
        "urls": [
            "https://github.com/EngFlow/gazelle_cc/releases/download/v0.6.0/gazelle_cc-v0.6.0.tar.gz",
        ],
        "version": "0.6.0",
    },
    "dx_gcc_toolchain": {
        "sha256": "4bba3c6639c575d56529f6bffd30aa3c9c33e678f06514e64bb36c1790790203",
        "strip_prefix": "gcc-toolchain-0.13.0",
        "urls": [
            "https://github.com/f0rmiga/gcc-toolchain/releases/download/0.13.0/gcc-toolchain-0.13.0.tar.gz",
        ],
        "version": "0.13.0",
    },
    "dx_gradle": {
        "sha256": "b2e9488498a2495d12f499d55c9a16fc48b1961ef051d384e13276e333de9f9b",
        "type": "file",
        "urls": [
            "https://services.gradle.org/distributions/gradle-9.9.4-bin.zip",
        ],
        "version": "9.9.4",
    },
    "dx_gradle_wrapper": {
        "sha256": "621008afc4f5d59357fcf06ffa644dd5aade5e091bdc363742710445f73cdaf8",
        "type": "jar",
        "urls": [
            "https://raw.githubusercontent.com/gradle/gradle/v9.9.4/gradle/wrapper/gradle-wrapper.jar",
        ],
        "version": "9.9.4",
    },
    "dx_hermetic_launcher": {
        "sha256": "b97f9c83015530e7146f9dc3f1f4098f6e2ebccf68380f9bb2a548d962d04ef0",
        "strip_prefix": "hermetic-launcher-0dc01c7a8a4656afb921fd99e1d1014e24daf104",
        "urls": [
            "https://github.com/hermeticbuild/hermetic-launcher/archive/0dc01c7a8a4656afb921fd99e1d1014e24daf104.tar.gz",
        ],
        "version": "0dc01c7a8a4656afb921fd99e1d1014e24daf104",
    },
    "dx_java17_classes_linux_arm64": {
        "sha256": "aa21c1ce1ae19bd95538f94c177cd0392c697687c669a21bdd32b151fba58a80",
        "strip_prefix": "jdk-17.0.21.1-lite",
        "urls": [
            "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-linux-aarch64-lite.tar.gz",
        ],
        "version": "17.0.21.1+5",
    },
    "dx_java17_classes_linux_x86_64": {
        "sha256": "fc3336f354d26d8ebd28f19a945cf3e0139a32087b313e5384620e2da4a9178c",
        "strip_prefix": "jdk-17.0.21.1-lite",
        "urls": [
            "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-linux-amd64-lite.tar.gz",
        ],
        "version": "17.0.21.1+5",
    },
    "dx_java17_classes_macos_arm64": {
        "sha256": "05258e8488589f790f26401885cff6ffc244bf41c0ad65e089851e4685eb8040",
        "strip_prefix": "jdk-17.0.21.1-lite.jdk",
        "urls": [
            "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-macos-aarch64-lite.tar.gz",
        ],
        "version": "17.0.21.1+5",
    },
    "dx_java17_classes_macos_x86_64": {
        "sha256": "4a6927a3f707a76ed90944bada9211b8ac4a76bf51d9c60287e62bc78dcfbd73",
        "strip_prefix": "jdk-17.0.21.1-lite.jdk",
        "urls": [
            "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-macos-amd64-lite.tar.gz",
        ],
        "version": "17.0.21.1+5",
    },
    "dx_java17_classes_windows_arm64": {
        "sha256": "3a49b32476a0f4cffa22b8f3d3926731a06fc461736b4f1eac6aa1ba3a384649",
        "strip_prefix": "jdk-17.0.21.1-lite",
        "urls": [
            "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-windows-aarch64-lite.zip",
        ],
        "version": "17.0.21.1+5",
    },
    "dx_java17_classes_windows_x86_64": {
        "sha256": "508582e96487cd22290e51ace43f6d3387308ac79a08c96e8b433324cbda8989",
        "strip_prefix": "jdk-17.0.21.1-lite",
        "urls": [
            "https://download.bell-sw.com/java/17.0.21.1+5/bellsoft-jdk17.0.21.1+5-windows-amd64-lite.zip",
        ],
        "version": "17.0.21.1+5",
    },
    "dx_javabuilder_blaze_javac_main": {
        "path": "src/java_tools/buildjar/java/com/google/devtools/build/buildjar/javac/BlazeJavacMain.java",
        "sha256": "ae01eb63303689401d2ce36dba2668d1feb253ce3a8fba1ccaef2e8b23edc6f1",
        "type": "file",
        "urls": [
            "https://raw.githubusercontent.com/bazelbuild/bazel/03f98ec855ba2cddafcff3b199b3dc87a89dc98d/src/java_tools/buildjar/java/com/google/devtools/build/buildjar/javac/BlazeJavacMain.java",
        ],
        "version": "v23.0",
    },
    "dx_javabuilder_build_request": {
        "path": "src/java_tools/buildjar/java/com/google/devtools/build/buildjar/JavaLibraryBuildRequest.java",
        "sha256": "15d495c367c0dc986f044717b5e43088f684747a95db5aaba750cef8dddde595",
        "type": "file",
        "urls": [
            "https://raw.githubusercontent.com/bazelbuild/bazel/03f98ec855ba2cddafcff3b199b3dc87a89dc98d/src/java_tools/buildjar/java/com/google/devtools/build/buildjar/JavaLibraryBuildRequest.java",
        ],
        "version": "v23.0",
    },
    "dx_javabuilder_jacoco_processor": {
        "path": "src/java_tools/buildjar/java/com/google/devtools/build/buildjar/instrumentation/JacocoInstrumentationProcessor.java",
        "sha256": "965c043753d2c9410fdf475ad8237dcfe47f282d6f3ceb544fb29cc21ba3730b",
        "type": "file",
        "urls": [
            "https://raw.githubusercontent.com/bazelbuild/bazel/03f98ec855ba2cddafcff3b199b3dc87a89dc98d/src/java_tools/buildjar/java/com/google/devtools/build/buildjar/instrumentation/JacocoInstrumentationProcessor.java",
        ],
        "version": "v23.0",
    },
    "dx_jazzer": {
        "sha256": "8bdeac017bcd3d9473c9772fac62111c4df830188571def1d001a1b743a62b2f",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/com/code-intelligence/jazzer/0.30.0/jazzer-0.30.0.jar",
        ],
        "version": "0.30.0",
    },
    "dx_jazzer_api": {
        "sha256": "d36a725cfedcb7f3590206866cc2836f84d12afccf7c98912f5c720e4d2208d7",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/com/code-intelligence/jazzer-api/0.30.0/jazzer-api-0.30.0.jar",
        ],
        "version": "0.30.0",
    },
    "dx_jmh_asm": {
        "sha256": "0df97574914aee92fd349d0cb4e00f3345d45b2c239e0bb50f0a90ead47888e0",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/ow2/asm/asm/9.0/asm-9.0.jar",
        ],
        "version": "9.0",
    },
    "dx_jmh_commons_math3": {
        "sha256": "1e56d7b058d28b65abd256b8458e3885b674c1d588fa43cd7d1cbb9c7ef2b308",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/apache/commons/commons-math3/3.6.1/commons-math3-3.6.1.jar",
        ],
        "version": "3.6.1",
    },
    "dx_jmh_core": {
        "sha256": "dc0eaf2bbf0036a70b60798c785d6e03a9daf06b68b8edb0f1ba9eb3421baeb3",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-core/1.37/jmh-core-1.37.jar",
        ],
        "version": "1.37",
    },
    "dx_jmh_generator_annprocess": {
        "sha256": "6a5604b5b804e0daca1145df1077609321687734a8b49387e49f10557c186c77",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-generator-annprocess/1.37/jmh-generator-annprocess-1.37.jar",
        ],
        "version": "1.37",
    },
    "dx_jmh_generator_asm": {
        "sha256": "de29bacc5c3a413215800f57de9017fdda1b3cb6e5359ea0c84ebe13c9610222",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-generator-asm/1.37/jmh-generator-asm-1.37.jar",
        ],
        "version": "1.37",
    },
    "dx_jmh_generator_bytecode": {
        "sha256": "619b3d15a5e8bfc4ec49d3b7a64dbed053a0ca8625820a49a4f869d1b8c71d09",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-generator-bytecode/1.37/jmh-generator-bytecode-1.37.jar",
        ],
        "version": "1.37",
    },
    "dx_jmh_generator_reflection": {
        "sha256": "a0421dbbe5e77690df2dfdef98618b62852d816bbb814c5cbd0b4d464bff32b0",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/openjdk/jmh/jmh-generator-reflection/1.37/jmh-generator-reflection-1.37.jar",
        ],
        "version": "1.37",
    },
    "dx_jmh_jopt_simple": {
        "sha256": "df26cc58f235f477db07f753ba5a3ab243ebe5789d9f89ecf68dd62ea9a66c28",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/net/sf/jopt-simple/jopt-simple/5.0.4/jopt-simple-5.0.4.jar",
        ],
        "version": "5.0.4",
    },
    "dx_junit_apiguardian_api": {
        "sha256": "b509448ac506d607319f182537f0b35d71007582ec741832a1f111e5b5b70b38",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/apiguardian/apiguardian-api/1.1.2/apiguardian-api-1.1.2.jar",
        ],
        "version": "1.1.2",
    },
    "dx_junit_platform_commons": {
        "sha256": "a4774ae923c109544034aeae7c762cf017fbcdd1342403ba90e0921984b608c3",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/junit/platform/junit-platform-commons/6.1.3/junit-platform-commons-6.1.3.jar",
        ],
        "version": "6.1.3",
    },
    "dx_junit_platform_engine": {
        "sha256": "21ad7ad3a35beda16387979317be1833a72a71d812f9a66ee4b9a7bafb56334c",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/junit/platform/junit-platform-engine/6.1.3/junit-platform-engine-6.1.3.jar",
        ],
        "version": "6.1.3",
    },
    "dx_junit_platform_launcher": {
        "sha256": "1dec64b1fc0b7c47a11302aa5b4d37d8160c041b396e27067709ce775601a7b6",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/junit/platform/junit-platform-launcher/6.1.3/junit-platform-launcher-6.1.3.jar",
        ],
        "version": "6.1.3",
    },
    "dx_katana_code": {
        "sha256": "fde8f5c3c007172b125517766ebed88e24a292a5c38e8ea93f6fbbd07a7bfb82",
        "strip_prefix": "katana-code-2.5.4",
        "urls": [
            "https://github.com/inaka/katana-code/archive/refs/tags/2.5.4.tar.gz",
        ],
        "version": "2.5.4",
    },
    "dx_ldoc": {
        "sha256": "4469cd74c8c7f51d3b9ce802d2239ba2b09d3d3a11273c3a5abdf273a0a53531",
        "strip_prefix": "ldoc-1.5.0",
        "urls": [
            "https://github.com/lunarmodules/LDoc/archive/refs/tags/v1.5.0.tar.gz",
        ],
        "version": "1.5.0",
    },
    "dx_libclang_linux_arm64": {
        "sha256": "54dda940a4a0491a9d1532bf071ea3ef26e6dbaf03b5000ed94dd7174e8f9592",
        "type": "zip",
        "urls": [
            "https://files.pythonhosted.org/packages/3c/3d/f0ac1150280d8d20d059608cf2d5ff61b7c3b7f7bcf9c0f425ab92df769a/libclang-18.1.1-py2.py3-none-manylinux2014_aarch64.whl",
        ],
        "version": "18.1.1",
    },
    "dx_libclang_linux_x86_64": {
        "sha256": "c533091d8a3bbf7460a00cb6c1a71da93bffe148f172c7d03b1c31fbf8aa2a0b",
        "type": "zip",
        "urls": [
            "https://files.pythonhosted.org/packages/1d/fc/716c1e62e512ef1c160e7984a73a5fc7df45166f2ff3f254e71c58076f7c/libclang-18.1.1-py2.py3-none-manylinux2010_x86_64.whl",
        ],
        "version": "18.1.1",
    },
    "dx_libclang_macos_arm64": {
        "sha256": "83ce5045d101b669ac38e6da8e58765f12da2d3aafb3b9b98d88b286a60964d8",
        "type": "zip",
        "urls": [
            "https://files.pythonhosted.org/packages/db/ed/1df62b44db2583375f6a8a5e2ca5432bbdc3edb477942b9b7c848c720055/libclang-18.1.1-py2.py3-none-macosx_11_0_arm64.whl",
        ],
        "version": "18.1.1",
    },
    "dx_libclang_macos_x86_64": {
        "sha256": "6f14c3f194704e5d09769108f03185fce7acaf1d1ae4bbb2f30a72c2400cb7c5",
        "type": "zip",
        "urls": [
            "https://files.pythonhosted.org/packages/e2/e5/fc61bbded91a8830ccce94c5294ecd6e88e496cc85f6704bf350c0634b70/libclang-18.1.1-py2.py3-none-macosx_10_9_x86_64.whl",
        ],
        "version": "18.1.1",
    },
    "dx_libclang_windows_arm64": {
        "sha256": "3f0e1f49f04d3cd198985fea0511576b0aee16f9ff0e0f0cad7f9c57ec3c20e8",
        "type": "zip",
        "urls": [
            "https://files.pythonhosted.org/packages/71/cf/e01dc4cc79779cd82d77888a88ae2fa424d93b445ad4f6c02bfc18335b70/libclang-18.1.1-py2.py3-none-win_arm64.whl",
        ],
        "version": "18.1.1",
    },
    "dx_libclang_windows_x86_64": {
        "sha256": "4dd2d3b82fab35e2bf9ca717d7b63ac990a3519c7e312f19fa8e86dcc712f7fb",
        "type": "zip",
        "urls": [
            "https://files.pythonhosted.org/packages/0b/2d/3f480b1e1d31eb3d6de5e3ef641954e5c67430d5ac93b7fa7e07589576c7/libclang-18.1.1-py2.py3-none-win_amd64.whl",
        ],
        "version": "18.1.1",
    },
    "dx_libfuzzer_dotnet": {
        "sha256": "c7e8281f29072c9a067d703aeeaaf8aa6b7b063cba2d3bd67cb8d85a48fa7c94",
        "strip_prefix": "libfuzzer-dotnet-bd39d4e88d715ab460a929943645be2a186cde52",
        "urls": [
            "https://github.com/Metalnem/libfuzzer-dotnet/archive/bd39d4e88d715ab460a929943645be2a186cde52.tar.gz",
        ],
        "version": "bd39d4e88d715ab460a929943645be2a186cde52",
    },
    "dx_luacats_busted": {
        "sha256": "c33499e7be61511ac48f4815777c3df55322d0ee61fd92c223921999e5543ce8",
        "strip_prefix": "busted-5ed85d0e016a5eb5eca097aa52905eedf1b180f1",
        "urls": [
            "https://github.com/LuaCATS/busted/archive/5ed85d0e016a5eb5eca097aa52905eedf1b180f1.tar.gz",
        ],
        "version": "5ed85d0e016a5eb5eca097aa52905eedf1b180f1",
    },
    "dx_luacats_luassert": {
        "sha256": "236ee34400c553924803a0ce155d3b7d6f0fe4e5577f5eb34b91f96e9f42cea5",
        "strip_prefix": "luassert-d3528bb679302cbfdedefabb37064515ab95f7b9",
        "urls": [
            "https://github.com/LuaCATS/luassert/archive/d3528bb679302cbfdedefabb37064515ab95f7b9.tar.gz",
        ],
        "version": "d3528bb679302cbfdedefabb37064515ab95f7b9",
    },
    "dx_luacov": {
        "sha256": "791a4a93a21b7288b1555cda8b7ad1ee0540ea606bd5dcc1028e76eeaec0e3d3",
        "strip_prefix": "luacov-0.17.0",
        "urls": [
            "https://github.com/lunarmodules/luacov/archive/refs/tags/v0.17.0.tar.gz",
        ],
        "version": "0.17.0",
    },
    "dx_luacov_reporter_lcov": {
        "sha256": "e450b209e54eea225546e8bdc5bb10bb9ba2e6d26200cfd7818031f6ef3c4640",
        "strip_prefix": "luacov-reporter-lcov-0.2",
        "urls": [
            "https://github.com/daurnimator/luacov-reporter-lcov/archive/refs/tags/v0.2.tar.gz",
        ],
        "version": "0.2",
    },
    "dx_luafilesystem": {
        "sha256": "1142c1876e999b3e28d1c236bf21ffd9b023018e336ac25120fb5373aade1450",
        "strip_prefix": "luafilesystem-1_9_0",
        "urls": [
            "https://github.com/lunarmodules/luafilesystem/archive/refs/tags/v1_9_0.tar.gz",
        ],
        "version": "1_9_0",
    },
    "dx_netcore_ref": {
        "sha256": "bfac48f29c233676ff6e96e74f79f7e63cff0ba39bae052ba5ce4fc5a70ca497",
        "type": "zip",
        "urls": [
            "https://api.nuget.org/v3-flatcontainer/microsoft.netcore.app.ref/11.0.1/microsoft.netcore.app.ref.11.0.1.nupkg",
        ],
        "version": "11.0.1",
    },
    "dx_ocaml_dune": {
        "sha256": "472798691b0216daf538709f0f4703b3617ef24ad0866c9096068baaba4d762a",
        "strip_prefix": "dune-3.24.2",
        "urls": [
            "https://github.com/ocaml/dune/releases/download/3.24.2/dune-3.24.2.tbz",
        ],
        "version": "3.24.2",
    },
    "dx_ocaml_src": {
        "sha256": "bb3ffef5e4fce4f04915b9f254f570663311e1f227fd669aa87a5ef7de9a1523",
        "strip_prefix": "ocaml-5.5.2",
        "urls": [
            "https://github.com/ocaml/ocaml/releases/download/5.5.2/ocaml-5.5.2.tar.gz",
        ],
        "version": "5.5.2",
    },
    "dx_opam_repository": {
        "sha256": "f6c38ba5a0ef7facfedaf046358b722e63ae9d1a1aa7ebc773a17ecb5752473a",
        "strip_prefix": "opam-repository-691408b00730fcedbd3e30ccdb42c388a83fd304",
        "urls": [
            "https://github.com/ocaml/opam-repository/archive/691408b00730fcedbd3e30ccdb42c388a83fd304.tar.gz",
        ],
        "version": "691408b00730fcedbd3e30ccdb42c388a83fd304",
    },
    "dx_penlight": {
        "sha256": "b7a2c3e65799a649d29e9927a337f99cca2a5fc46367a0ce101435be74e53b39",
        "strip_prefix": "Penlight-1.15.0",
        "urls": [
            "https://github.com/lunarmodules/Penlight/archive/refs/tags/1.15.0.tar.gz",
        ],
        "version": "1.15.0",
    },
    "dx_pmd_core_src": {
        "sha256": "dc789e1ad76b2857d56a6d3dfa49c0a2e9c496326844e3beb77fe488f67d38e3",
        "type": "zip",
        "urls": [
            "https://maven-central.storage-download.googleapis.com/maven2/net/sourceforge/pmd/pmd-core/7.29.0/pmd-core-7.29.0-sources.jar",
            "https://repo1.maven.org/maven2/net/sourceforge/pmd/pmd-core/7.29.0/pmd-core-7.29.0-sources.jar",
        ],
        "version": "7.29.0",
    },
    "dx_psscriptanalyzer": {
        "output": "PSScriptAnalyzer",
        "sha256": "14e634c828eb98efb9f40b2918ba90f139ed5eccdf663a2a747736d996995d60",
        "type": "zip",
        "urls": [
            "https://www.powershellgallery.com/api/v2/package/PSScriptAnalyzer/1.25.0",
        ],
        "version": "1.25.0",
    },
    "dx_sbt_launch": {
        "sha256": "0468fd6c76774fed16639f62354796102b49199bf1f2b6371a0e1449f20d1c75",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/scala-sbt/sbt-launch/2.1.4/sbt-launch-2.1.4.jar",
        ],
        "version": "2.1.4",
    },
    "dx_sbt_test_interface": {
        "sha256": "15f70b38bb95f3002fec9aea54030f19bb4ecfbad64c67424b5e5fea09cd749e",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/scala-sbt/test-interface/1.0/test-interface-1.0.jar",
        ],
        "version": "1.0",
    },
    "dx_scala3_library_jar": {
        "path": "scala3-library_3.jar",
        "sha256": "b98930830a1b32eea10a21a2deb2f7d723265e3016e95c58147646d03e3cb4de",
        "type": "file",
        "urls": [
            "https://repo1.maven.org/maven2/org/scala-lang/scala3-library_3/3.3.9/scala3-library_3-3.3.9.jar",
        ],
        "version": "3.3.9",
    },
    "dx_scala_library_jar": {
        "path": "scala-library.jar",
        "sha256": "4e85d96ff7bc7dc627985523c3541b9917aaa08e956391380c42db21a2c4e5a0",
        "type": "file",
        "urls": [
            "https://repo1.maven.org/maven2/org/scala-lang/scala-library/2.13.18/scala-library-2.13.18.jar",
        ],
        "version": "2.13.18",
    },
    "dx_selene_src": {
        "sha256": "cd208a4b3bae38decc9c7bb797c19615caaecf67606b3e593ca60b64d3416cd5",
        "strip_prefix": "selene-0.32.0",
        "urls": [
            "https://github.com/Kampfkarren/selene/archive/refs/tags/0.32.0.tar.gz",
        ],
        "version": "0.32.0",
    },
    "dx_thrift": {
        "sha256": "66da4707214c54c94bac082103dc67adaf9e08925662700f269170a7b534b214",
        "strip_prefix": "thrift-0.25.0",
        "urls": [
            "https://archive.apache.org/dist/thrift/0.25.0/thrift-0.25.0.tar.gz",
            "https://dlcdn.apache.org/thrift/0.25.0/thrift-0.25.0.tar.gz",
            "https://downloads.apache.org/thrift/0.25.0/thrift-0.25.0.tar.gz",
        ],
        "version": "0.25.0",
    },
    "dx_thrift_commons_lang3": {
        "sha256": "4eeeae8d20c078abb64b015ec158add383ac581571cddc45c68f0c9ae0230720",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/apache/commons/commons-lang3/3.18.0/commons-lang3-3.18.0.jar",
        ],
        "version": "3.18.0",
    },
    "dx_thrift_slf4j": {
        "sha256": "7b751d952061954d5abfed7181c1f645d336091b679891591d63329c622eb832",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/slf4j/slf4j-api/2.0.17/slf4j-api-2.0.17.jar",
        ],
        "version": "2.0.17",
    },
    "dx_wartremover_2_12_21": {
        "sha256": "cc8c99fef71ed9a1c0e73c614341ce7502a1f4386b64b2e73f09edfe19419d4b",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/wartremover/wartremover_2.12.21/3.6.3/wartremover_2.12.21-3.6.3.jar",
        ],
        "version": "3.6.3",
    },
    "dx_wartremover_2_13_18": {
        "sha256": "664ca85db1aca4c7b490e31d6bba542294f53141ba9c190aa51613a8d3863373",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/wartremover/wartremover_2.13.18/3.6.3/wartremover_2.13.18-3.6.3.jar",
        ],
        "version": "3.6.3",
    },
    "dx_wartremover_3_10_0": {
        "sha256": "346921ec90c7335a02d4b7b568d4ba82d33f639f5ceeac39ffc55c4f2056d648",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/wartremover/wartremover_3.10.0/3.6.3/wartremover_3.10.0-3.6.3.jar",
        ],
        "version": "3.6.3",
    },
    "dx_wartremover_3_3_9": {
        "sha256": "ba34f810de13d8d8882e63d809d056c35b09c74e30a867855bf3f76fda44f126",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/wartremover/wartremover_3.3.9/3.6.3/wartremover_3.3.9-3.6.3.jar",
        ],
        "version": "3.6.3",
    },
    "dx_wartremover_3_4_3": {
        "sha256": "f039e77c93947fe6fee54f7de6a318e474b7f8816b9ebbfb10fb87385eb5d7b7",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/wartremover/wartremover_3.4.3/3.5.8/wartremover_3.4.3-3.5.8.jar",
        ],
        "version": "3.5.8",
    },
    "dx_wartremover_3_5_2": {
        "sha256": "5dd49ec68ea35cd92b2c9026f1b73fd08613007cee5dd05a3ffdd595aad43ad3",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/wartremover/wartremover_3.5.2/3.5.8/wartremover_3.5.2-3.5.8.jar",
        ],
        "version": "3.5.8",
    },
    "dx_wartremover_3_6_4": {
        "sha256": "38ebddf0ace1c390fc60edbcfaac49f15b395fe603896d6e3fcea61979b133be",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/wartremover/wartremover_3.6.4/3.5.8/wartremover_3.6.4-3.5.8.jar",
        ],
        "version": "3.5.8",
    },
    "dx_wartremover_3_7_4": {
        "sha256": "a3f1d8b4167b8f4fe42c974f663307d367a837558f20f296cc9263f15ff0ca7c",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/wartremover/wartremover_3.7.4/3.6.3/wartremover_3.7.4-3.6.3.jar",
        ],
        "version": "3.6.3",
    },
    "dx_wartremover_3_8_4": {
        "sha256": "3e216f3f238be3ed7f3b85f5bfdfc3e6c1d85dc7358241d579b9eb48286614e9",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/wartremover/wartremover_3.8.4/3.6.3/wartremover_3.8.4-3.6.3.jar",
        ],
        "version": "3.6.3",
    },
    "dx_wartremover_3_9_0": {
        "sha256": "085ce8ce3354919bb4405207ad39264f9cbe2d390f096cacbd2e7a08832dac8e",
        "type": "jar",
        "urls": [
            "https://repo1.maven.org/maven2/org/wartremover/wartremover_3.9.0/3.6.3/wartremover_3.9.0-3.6.3.jar",
        ],
        "version": "3.6.3",
    },
    "dx_windows_support": {
        "sha256": "9930fedd440ce0ca99316034cefb3a90f06c36ba03b4e10861fcbfd6209b829d",
        "strip_prefix": "windows_support-0.5.0",
        "urls": [
            "https://github.com/hermeticbuild/windows_support/releases/download/v0.5.0/windows_support-v0.5.0.tar.gz",
        ],
        "version": "0.5.0",
    },
    "erlang_app_thoas": {
        "sha256": "9187a4a283a4cdb0640d9ab84575e2cbe47fe68366fd47ea4a8a983def415207",
        "strip_prefix": "thoas-1.2.1",
        "urls": [
            "https://github.com/lpil/thoas/archive/refs/tags/v1.2.1.tar.gz",
        ],
        "version": "1.2.1",
    },
    "foreign_cmake_zlib": {
        "sha256": "02dd159783677a749c04adbdd02b55b8a2bcc7e054f51b76b549199a916ad584",
        "strip_prefix": "zlib-1.4",
        "urls": [
            "https://github.com/madler/zlib/releases/download/v1.4/zlib-1.4.tar.gz",
        ],
        "version": "1.4",
    },
    "gh_linux_arm64": {
        "cpu": "aarch64",
        "exe": "bin/gh",
        "os": "linux",
        "sha256": "5e8a0c51e1a8345f36bd0b8bb88604b6a5388df16f3ab3e3b9b6d794fa223a67",
        "strip_prefix": "gh_2.106.0_linux_arm64",
        "urls": [
            "https://github.com/cli/cli/releases/download/v2.106.0/gh_2.106.0_linux_arm64.tar.gz",
        ],
        "version": "2.106.0",
    },
    "gh_linux_x86_64": {
        "cpu": "x86_64",
        "exe": "bin/gh",
        "os": "linux",
        "sha256": "a476449fa9625413c54a3734eded62e9e480e49f421ff08e7f3b3879c059a033",
        "strip_prefix": "gh_2.106.0_linux_amd64",
        "urls": [
            "https://github.com/cli/cli/releases/download/v2.106.0/gh_2.106.0_linux_amd64.tar.gz",
        ],
        "version": "2.106.0",
    },
    "gh_macos_arm64": {
        "cpu": "aarch64",
        "exe": "bin/gh",
        "os": "macos",
        "sha256": "22b2b723dfbc69b6022b1b08604ff51c0db5aa8b6774b4ced1a47b8413a995d6",
        "strip_prefix": "gh_2.106.0_macOS_arm64",
        "urls": [
            "https://github.com/cli/cli/releases/download/v2.106.0/gh_2.106.0_macOS_arm64.zip",
        ],
        "version": "2.106.0",
    },
    "gh_macos_x86_64": {
        "cpu": "x86_64",
        "exe": "bin/gh",
        "os": "macos",
        "sha256": "f43a04a5ffe0717e2e39d7591cbc50db24c6c38d09d0ea4998be27cd197758e3",
        "strip_prefix": "gh_2.106.0_macOS_amd64",
        "urls": [
            "https://github.com/cli/cli/releases/download/v2.106.0/gh_2.106.0_macOS_amd64.zip",
        ],
        "version": "2.106.0",
    },
    "gh_windows_arm64": {
        "cpu": "aarch64",
        "exe": "bin/gh.exe",
        "os": "windows",
        "sha256": "6099b15d88eb96b7955050e84bd002432f9572857402d7f342c87cfaeaa83082",
        "urls": [
            "https://github.com/cli/cli/releases/download/v2.106.0/gh_2.106.0_windows_arm64.zip",
        ],
        "version": "2.106.0",
    },
    "gh_windows_x86_64": {
        "cpu": "x86_64",
        "exe": "bin/gh.exe",
        "os": "windows",
        "sha256": "d406f442ca0baa3d3e9c695e9cded1aa48e67dad3294b8947e5ab84f980b4844",
        "urls": [
            "https://github.com/cli/cli/releases/download/v2.106.0/gh_2.106.0_windows_amd64.zip",
        ],
        "version": "2.106.0",
    },
    "git_source": {
        "sha256": "f0b0bf89264b9bd2e1c640363e7529643989da76281600473c50745cd34a607f",
        "strip_prefix": "git-2.56.1",
        "urls": [
            "https://www.kernel.org/pub/software/scm/git/git-2.56.1.tar.xz",
            "https://mirrors.edge.kernel.org/pub/software/scm/git/git-2.56.1.tar.xz",
        ],
        "version": "2.56.1",
    },
    "japicmp_jar": {
        "path": "japicmp.jar",
        "sha256": "1b69870198a6d321139f3cfa9f47ccbf3eea4b91167fefd3c69c77e9cc213917",
        "type": "file",
        "urls": [
            "https://repo1.maven.org/maven2/com/github/siom79/japicmp/japicmp/0.27.0/japicmp-0.27.0-jar-with-dependencies.jar",
        ],
        "version": "0.27.0",
    },
    "julia_src": {
        "sha256": "51581d406aa4fa05f65f2abc81dcc474fb11af4833c09ed6a9f1a2cfa8b06916",
        "strip_prefix": "julia-1.13.5",
        "urls": [
            "https://github.com/JuliaLang/julia/releases/download/v1.13.5/julia-1.13.5.tar.gz",
        ],
        "version": "1.13.5",
    },
    "julia_src_libllvm": {
        "sha256": "7fbae13f564f99afb9f8cc9ce8f95631f2eebf5f8bc84a225d4c441d7e245131",
        "type": "tar.gz",
        "urls": [
            "https://github.com/JuliaBinaryWrappers/libLLVM_jll.jl/releases/download/libLLVM-v20.1.8%2B2/libLLVM.v20.1.8.x86_64-linux-gnu-cxx11-llvm_version%2B20.tar.gz",
        ],
        "version": "20.1.8+2",
    },
    "julia_src_libllvm_aarch64": {
        "sha256": "d1914142ca42d0b1d4cf44270c6b53cbccb6abb051cdbd75c45ae83a2d24a727",
        "type": "tar.gz",
        "urls": [
            "https://github.com/JuliaBinaryWrappers/libLLVM_jll.jl/releases/download/libLLVM-v20.1.8%2B2/libLLVM.v20.1.8.aarch64-linux-gnu-cxx11-llvm_version%2B20.tar.gz",
        ],
        "version": "20.1.8+2",
    },
    "julia_src_libunwind": {
        "sha256": "8c45bece9657cf47c90dc97d007b4d1a4e5f70df5f9e68df7ac9fb91f38b1163",
        "type": "tar.gz",
        "urls": [
            "https://github.com/JuliaBinaryWrappers/LibUnwind_jll.jl/releases/download/LibUnwind-v1.8.3%2B1/LibUnwind.v1.8.3.x86_64-linux-gnu.tar.gz",
        ],
        "version": "1.8.3+1",
    },
    "julia_src_libunwind_aarch64": {
        "sha256": "929605b188b70c31e9cc214d84bb91975e845ddd9966339fab936a184c65bae1",
        "type": "tar.gz",
        "urls": [
            "https://github.com/JuliaBinaryWrappers/LibUnwind_jll.jl/releases/download/LibUnwind-v1.8.3%2B1/LibUnwind.v1.8.3.aarch64-linux-gnu.tar.gz",
        ],
        "version": "1.8.3+1",
    },
    "julia_src_libuv": {
        "sha256": "e1b328a509bedbe25f8426fee10e39e997bee10f5b141781c7a2c365e0bbb709",
        "type": "tar.gz",
        "urls": [
            "https://github.com/JuliaBinaryWrappers/LibUV_jll.jl/releases/download/LibUV-v2.0.1%2B22/LibUV.v2.0.1.x86_64-linux-gnu.tar.gz",
        ],
        "version": "2.0.1+22",
    },
    "julia_src_libuv_aarch64": {
        "sha256": "7c39ba24ce5f5bb3737d1e11fbc4410faa1d00d47444cc7fcf997ddf507f150b",
        "type": "tar.gz",
        "urls": [
            "https://github.com/JuliaBinaryWrappers/LibUV_jll.jl/releases/download/LibUV-v2.0.1%2B22/LibUV.v2.0.1.aarch64-linux-gnu.tar.gz",
        ],
        "version": "2.0.1+22",
    },
    "julia_src_utf8proc": {
        "sha256": "8b9d92ebfc6ff54cf34b0f1d5879e284aebd67f0b44999497a9c7a918061f49b",
        "strip_prefix": "utf8proc-e5e799221b45bbb90f5fdc5c69b6b8dfbf017e78",
        "type": "tar.gz",
        "urls": [
            "https://github.com/JuliaStrings/utf8proc/archive/e5e799221b45bbb90f5fdc5c69b6b8dfbf017e78.tar.gz",
        ],
        "version": "e5e799221b45bbb90f5fdc5c69b6b8dfbf017e78",
    },
    "julia_src_zstd": {
        "sha256": "63ffcb400df48ca13ab85a8f85193b50bd056a3f7d8b6c6b2c9f14555ad25b6c",
        "type": "tar.gz",
        "urls": [
            "https://github.com/JuliaBinaryWrappers/Zstd_jll.jl/releases/download/Zstd-v1.6.0%2B1/Zstd.v1.6.0.x86_64-linux-gnu.tar.gz",
        ],
        "version": "1.6.0+1",
    },
    "julia_src_zstd_aarch64": {
        "sha256": "4d9206874b78706f1df88e316595231a71b903bd765dabf127f4d0d57a39a2bc",
        "type": "tar.gz",
        "urls": [
            "https://github.com/JuliaBinaryWrappers/Zstd_jll.jl/releases/download/Zstd-v1.6.0%2B1/Zstd.v1.6.0.aarch64-linux-gnu.tar.gz",
        ],
        "version": "1.6.0+1",
    },
    "kcov": {
        "sha256": "b3842b5d918699e2ce428be4c8e8232dc4083e2b28a16bf3ecb1d226e25fdb85",
        "strip_prefix": "kcov-44",
        "urls": [
            "https://github.com/SimonKagstrom/kcov/archive/refs/tags/v44.tar.gz",
        ],
        "version": "44",
    },
    "lua_app_inspect": {
        "sha256": "43386a613f9916186af4919f36392d8b8dad8c4428a5f8c85ebac80acba71eeb",
        "strip_prefix": "inspect.lua-3.1.3",
        "urls": [
            "https://github.com/kikito/inspect.lua/archive/refs/tags/v3.1.3.tar.gz",
        ],
        "version": "3.1.3",
    },
    "nfpm_linux_arm64": {
        "sha256": "c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde",
        "urls": [
            "https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Linux_arm64.tar.gz",
        ],
        "version": "2.49.2",
    },
    "nfpm_linux_x86_64": {
        "sha256": "494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15",
        "urls": [
            "https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Linux_x86_64.tar.gz",
        ],
        "version": "2.49.2",
    },
    "nfpm_macos_arm64": {
        "sha256": "fefbb37d38ab236eb467d01ae231354e87bdeca49556fab0a3799d75de1900c5",
        "urls": [
            "https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Darwin_arm64.tar.gz",
        ],
        "version": "2.49.2",
    },
    "nfpm_macos_x86_64": {
        "sha256": "9d1da4552d61985a234904fb09323b0df334392e439f5957e3bff85408e71d1e",
        "urls": [
            "https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Darwin_x86_64.tar.gz",
        ],
        "version": "2.49.2",
    },
    "nfpm_windows_arm64": {
        "sha256": "1bc443d600727be7c3304032c4ce29ef09f0bc8f03ccdd9a030d1742dfa357c5",
        "urls": [
            "https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Windows_arm64.zip",
        ],
        "version": "2.49.2",
    },
    "nfpm_windows_x86_64": {
        "sha256": "bff0281ea31e9606b203809750309073b7a721bac09e6d866b9b917125c73aa0",
        "urls": [
            "https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Windows_x86_64.zip",
        ],
        "version": "2.49.2",
    },
    "opam_linux_arm64": {
        "cpu": "aarch64",
        "exe": "opam",
        "executable": True,
        "os": "linux",
        "path": "opam",
        "sha256": "8b24ef2f3f44a31763f54878454fb52afa1f2db7e00abed58b8d4e7ee7e290a6",
        "type": "file",
        "urls": [
            "https://github.com/ocaml/opam/releases/download/2.6.1/opam-2.6.1-arm64-linux",
        ],
        "version": "2.6.1",
    },
    "opam_linux_x86_64": {
        "cpu": "x86_64",
        "exe": "opam",
        "executable": True,
        "os": "linux",
        "path": "opam",
        "sha256": "b533d393a6967150d6ef41cb3d71e147e93ecbabeb59e921aa412c0ae79ebe3d",
        "type": "file",
        "urls": [
            "https://github.com/ocaml/opam/releases/download/2.6.1/opam-2.6.1-x86_64-linux",
        ],
        "version": "2.6.1",
    },
    "opam_macos_arm64": {
        "cpu": "aarch64",
        "exe": "opam",
        "executable": True,
        "os": "macos",
        "path": "opam",
        "sha256": "3e7f67bda3ba0bf72f597917b17dc337ed5a1bd48224df8b747bb35ce05c569e",
        "type": "file",
        "urls": [
            "https://github.com/ocaml/opam/releases/download/2.6.1/opam-2.6.1-arm64-macos",
        ],
        "version": "2.6.1",
    },
    "opam_macos_x86_64": {
        "cpu": "x86_64",
        "exe": "opam",
        "executable": True,
        "os": "macos",
        "path": "opam",
        "sha256": "c5bb19c813ae9a4317b5ff2845ba52a51c96648c08faa0ecc14900fb61b198c7",
        "type": "file",
        "urls": [
            "https://github.com/ocaml/opam/releases/download/2.6.1/opam-2.6.1-x86_64-macos",
        ],
        "version": "2.6.1",
    },
    "opam_windows_x86_64": {
        "cpu": "x86_64",
        "exe": "opam.exe",
        "executable": True,
        "os": "windows",
        "path": "opam.exe",
        "sha256": "2548f0592abfa728432c85ef6d08bf97c295c1859ddca61876e33884336c130c",
        "type": "file",
        "urls": [
            "https://github.com/ocaml/opam/releases/download/2.6.1/opam-2.6.1-x86_64-windows.exe",
        ],
        "version": "2.6.1",
    },
    "rules_cuda": {
        "sha256": "9d08a159ee787c62028d8db738b448796e2dbdae56969135836993c2a3e18aa7",
        "strip_prefix": "rules_cuda-0488dd782551ef94a17debfe9531a0a3900292bc",
        "urls": [
            "https://github.com/bazel-contrib/rules_cuda/archive/0488dd782551ef94a17debfe9531a0a3900292bc.tar.gz",
        ],
        "version": "0488dd782551ef94a17debfe9531a0a3900292bc",
    },
    "rules_d": {
        "sha256": "537cb099e1daec4ddb18e9c39d5be2b80d1cbbdad6dde62e09f3f7ee2a0f8bee",
        "strip_prefix": "rules_d-0.13.1",
        "urls": [
            "https://github.com/bazel-contrib/rules_d/archive/refs/tags/v0.13.1.tar.gz",
        ],
        "version": "0.13.1",
    },
    "rules_dotnet": {
        "sha256": "aff55abade9f0327149075fbfd0c477c86f7e65a0e087b1dd2797445ecfb4b05",
        "strip_prefix": "rules_dotnet-0.23.0",
        "urls": [
            "https://github.com/bazel-contrib/rules_dotnet/releases/download/v0.23.0/rules_dotnet-v0.23.0.tar.gz",
        ],
        "version": "0.23.0",
    },
    "rules_foreign_cc": {
        "sha256": "3d089c46c1bbd7da10446de457ae3cfbe7b0cfae8836d6225f62a15c90134caa",
        "strip_prefix": "rules_foreign_cc-0.17.0",
        "urls": [
            "https://github.com/bazel-contrib/rules_foreign_cc/releases/download/0.17.0/rules_foreign_cc-0.17.0.tar.gz",
        ],
        "version": "0.17.0",
    },
    "rules_fortran": {
        "sha256": "94328baa9c49617dcd9f203b4d1bbacdb5b04e939ea08d21023ce3bb940aedfa",
        "strip_prefix": "rules_fortran-366f16ba04e0f6560b319b85db17132a273223f1",
        "urls": [
            "https://github.com/miinso/rules_fortran/archive/366f16ba04e0f6560b319b85db17132a273223f1.tar.gz",
        ],
        "version": "366f16ba04e0f6560b319b85db17132a273223f1",
    },
    "rules_haskell": {
        "sha256": "44b6573f55008fd20813e41f462799e8cb9ba094efec1124c8b64c2474b8ca91",
        "strip_prefix": "rules_haskell-4a7c826a71e62169504426aece2486c47363430b",
        "urls": [
            "https://github.com/tweag/rules_haskell/archive/4a7c826a71e62169504426aece2486c47363430b.tar.gz",
        ],
        "version": "4a7c826a71e62169504426aece2486c47363430b",
    },
    "rules_julia": {
        "sha256": "791f7b6f3368922d24fbda3de268655e9bc102f3d91fb9dbc5992984bf92c73b",
        "strip_prefix": "rules_julia-0.10.0",
        "urls": [
            "https://github.com/periareon/rules_julia/archive/0.10.0.tar.gz",
        ],
        "version": "0.10.0",
    },
    "rules_perl": {
        "sha256": "290996e890f787ff60a3d0f830b26950b2f04a06d2a4c675ebbd24555ab68c84",
        "urls": [
            "https://github.com/bazel-contrib/rules_perl/releases/download/2.1.1/rules_perl-2.1.1.tar.gz",
        ],
        "version": "2.1.1",
    },
    "rules_powershell": {
        "sha256": "b00cdbd34bc8788ab0ada1e596305a7999df604b804cfafbeaf6a5326432a65b",
        "urls": [
            "https://github.com/periareon/rules_powershell/releases/download/0.4.0/rules_powershell-0.4.0.tar.gz",
        ],
        "version": "0.4.0",
    },
    "rules_ruby": {
        "sha256": "146cc29f7837de61b30d6cc3dc44ecdd530f1c1244ab05ec9bce3c48fe0c3513",
        "strip_prefix": "rules_ruby-82a5df325c8b68d7f08d78293fd541047503ddac",
        "urls": [
            "https://github.com/bazel-contrib/rules_ruby/archive/82a5df325c8b68d7f08d78293fd541047503ddac.tar.gz",
        ],
        "version": "82a5df325c8b68d7f08d78293fd541047503ddac",
    },
    "rules_scala": {
        "sha256": "1f8eb60ae5bd6d7ad08c8e54edcb1492eaf08cceaa9579152d06d2033b4a689d",
        "strip_prefix": "rules_scala-7.4.1",
        "urls": [
            "https://github.com/bazel-contrib/rules_scala/releases/download/v7.4.1/rules_scala-v7.4.1.tar.gz",
        ],
        "version": "7.4.1",
    },
    "rules_zig": {
        "sha256": "f01133938039a67391bb91bac1a5c1c857afba5be004478b352ae210e39fdb8e",
        "strip_prefix": "rules_zig-0.18.0",
        "urls": [
            "https://github.com/hermeticbuild/rules_zig/releases/download/v0.18.0/rules_zig-0.18.0.tar.gz",
        ],
        "version": "0.18.0",
    },
    "shared_tasks_adler2": {
        "sha256": "320119579fcad9c21884f5c4861d16174d0e06250625266f50fe6898340abefa",
        "strip_prefix": "adler2-2.0.1",
        "type": "tar.gz",
        "urls": [
            "https://static.crates.io/crates/adler2/adler2-2.0.1.crate",
        ],
        "version": "2.0.1",
    },
    "stack_linux_arm64": {
        "sha256": "1617ae9976a5cd38ad4daec583b026b589eb45d5482afb045cd4ca8c8d0de6d0",
        "strip_prefix": "stack-3.11.1-linux-aarch64",
        "urls": [
            "https://github.com/commercialhaskell/stack/releases/download/v3.11.1/stack-3.11.1-linux-aarch64.tar.gz",
        ],
        "version": "3.11.1",
    },
    "stack_linux_x86_64": {
        "sha256": "1fda71e657cd8d355625cc66b61b352699279dfee2664c014a392163bd19a952",
        "strip_prefix": "stack-3.11.1-linux-x86_64",
        "urls": [
            "https://github.com/commercialhaskell/stack/releases/download/v3.11.1/stack-3.11.1-linux-x86_64.tar.gz",
        ],
        "version": "3.11.1",
    },
    "stack_macos_arm64": {
        "sha256": "652572ddf74616a7975892de9c61a9e5e6b5979db4f9b00fcd659ac6a15d7330",
        "strip_prefix": "stack-3.11.1-osx-aarch64",
        "urls": [
            "https://github.com/commercialhaskell/stack/releases/download/v3.11.1/stack-3.11.1-osx-aarch64.tar.gz",
        ],
        "version": "3.11.1",
    },
    "stack_windows_x86_64": {
        "sha256": "333526925874611fbb9df68825e2980b9623bf1f0cfafa7334f210239b9c4834",
        "strip_prefix": "stack-3.11.1-windows-x86_64",
        "urls": [
            "https://github.com/commercialhaskell/stack/releases/download/v3.11.1/stack-3.11.1-windows-x86_64.tar.gz",
        ],
        "version": "3.11.1",
    },
    "zig_app_xxhash": {
        "sha256": "5738270935e7c3d38a79b3adf7c9692566ce7895a25f67de43ad52ab504acd32",
        "strip_prefix": "xxHash-0.8.4",
        "urls": [
            "https://github.com/Cyan4973/xxHash/archive/refs/tags/v0.8.4.tar.gz",
        ],
        "version": "0.8.4",
    },
}

TOOLCHAINS = {
    "dx_cmake": {
        "compatible_with": "exec",
        "toolchain_type": "//cmake:toolchain_type",
    },
    "dx_coreutils": {
        "compatible_with": "exec",
        "toolchain_type": "//core/coreutils:toolchain_type",
    },
    "dx_ninja": {
        "compatible_with": "exec",
        "toolchain_type": "//core/foreign_cc:ninja_toolchain_type",
    },
}
