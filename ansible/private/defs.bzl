"""Ansible source ownership for dx quality."""

load(":library.bzl", _ansible_library = "ansible_library")

visibility(["//ansible"])

def ansible_library(name, **kwargs):
    """Owns the Ansible and plain YAML files of one package for dx quality, split by Ansible layout."""
    _ansible_library(name = name, **kwargs)
