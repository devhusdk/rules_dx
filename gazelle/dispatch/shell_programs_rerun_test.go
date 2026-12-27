package dispatch

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestShellProgramsChange(t *testing.T) {
	type files = map[string]string
	const (
		run     = "#!/usr/bin/env bash\necho 1\n"
		sources = "#!/usr/bin/env bash\n. \"$(dirname \"$0\")/run.sh\"\n"
	)
	written := func(kind, name, src, attrs string) string {
		return kind + "(\n    name = \"" + name + "\",\n    srcs = [\"" + src + "\"],\n" + attrs + ")\n"
	}
	alone := files{"run_bin": "shell_binary", "run_bin.srcs": `["run.sh"]`, "shell_files": ""}
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name: "a program leaves the library and goes with its file", build: written("shell_library", "shell_files", "run.sh", ""),
			steps: []fixture.Step{
				{Write: files{"run.sh": run}, Want: alone},
				{Remove: []string{"run.sh"}, Want: files{"run_bin": "", "shell_files": ""}},
			},
		},
		{
			name: "a script that another one starts to source moves to the library", build: "",
			steps: []fixture.Step{
				{Write: files{"run.sh": run}, Want: files{"run_bin": "shell_binary"}},
				{Write: files{"main.sh": sources}, Want: files{"run_bin": "", "shell_files.srcs": `["run.sh"]`, "main_bin.srcs": `["main.sh"]`}},
				{Write: files{"main.sh": run}, Want: files{"run_bin": "shell_binary", "shell_files": "", "main_bin": "shell_binary"}},
			},
		},
		{
			name: "a changed program stays when another script sources it", build: written("shell_binary", "run_bin", "run.sh", "    args = [\"--fast\"],\n"),
			steps: []fixture.Step{{Write: files{"run.sh": run, "main.sh": sources}, Want: files{"run_bin.args": `["--fast"]`, "run_bin.srcs": `["run.sh"]`, "shell_files": ""}}},
		},
		{
			name: "a program that another target names stays when another script sources it", build: written("shell_binary", "run_bin", "run.sh", "") + "\nalias(\n    name = \"tool\",\n    actual = \":run_bin\",\n)\n",
			steps: []fixture.Step{{Write: files{"run.sh": run, "main.sh": sources}, Want: files{"run_bin.srcs": `["run.sh"]`, "shell_files": ""}}},
		},
		{
			name: "a test stays a test when another script sources it", build: "",
			steps: []fixture.Step{
				{Write: files{"run_test.sh": run}, Want: files{"run_test": "shell_test"}},
				{Write: files{"main.sh": "#!/bin/sh\n. ./run_test.sh\n"}, Want: files{"run_test.srcs": `["run_test.sh"]`, "shell_files": ""}},
			},
		},
		{
			name: "a target under another name keeps its script", build: written("shell_binary", "server", "run.sh", "") + "\n" + written("shell_test", "check", "run_test.sh", ""),
			steps: []fixture.Step{{Write: files{"run.sh": run, "run_test.sh": run}, Want: files{"server": "shell_binary", "check": "shell_test", "run_bin": "", "run_test": "", "shell_files": ""}}},
		},
		{
			name: "a target of another script that has the name", build: written("shell_binary", "run_bin", "other.sh", ""),
			steps: []fixture.Step{{Write: files{"run.sh": run, "other.sh": run}, Want: files{"run_bin.srcs": `["other.sh"]`, "other_bin": "", "shell_files.srcs": `["run.sh"]`}}},
		},
		{
			name: "a library written by hand keeps its script", build: written("shell_library", "helpers", "run.sh", ""),
			steps: []fixture.Step{{Write: files{"run.sh": run}, Want: files{"helpers.srcs": `["run.sh"]`, "run_bin": "", "shell_files": ""}}},
		},
		{
			name: "a program that loses its first line stays", build: "",
			steps: []fixture.Step{
				{Write: files{"run.sh": run}, Want: alone},
				{Write: files{"run.sh": "echo 1\n"}, Want: alone},
			},
		},
		{
			name: "a script of a new package leaves the target of the package above", build: "",
			steps: []fixture.Step{
				{Write: files{"sub/run.sh": run}, Want: files{"sub_run_bin.srcs": `["sub/run.sh"]`}},
				{Write: files{"sub/BUILD.bazel": ""}, Want: files{"sub_run_bin": "", "shell_files": ""}},
			},
		},
		{
			name: "deps that are marked stay", build: written("shell_binary", "run_bin", "run.sh", "    deps = [\"//lib:names\"],  # keep\n"),
			steps: []fixture.Step{{Write: files{"run.sh": run}, Want: files{"run_bin.deps": `["//lib:names"]`}}},
		},
		{
			name: "two scripts with one name", build: "",
			steps: []fixture.Step{{Write: files{"run": run, "run.sh": run}, Want: files{"run_bin.srcs": `["run"]`, "shell_files.srcs": `["run.sh"]`}}},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := tc.build
			if build == "" {
				build = "filegroup(name = \"keep\")\n"
			}
			fixture.Rerun(t, composedByName()["ownership"], build, tc.steps...)
		})
	}
}
