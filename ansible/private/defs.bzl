"""Ansible source ownership for dx quality."""

load("//ansible/private/quality:checks.bzl", "ANSIBLE_CHECKS")
load("//core:wrapper.bzl", "dx_declare_checked")
load(":library.bzl", _ansible_library = "ansible_library")

visibility(["//ansible"])

def ansible_library(name, **kwargs):
    """Owns the Ansible and plain YAML files of one package for dx quality, split by Ansible layout."""
    dx_declare_checked(_ansible_library, name = name, checks = ANSIBLE_CHECKS, **kwargs)
