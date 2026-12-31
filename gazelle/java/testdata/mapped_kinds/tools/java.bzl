"""Macros that wrap java_library."""

load("@rules_dx//java:defs.bzl", "java_library")

def app_java_library(**kwargs):
    java_library(**kwargs)

def wrapped_java_library(**kwargs):
    app_java_library(**kwargs)
