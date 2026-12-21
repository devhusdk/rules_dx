"""The upstream rules_dart providers the quality aspects read, re-exported from one place."""

load("@rules_dart//dart:providers.bzl", _DartAnalyzableInfo = "DartAnalyzableInfo", _DartInfo = "DartInfo", _DartPackageInfo = "DartPackageInfo", _DartSummaryAnalyzerInfo = "DartSummaryAnalyzerInfo")

visibility(["//dart/private/quality", "//dart/tests"])

DartAnalyzableInfo = _DartAnalyzableInfo
DartInfo = _DartInfo
DartPackageInfo = _DartPackageInfo
DartSummaryAnalyzerInfo = _DartSummaryAnalyzerInfo
