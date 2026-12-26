"""The ansible_library rule."""

load("//core/quality:sources.bzl", "SCHEMAS_ATTRS", "quality_sources_info")
load(":layout.bzl", "ANSIBLE", "YAML", "ansible_layout_class")

visibility("private")

def _ansible_library_impl(ctx):
    forced = {f.short_path: True for f in ctx.files.playbooks}
    srcs = {f: True for f in ctx.files.srcs}
    for f in ctx.files.playbooks:
        if f not in srcs:
            fail("ansible_library " + str(ctx.label) + ": playbooks entry " + f.short_path + " is not in srcs")
    ansible = []
    yaml = []
    for f in ctx.files.srcs:
        if ansible_layout_class(f.short_path, f.short_path in forced) == ANSIBLE:
            ansible.append(f)
        else:
            yaml.append(f)
    return [
        DefaultInfo(files = depset(
            ctx.files.srcs,
            transitive = [dep[DefaultInfo].files for dep in ctx.attr.deps],
        )),
        quality_sources_info({ANSIBLE: ansible, YAML: yaml}, str(ctx.label)),
    ]

ansible_library = rule(
    implementation = _ansible_library_impl,
    doc = "Owns the Ansible and plain YAML files of one package for dx quality, split by Ansible layout.",
    attrs = SCHEMAS_ATTRS | {
        "srcs": attr.label_list(allow_files = [".yaml", ".yml"], doc = "YAML files of this package."),
        "playbooks": attr.label_list(allow_files = [".yaml", ".yml"], doc = "Subset of srcs forced to the ansible class."),
        "deps": attr.label_list(providers = [DefaultInfo], doc = "Libraries this package depends on."),
    },
)
