"""Pinned Qt archives of the windows_arm64 cell."""

load(":windows.bzl", "windows_cell")

visibility("private")

CELL, IDENTITY = windows_cell(
    arch = "aarch64",
    suffix = "-Windows-Windows_11_23H2-MSVC2022-Windows-Windows_11_23H2-AARCH64.7z",
    sha256 = {
        "qtbase": "4734f7292a0b86ac2bf1a084fa864da521b7ef4467ba8af772f5d93903f9e6c1",
        "qtdeclarative": "12a454d34aea92cd7f54ee584337b293b22ffd8138b0e24a6ae47d355dbdd833",
        "qttools": "2df8376a2ddec62731890fbac3cc0a96a951f234707692d572f46e981d412f6d",
    },
    directory = "windows_arm64/desktop/qt6_6120/qt6_6120/qt.qt6.6120.win64_msvc2022_arm64",
)
