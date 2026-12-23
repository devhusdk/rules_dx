"""Analysis tests that the replayed compiles of the warnings checks are path mapped."""

load("//erlang/private/quality:elixirc.bzl", "elixirc_aspect")
load("//erlang/private/quality:erlc.bzl", "erlc_aspect")
load("//tools/testing:path_mapping.bzl", "path_mapped_actions_rule")

visibility("private")

elixirc_path_mapping_test = path_mapped_actions_rule(aspects = [elixirc_aspect])

erlc_path_mapping_test = path_mapped_actions_rule(aspects = [erlc_aspect])
