package dispatch

import (
	"maps"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const loadAnsible = "load(\"@rules_dx//ansible:defs.bzl\", \"ansible_library\")\n\n"

func TestAnsibleTargetsWithTheirOwnNames(t *testing.T) {
	type files = map[string]string
	const (
		play     = "- hosts: all\n  tasks: []\n"
		resolved = loadAnsible + "# gazelle:resolve ansible community.general //ufw\n\n"
	)
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name:  "a library keeps its files, a new playbook joins the conventional one, a deleted file leaves",
			build: loadAnsible + erlangTarget("ansible_library", "site", `srcs = ["a.yml", "b.yml"]`),
			steps: []fixture.Step{
				{Write: files{"a.yml": play, "b.yml": play}, Want: files{"site.srcs": `["a.yml","b.yml"]`, "ansible": ""}},
				{Write: files{"c.yml": play}, Want: files{"site.srcs": `["a.yml","b.yml"]`, "ansible.srcs": `["c.yml"]`}},
				{Remove: []string{"b.yml"}, Want: files{"site.srcs": `["a.yml"]`, "ansible.srcs": `["c.yml"]`}},
				{Remove: []string{"a.yml"}, Want: files{"site": "", "ansible.srcs": `["c.yml"]`}},
			},
		},
		{
			name:  "a playbook depends on the library that lists what it imports",
			build: loadAnsible + erlangTarget("ansible_library", "site", `srcs = ["a.yml"]`) + erlangTarget("ansible_library", "db", `srcs = ["b.yml"]`),
			steps: []fixture.Step{
				{Write: files{"a.yml": "- import_playbook: b.yml\n- import_playbook: c.yml\n", "b.yml": play, "c.yml": play}, Resolved: loadAnsible + `ansible_library(
    name = "site",
    srcs = ["a.yml"],
    deps = [
        ":ansible",
        ":db",
    ],
)

ansible_library(
    name = "db",
    srcs = ["b.yml"],
)

ansible_library(
    name = "ansible",
    srcs = ["c.yml"],
    playbooks = ["c.yml"],
    visibility = ["//visibility:public"],
)
`},
			},
		},
		{
			name:  "a file that the playbook of a library includes joins the conventional one",
			build: resolved + erlangTarget("ansible_library", "site", `srcs = ["site.yml"]`),
			steps: []fixture.Step{
				{Write: files{"site.yml": play}, Want: files{"site.srcs": `["site.yml"]`, "ansible": ""}},
				{
					Write: files{
						"site.yml":  "- hosts: all\n  tasks:\n    - import_tasks: setup.yml\n",
						"setup.yml": "- include_tasks: more.yml\n",
						"more.yml":  "- community.general.ufw:\n",
					},
					Resolved: resolved + `ansible_library(
    name = "site",
    srcs = ["site.yml"],
    deps = [
        ":ansible",
        "//ufw",
    ],
)

ansible_library(
    name = "ansible",
    srcs = [
        "more.yml",
        "setup.yml",
    ],
    visibility = ["//visibility:public"],
    deps = ["//ufw"],
)
`,
				},
				{Remove: []string{"more.yml"}, Write: files{"setup.yml": "- ansible.builtin.ping:\n"}, Want: files{"site.srcs": `["site.yml"]`, "ansible.srcs": `["setup.yml"]`}},
				{Remove: []string{"setup.yml"}, Write: files{"site.yml": play}, Want: files{"site.srcs": `["site.yml"]`, "ansible": ""}},
			},
		},
		{
			name:  "a role split over two libraries",
			build: loadAnsible + erlangTarget("ansible_library", "steps", `srcs = ["tasks/main.yml"]`) + erlangTarget("ansible_library", "settings", `srcs = ["defaults/main.yml"]`),
			steps: []fixture.Step{
				{Write: files{"tasks/main.yml": "- ansible.builtin.ping:\n", "defaults/main.yml": "port: 1\n"}, Resolved: loadAnsible + `ansible_library(
    name = "steps",
    srcs = ["tasks/main.yml"],
    deps = [":settings"],
)

ansible_library(
    name = "settings",
    srcs = ["defaults/main.yml"],
)
`},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["ansible"], tc.build, tc.steps...)
		})
	}
}

func TestDepsOfAnsibleTargetsWithTheirOwnNames(t *testing.T) {
	const (
		one = "    deps = [\":core\"],\n"
		two = "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n"
	)
	library := func(name, src string) string {
		return "ansible_library(\n    name = \"" + name + "\",\n    srcs = [\"" + src + "\"],\n"
	}
	build := loadAnsible + library("core", "core.yml") + ")\n\n" + library("extra", "extra.yml") + ")\n\n" + library("ui", "site.yml")
	base := map[string]string{"core.yml": "- hosts: db\n", "extra.yml": "- hosts: web\n"}
	const imports = "- import_playbook: core.yml\n"
	notice := []string{`ansible_library "ui" in pkg/demo/BUILD.bazel lists :extra in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`}
	for _, tc := range []struct {
		name, source string
		quiet        bool
	}{
		{name: "import", source: imports},
		{name: "full name of the import", source: "- ansible.builtin.import_playbook: core.yml\n"},
		{name: "name in a comment", source: imports + "# runs before extra.yml\n", quiet: true},
		{name: "templated playbook", source: imports + "- import_playbook: \"{{ stage }}.yml\"\n", quiet: true},
		{name: "templated tasks", source: imports + "- hosts: all\n  tasks:\n    - include_tasks: \"{{ stage }}\"\n", quiet: true},
		{name: "templated role", source: imports + "- hosts: all\n  roles:\n    - \"{{ stage }}\"\n", quiet: true},
		{name: "templated module", source: imports + "- hosts: all\n  tasks:\n    - action: \"{{ stage }}\"\n", quiet: true},
		{name: "missing file", source: imports + "- hosts: all\n  vars_files: [made.yml]\n", quiet: true},
	} {
		files := maps.Clone(base)
		files["site.yml"] = tc.source
		for _, step := range []struct {
			name, deps, want string
			drop             bool
			notices          []string
		}{
			{name: "missing", want: one},
			{name: "unneeded", deps: two, want: two, notices: notice},
			{name: "unneeded, drop", deps: two, want: one, drop: true},
		} {
			if tc.quiet && step.deps != "" {
				step.want, step.notices = step.deps, nil
			}
			t.Run(tc.name+": "+step.name, func(t *testing.T) {
				if step.drop {
					t.Setenv(common.EnvDropDeps, "1")
				}
				fixture.Rerun(t, composedByName()["ansible"], build+step.deps+")\n", fixture.Step{
					Write: files, Resolved: build + step.want + ")\n", Notices: step.notices,
				})
			})
		}
	}
}
