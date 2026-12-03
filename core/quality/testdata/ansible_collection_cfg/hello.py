#!/usr/bin/python
# Copyright 2026 devhusdk
"""Hello module."""

from ansible.module_utils.basic import AnsibleModule

DOCUMENTATION = r"""
module: hello
short_description: Says hello
description: Returns a greeting.
author: dx
options: {}
"""


def main() -> None:
    """Exit with a greeting."""
    AnsibleModule(argument_spec={}).exit_json(changed=False, msg="hello")


if __name__ == "__main__":
    main()
