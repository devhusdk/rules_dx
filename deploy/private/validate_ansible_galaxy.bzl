"""Validators for the Ansible Galaxy deploy rule."""

load(":validate.bzl", "LOWER_ALNUM", "VERSION_CHARS", "charset_check", "charset_error", "https_url_check")

visibility("private")

def ansible_galaxy_name_error(value):
    """Returns "" or the message for a value that is not namespace.name."""
    parts = value.split(".") if type(value) == "string" else []
    if len(parts) != 2:
        return "ansible_galaxy_deploy: invalid collection name '" + str(value) + "': want namespace.name (for example 'dx.demo')"
    for part in parts:
        error = charset_error("ansible_galaxy_deploy", "collection name", part, LOWER_ALNUM + "_", "namespace.name (for example 'dx.demo')", "only [a-z0-9_] in each part")
        if error != "":
            return error
    return ""

ansible_galaxy_version_error = charset_check("ansible_galaxy_deploy", "version", VERSION_CHARS, "a non-empty version (for example '1.0.0')", "only [A-Za-z0-9._-+]")

ansible_galaxy_server_url_error = https_url_check("ansible_galaxy_deploy", "server_url", "a Galaxy URL (for example 'https://galaxy.ansible.com/')", "an https URL")
