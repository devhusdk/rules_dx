"""Shared Qt rule constants."""

visibility(["//deploy/private"])

QT_REPOSITORY = "@@" + Label("@dx_qt").repo_name

QT_CC_HDRS = [".h", ".hh", ".hpp", ".hxx"]

QT_CC_SRCS = [".c", ".cc", ".cpp", ".cxx"]

QT_QML_SRCS = [".qml", ".js", ".mjs"]

QT_TOOL_ENV = {"LC_ALL": "C.UTF-8"}

QT_GENERATED = "_qt"
