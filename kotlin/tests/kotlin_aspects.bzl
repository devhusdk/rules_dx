"""Test access to the Kotlin quality aspects and providers."""

load("@rules_kotlin//kotlin/internal:defs.bzl", _KtJvmInfo = "KtJvmInfo")
load("//kotlin/private/quality:kotlinc_check.bzl", _kotlinc_check_aspect = "kotlinc_check_aspect")

visibility(["//android/..."])

KtJvmInfo = _KtJvmInfo
kotlinc_check_aspect = _kotlinc_check_aspect
