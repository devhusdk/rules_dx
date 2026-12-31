package dispatch

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const loadPowerShell = "load(\"@rules_dx//powershell:defs.bzl\", \"powershell_library\", \"powershell_test\")\n\n"

func TestPowerShellTargetsWithTheirOwnNames(t *testing.T) {
	type files = map[string]string
	const suite = "exit 0\n"
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name:  "a new module joins the one library, a deleted file leaves",
			build: loadPowerShell + erlangTarget("powershell_library", "ui", `srcs = ["A.psm1", "B.psm1"]`),
			steps: []fixture.Step{
				{Write: files{"A.psm1": "", "B.psm1": ""}, Want: files{"ui.srcs": `["A.psm1","B.psm1"]`, "demo": ""}},
				{Write: files{"C.psm1": ""}, Want: files{"ui.srcs": `["A.psm1","B.psm1","C.psm1"]`, "demo": ""}},
				{Write: files{"D.psm1": ""}, Remove: []string{"B.psm1"}, Want: files{"ui.srcs": `["A.psm1","C.psm1","D.psm1"]`, "demo": ""}},
				{Remove: []string{"A.psm1", "C.psm1", "D.psm1"}, Want: files{"ui": "", "demo": ""}},
			},
		},
		{
			name:  "with two libraries, a new module goes to the conventional one",
			build: loadPowerShell + erlangTarget("powershell_library", "one", `srcs = ["A.psm1"]`) + erlangTarget("powershell_library", "two", `srcs = ["B.psm1"]`),
			steps: []fixture.Step{
				{Write: files{"A.psm1": "", "B.psm1": ""}, Want: files{"one.srcs": `["A.psm1"]`, "two.srcs": `["B.psm1"]`, "demo": ""}},
				{Write: files{"B.psd1": "@{}\n", "C.psm1": ""}, Want: files{"one.srcs": `["A.psm1"]`, "two.srcs": `["B.psd1","B.psm1"]`, "demo.srcs": `["C.psm1"]`}},
			},
		},
		{
			name:  "a helper joins the library of the module that runs it",
			build: loadPowerShell + erlangTarget("powershell_library", "one", `srcs = ["A.psm1"]`) + erlangTarget("powershell_library", "two", `srcs = ["B.psm1"]`),
			steps: []fixture.Step{
				{
					Write: files{"A.psm1": "", "B.psm1": ". $PSScriptRoot/Private.ps1\n", "Private.ps1": ". $PSScriptRoot/Format.ps1\n", "Format.ps1": ""},
					Want:  files{"one.srcs": `["A.psm1"]`, "two.srcs": `["B.psm1","Format.ps1","Private.ps1"]`, "demo": ""},
				},
			},
		},
		{
			name:  "a test keeps its file, and goes with it",
			build: loadPowerShell + erlangTarget("powershell_test", "suite", `srcs = ["A.Tests.ps1"]`),
			steps: []fixture.Step{
				{Write: files{"A.Tests.ps1": suite}, Want: files{"suite.srcs": `["A.Tests.ps1"]`, "a_test": ""}},
				{Write: files{"B.Tests.ps1": suite}, Want: files{"suite.srcs": `["A.Tests.ps1"]`, "a_test": "", "b_test.srcs": `["B.Tests.ps1"]`}},
				{Remove: []string{"A.Tests.ps1"}, Want: files{"suite": "", "b_test.srcs": `["B.Tests.ps1"]`}},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["powershell"], tc.build, tc.steps...)
		})
	}
}

func TestPowerShellScriptThatAnotherLibraryLists(t *testing.T) {
	const (
		library = "powershell_library(\n    name = \"two\",\n    srcs = [\n        \"B.psm1\",\n        \"Shared.ps1\",\n    ],\n)\n\n"
		module  = "powershell_library(\n    name = \"one\",\n    srcs = [\"A.psm1\"],\n"
	)
	for _, tc := range []struct {
		name, deps string
		notices    []string
	}{
		{name: "without the dependency", notices: []string{`powershell_library "one" in pkg/demo/BUILD.bazel needs :two in deps: A.psm1 runs Shared.ps1, which that library lists`}},
		{name: "with the dependency", deps: "    deps = [\":two\"],\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := loadPowerShell + library + module + tc.deps + ")\n"
			fixture.Rerun(t, composedByName()["powershell"], build, fixture.Step{
				Write:    map[string]string{"A.psm1": ". $PSScriptRoot/Shared.ps1\n", "B.psm1": "", "Shared.ps1": ""},
				Resolved: build, Notices: tc.notices,
			})
		})
	}
}

func TestDepsOfPowerShellTargetsWithTheirOwnNames(t *testing.T) {
	library := func(name, src string) string {
		return "powershell_library(\n    name = \"" + name + "\",\n    srcs = [\"" + src + "\"],\n    visibility = [\"//visibility:public\"],\n"
	}
	build := loadPowerShell + library("core", "Core.psm1") + ")\n\n" + library("extra", "Extra.psm1") + ")\n\n"
	var cases []depCase
	for _, tc := range []struct {
		name, source        string
		mentioned, computed bool
	}{
		{name: "import", source: "Import-Module Core\n"},
		{name: "using", source: "using module Core\n"},
		{name: "requires", source: "#requires -Modules Core\n"},
		{name: "path", source: "Import-Module (Join-Path $PSScriptRoot 'Core.psm1')\n"},
		{name: "command that loads its module", source: "get-tax 10\n", mentioned: true},
		{name: "alias that loads its module", source: "gtax 10\n", mentioned: true},
		{name: "module name as text", source: "pwsh -Command 'Import-Module Core'\n", mentioned: true},
		{name: "computed module", source: "Import-Module $name\n", computed: true},
		{name: "computed script", source: ". $helper\n", computed: true},
		{name: "script of another target", source: "Invoke-DxPester -Path (Join-Path $PSScriptRoot 'A.Describe.ps1')\n", computed: true},
	} {
		sources := func(name string) map[string]string {
			return map[string]string{
				"Core.psm1":  "function Get-Tax { 1 }\nSet-Alias -Name gtax -Value Get-Tax\n",
				"Extra.psm1": "function Get-Extra { 1 }\n",
				name:         tc.source,
			}
		}
		cases = append(cases,
			depCase{name: "library, " + tc.name, build: build + library("ui", "Ui.psm1"), kind: "powershell_library", target: "ui", files: sources("Ui.psm1"), mentioned: tc.mentioned, computed: tc.computed},
			depCase{name: "test, " + tc.name, build: build + "powershell_test(\n    name = \"suite\",\n    srcs = [\"Ui.Tests.ps1\"],\n", kind: "powershell_test", target: "suite", files: sources("Ui.Tests.ps1"), mentioned: tc.mentioned, computed: tc.computed},
		)
	}
	for _, tc := range cases {
		checkWrittenDeps(t, pkgDemoDeps("powershell"), tc)
	}
}
