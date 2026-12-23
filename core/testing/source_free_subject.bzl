"""A subject without sources or providers whose .bzl file is registered as a carrier, so the quality aspects visit it."""

visibility(["//d/tests", "//rust/tests"])

def _source_free_subject_impl(_ctx):
    return []

source_free_subject = rule(
    implementation = _source_free_subject_impl,
    doc = "Owns no sources and returns no providers, so an aspect applied to it runs its analysis and its recognizers find nothing.",
)
