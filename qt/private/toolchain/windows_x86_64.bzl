"""Pinned Qt archives of the windows_x86_64 cell."""

load(":windows.bzl", "windows_cell")

visibility("private")

CELL, IDENTITY = windows_cell(
    arch = "x86_64",
    suffix = "-Windows-Windows_11_24H2-MSVC2022-Windows-Windows_11_24H2-X86_64.7z",
    sha256 = {
        "qtbase": "219d1b86def3be418e31d704572bc4acc91b2ec373c65595c9fb12b42bf098dc",
        "qtdeclarative": "258146e9972fadbc1162cda31c7d7ed7e627f5022b2a848f2edb84d9c2ce27db",
        "qttools": "73328e361429378df518f391ebe4d82c51e833f4d5a951692768ab5a5a1d7da5",
    },
    directory = "windows_x86/desktop/qt6_6120/qt6_6120_msvc2022_64/qt.qt6.6120.win64_msvc2022_64",
)
