load("@protobuf//bazel:cc_proto_library.bzl", "cc_proto_library")
load("@protobuf//bazel:proto_library.bzl", "proto_library")
load("@rules_cc//cc:cc_binary.bzl", "cc_binary")
load("@rules_cc//cc:cc_library.bzl", "cc_library")

package(default_visibility = ["//visibility:public"])

_AAPT2 = "frameworks/base/tools/aapt2"

_ANDROIDFW = "frameworks/base/libs/androidfw"

_CXX = [
    "-DNDEBUG",
    "-std=gnu++2b",
    "-fno-exceptions",
    "-fno-rtti",
    "-w",
]

cc_library(
    name = "headers",
    hdrs = glob([
        "system/libbase/include/**/*.h",
        "system/core/libutils/include/**/*.h",
        "system/core/libutils/binder/include/**/*.h",
        "system/core/libcutils/include/**/*.h",
        "system/logging/liblog/include/**/*.h",
        "system/core/libsystem/include/**/*.h",
        "frameworks/native/include/android/**/*.h",
        "system/libziparchive/include/**/*.h",
        "system/libziparchive/incfs_support/include/**/*.h",
        "system/incfs/incfs/util/include/**/*.h",
        "frameworks/base/libs/androidfw/include/**/*.h",
        "frameworks/base/libs/androidfw/include_pathutils/**/*.h",
        "frameworks/base/cmds/idmap2/libidmap2_policies/include/**/*.h",
    ]) + [
        "gen/build/version.h",
        "gen/gtest/gtest_prod.h",
    ],
    includes = [
        "frameworks/base/cmds/idmap2/libidmap2_policies/include",
        "frameworks/base/libs/androidfw/include",
        "frameworks/base/libs/androidfw/include_pathutils",
        "frameworks/native/include",
        "gen",
        "system/core/libcutils/include",
        "system/core/libsystem/include",
        "system/core/libutils/binder/include",
        "system/core/libutils/include",
        "system/incfs/incfs/util/include",
        "system/libbase",
        "system/libbase/include",
        "system/libziparchive/incfs_support/include",
        "system/libziparchive/include",
        "system/logging/liblog/include",
    ],
    deps = [
        "@fmt",
        "@zlib",
    ],
)

cc_library(
    name = "libs",
    srcs = ["system/libbase/" + f + ".cpp" for f in [
        "abi_compatibility",
        "chrono_utils",
        "file",
        "hex",
        "logging",
        "mapped_file",
        "parsebool",
        "parsenetaddress",
        "posix_strerror_r",
        "process",
        "properties",
        "result",
        "stringprintf",
        "strings",
        "threads",
        "errors_unix",
        "cmsg",
    ]] + ["system/logging/liblog/" + f + ".cpp" for f in [
        "log_event_list",
        "log_event_write",
        "logger_name",
        "logger_read",
        "logger_write",
        "logprint",
        "properties",
    ]] + ["system/core/libutils/" + f + ".cpp" for f in [
        "FileMap",
        "JenkinsHash",
        "Printer",
        "SystemClock",
        "Threads",
        "Timers",
        "Tokenizer",
        "misc",
    ]] + ["system/core/libutils/binder/" + f + ".cpp" for f in [
        "Errors",
        "RefBase",
        "SharedBuffer",
        "String16",
        "String8",
        "StrongPointer",
        "Unicode",
        "VectorImpl",
    ]] + [
        "system/core/libcutils/ashmem-host.cpp",
        "system/core/libcutils/native_handle.cpp",
        "system/core/libcutils/trace-host.cpp",
        "system/incfs/incfs/util/map_ptr.cpp",
        "system/libziparchive/zip_archive.cc",
        "system/libziparchive/zip_archive_stream_entry.cc",
        "system/libziparchive/zip_cd_entry_map.cc",
        "system/libziparchive/zip_error.cpp",
        "system/libziparchive/zip_writer.cc",
    ] + glob(
        [
            "system/libbase/*.h",
            "system/libziparchive/*.h",
            "system/core/libutils/binder/*.h",
            "system/logging/liblog/*.h",
        ],
    ),
    copts = _CXX + [
        "-DZLIB_CONST",
        "-D_FILE_OFFSET_BITS=64",
        "-DANDROID_UTILS_REF_BASE_DISABLE_IMPLICIT_CONSTRUCTION",
        "-DLIBLOG_LOG_TAG=1006",
        "-DSNET_EVENT_LOG_TAG=1397638484",
    ],
    deps = [
        ":headers",
        "@fmt",
        "@zlib",
    ],
)

cc_library(
    name = "androidfw",
    srcs = [_ANDROIDFW + "/" + f + ".cpp" for f in [
        "ApkAssets",
        "ApkParsing",
        "Asset",
        "AssetDir",
        "AssetManager",
        "AssetManager2",
        "AssetsProvider",
        "AttributeResolution",
        "BigBuffer",
        "BigBufferStream",
        "ChunkIterator",
        "ConfigDescription",
        "FileStream",
        "Idmap",
        "LoadedArsc",
        "Locale",
        "LocaleData",
        "misc",
        "NinePatch",
        "ObbFile",
        "PosixUtils",
        "Png",
        "PngChunkFilter",
        "PngCrunch",
        "ResourceTimer",
        "ResourceTypes",
        "ResourceUtils",
        "StreamingZipInflater",
        "StringPool",
        "TypeWrappers",
        "Util",
        "ZipFileRO",
        "ZipUtils",
        "PathUtils",
    ]],
    copts = _CXX + ["-DSTATIC_ANDROIDFW_FOR_TOOLS"],
    textual_hdrs = [_ANDROIDFW + "/LocaleDataTables.cpp"],
    deps = [
        ":headers",
        ":libs",
        "@libpng",
        "@zlib",
    ],
)

proto_library(
    name = "aapt2_proto",
    srcs = glob([_AAPT2 + "/*.proto"]),
)

cc_proto_library(
    name = "aapt2_cc_proto",
    deps = [":aapt2_proto"],
)

cc_library(
    name = "unicode_data",
    includes = [_AAPT2],
    textual_hdrs = [_AAPT2 + "/text/Unicode_data.cpp"],
)

cc_binary(
    name = "aapt2",
    srcs = glob(
        [
            _AAPT2 + "/**/*.cpp",
            _AAPT2 + "/**/*.h",
        ],
        exclude = [
            _AAPT2 + "/text/Unicode_data.cpp",
            _AAPT2 + "/**/*_test.cpp",
            _AAPT2 + "/test/**",
            _AAPT2 + "/integration-tests/**",
            _AAPT2 + "/tools/**",
        ],
    ),
    copts = _CXX + ["-DSTATIC_ANDROIDFW_FOR_TOOLS"],
    data = ["@libexpat//:COPYING"],
    includes = [_AAPT2],
    # Why: the sources include unistd.h, which Windows does not have.
    target_compatible_with = select({
        "@platforms//os:windows": ["@platforms//:incompatible"],
        "//conditions:default": [],
    }),
    deps = [
        ":aapt2_cc_proto",
        ":androidfw",
        ":headers",
        ":libs",
        ":unicode_data",
        "@libexpat",
        "@libpng",
        "@zlib",
    ],
)

cc_binary(
    name = "zipalign",
    srcs = ["build/tools/zipalign/" + f for f in [
        "ZipAlign.cpp",
        "ZipAlignMain.cpp",
        "ZipEntry.cpp",
        "ZipFile.cpp",
        "ZipEntry.h",
        "ZipFile.h",
        "include/ZipAlign.h",
    ]],
    copts = _CXX,
    data = ["@zopfli//:COPYING"],
    includes = ["build/tools/zipalign/include"],
    # Why: the sources include unistd.h and getopt.h, which Windows does not have.
    target_compatible_with = select({
        "@platforms//os:windows": ["@platforms//:incompatible"],
        "//conditions:default": [],
    }),
    deps = [
        ":headers",
        ":libs",
        "@zlib",
        "@zopfli",
    ],
)
