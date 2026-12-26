package dispatch

import (
	"maps"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const (
	loadJulia    = "load(\"@rules_dx//julia:defs.bzl\", \"julia_binary\", \"julia_library\", \"julia_test\")\n\n"
	juliaProject = "name = \"Shop\"\nuuid = \"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa\"\n"
)

func TestJuliaTargetsWithTheirOwnNames(t *testing.T) {
	type files = map[string]string
	target := erlangTarget
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name:  "a library that holds the entry file of the package follows its files",
			build: loadJulia + target("julia_library", "shop_lib", `srcs = ["src/Shop.jl", "src/gone.jl"]`, `data = ["prices.csv"]`),
			steps: []fixture.Step{
				{Write: files{"Project.toml": juliaProject, "src/Shop.jl": "module Shop\ninclude(\"a.jl\")\nend\n", "src/a.jl": "", "test/runtests.jl": "using Shop\n"}, Want: files{"shop_lib.srcs": `["src/Shop.jl","src/a.jl"]`, "shop_lib.entry": `"src/Shop.jl"`, "shop_lib.data": `["prices.csv"]`, "Shop": "", "Shop_test": "julia_test"}},
				{Write: files{"src/b.jl": ""}, Want: files{"shop_lib.srcs": `["src/Shop.jl","src/a.jl","src/b.jl"]`, "Shop": ""}},
				{Write: files{"src/c.jl": ""}, Remove: []string{"src/b.jl"}, Want: files{"shop_lib.srcs": `["src/Shop.jl","src/a.jl","src/c.jl"]`, "Shop": ""}},
			},
		},
		{
			name:  "a library beside the package keeps its files, a new file joins the package",
			build: loadJulia + target("julia_library", "Prices", `srcs = ["src/Prices.jl", "src/gone.jl"]`),
			steps: []fixture.Step{
				{Write: files{"Project.toml": juliaProject, "src/Shop.jl": "module Shop\nend\n", "src/Prices.jl": "module Prices\nend\n"}, Want: files{"Prices.srcs": `["src/Prices.jl"]`, "Shop.srcs": `["src/Shop.jl"]`}},
				{Write: files{"src/a.jl": ""}, Want: files{"Prices.srcs": `["src/Prices.jl"]`, "Shop.srcs": `["src/Shop.jl","src/a.jl"]`}},
				{Remove: []string{"src/Prices.jl"}, Want: files{"Prices": "", "Shop.srcs": `["src/Shop.jl","src/a.jl"]`}},
			},
		},
		{
			name:  "a new file joins the target whose source includes it",
			build: loadJulia + target("julia_library", "Prices", `srcs = ["src/Prices.jl"]`),
			steps: []fixture.Step{
				{Write: files{"Project.toml": juliaProject, "src/Shop.jl": "module Shop\nend\n", "src/Prices.jl": "module Prices\ninclude(\"parts/tax.jl\")\nend\n", "src/parts/tax.jl": ""}, Want: files{"Prices.srcs": `["src/Prices.jl","src/parts/tax.jl"]`, "Shop.srcs": `["src/Shop.jl"]`}},
			},
		},
		{
			name:  "the package keeps a file it includes that another library lists too",
			build: loadJulia + target("julia_library", "Prices", `srcs = ["src/Prices.jl"]`),
			steps: []fixture.Step{
				{Write: files{"Project.toml": juliaProject, "src/Shop.jl": "module Shop\ninclude(\"Prices.jl\")\nend\n", "src/Prices.jl": "module Prices\nend\n"}, Want: files{"Prices.srcs": `["src/Prices.jl"]`, "Shop.srcs": `["src/Prices.jl","src/Shop.jl"]`}},
			},
		},
		{
			name:  "a test keeps its files, a new one joins the test that dx writes",
			build: loadJulia + target("julia_test", "unit", `srcs = ["test/a.jl", "test/gone.jl"]`, `main = "test/a.jl"`),
			steps: []fixture.Step{
				{Write: files{"Project.toml": juliaProject, "src/Shop.jl": "module Shop\nend\n", "test/a.jl": "", "test/runtests.jl": ""}, Want: files{"unit.srcs": `["test/a.jl"]`, "Shop_test.srcs": `["test/runtests.jl"]`}},
				{Write: files{"test/b.jl": ""}, Want: files{"unit.srcs": `["test/a.jl"]`, "Shop_test.srcs": `["test/b.jl","test/runtests.jl"]`}},
			},
		},
		{
			name:  "a test that holds the entry file of the tests follows its files",
			build: loadJulia + target("julia_test", "unit", `srcs = ["test/runtests.jl"]`, `main = "test/runtests.jl"`),
			steps: []fixture.Step{
				{Write: files{"Project.toml": juliaProject, "src/Shop.jl": "module Shop\nend\n", "test/a.jl": "", "test/runtests.jl": "foreach(include, readdir())\n"}, Want: files{"unit.srcs": `["test/a.jl","test/runtests.jl"]`, "Shop_test": ""}},
			},
		},
		{
			name:  "a test without main gets one when a file joins it",
			build: loadJulia + target("julia_test", "unit", `srcs = ["test/runtests.jl"]`),
			steps: []fixture.Step{
				{Write: files{"Project.toml": juliaProject, "src/Shop.jl": "module Shop\nend\n", "test/runtests.jl": ""}, Want: files{"unit.srcs": `["test/runtests.jl"]`, "unit.main": ""}},
				{Write: files{"test/a.jl": "", "test/runtests.jl": "include(\"a.jl\")\n"}, Want: files{"unit.srcs": `["test/a.jl","test/runtests.jl"]`, "unit.main": `"test/runtests.jl"`, "Shop_test": ""}},
			},
		},
		{
			name:  "a test named after its file needs no main when a file joins it",
			build: loadJulia + target("julia_test", "unit", `srcs = ["unit.jl"]`),
			steps: []fixture.Step{
				{Write: files{"a.jl": "", "unit.jl": "include(\"a.jl\")\n"}, Want: files{"unit.srcs": `["a.jl","unit.jl"]`, "unit.main": ""}},
			},
		},
		{
			name:  "a binary gets a file that its program starts to include",
			build: loadJulia + target("julia_binary", "server", `srcs = ["serve.jl"]`, `main = "serve.jl"`),
			steps: []fixture.Step{
				{Write: files{"serve.jl": "(@main)(args) = 0\n"}, Want: files{"server.srcs": `["serve.jl"]`}},
				{Write: files{"serve.jl": "include(\"rows.jl\")\n(@main)(args) = 0\n", "rows.jl": ""}, Want: files{"server.srcs": `["rows.jl","serve.jl"]`, "serve_bin": ""}},
			},
		},
		{
			name:  "targets of a folder without a package follow deleted files",
			build: loadJulia + target("julia_library", "Prices", `srcs = ["Prices.jl", "gone.jl"]`),
			steps: []fixture.Step{
				{Write: files{"Prices.jl": "module Prices\nend\n"}, Want: files{"Prices.srcs": `["Prices.jl"]`}},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["julia"], tc.build, tc.steps...)
		})
	}
}

func TestDepsOfJuliaTargetsWithTheirOwnNames(t *testing.T) {
	const (
		one = "    deps = [\":core_lib\"],\n"
		two = "    deps = [\n        \":Extra\",\n        \":core_lib\",\n    ],\n"
	)
	library := func(name, src, attrs string) string {
		return "julia_library(\n    name = \"" + name + "\",\n    srcs = [\"" + src + "\"],\n" + attrs
	}
	public := "    visibility = [\"//visibility:public\"],\n"
	build := loadJulia + library("core_lib", "Core1.jl", "    entry = \"Core1.jl\",\n"+public) + ")\n\n" + library("Extra", "Extra.jl", public) + ")\n\n"
	ui := build + library("Ui", "Ui.jl", "")
	extension := build + library("Ui", "ext/UiCoreExt.jl", "")
	unit := build + "julia_test(\n    name = \"unit\",\n    size = \"small\",\n    srcs = [\"check.jl\"],\n"
	unnamed := build + "julia_test(\n    name = \"check\",\n    size = \"small\",\n"
	tool := build + "julia_binary(\n    name = \"tool\",\n    srcs = [\"run.jl\"],\n"
	base := map[string]string{"Core1.jl": "module Core1\nend\n", "Extra.jl": "module Extra\nend\n"}
	for _, tc := range []struct {
		name, build, kind, target, file, source string
		mentioned, computed                     bool
	}{
		{name: "using", source: "using Core1\n"},
		{name: "import of names", source: "import Core1: price, tax\n"},
		{name: "using of a list", source: "using Test, Core1\n"},
		{name: "test", build: unit, kind: "julia_test", target: "unit", file: "check.jl", source: "using Test, Core1\n"},
		{name: "test without srcs", build: unnamed, kind: "julia_test", target: "check", file: "check.jl", source: "using Core1\n"},
		{name: "binary", build: tool, kind: "julia_binary", target: "tool", file: "run.jl", source: "using Core1\n(@main)(args) = 0\n"},
		{name: "extension", build: extension, kind: "julia_library", target: "Ui", file: "ext/UiCoreExt.jl", source: "using Core1\n", mentioned: true},
		{name: "name in a string", source: "load() = Base.find_package(\"Core1\")\n", mentioned: true},
		{name: "required name", source: "load(name) = Base.require(Main, name)\n", computed: true},
		{name: "built import", source: "load(name) = @eval using $name\n", computed: true},
		{name: "parsed code", source: "load(name) = eval(Meta.parse(\"using $name\"))\n", computed: true},
		{name: "included text", source: "load(text) = include_string(Main, text)\n", computed: true},
		{name: "computed include", source: "load(name) = include(name * \".jl\")\n", computed: true},
		{name: "include as a function", source: "foreach(include, readdir())\n", computed: true},
		{name: "include of a file of another target", source: "include(\"Extra.jl\")\n", computed: true},
	} {
		if tc.kind == "" {
			tc.build, tc.kind, tc.target, tc.file = ui, "julia_library", "Ui", "Ui.jl"
		}
		files := maps.Clone(base)
		files[tc.file] = tc.source
		notice := []string{tc.kind + ` "` + tc.target + `" in pkg/demo/BUILD.bazel lists :Extra in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`}
		for _, step := range []struct {
			name, deps, want string
			drop             bool
			notices          []string
		}{
			{name: "missing", want: one},
			{name: "unneeded", deps: two, want: two, notices: notice},
			{name: "unneeded, drop", deps: two, want: one, drop: true},
		} {
			if step.deps == "" && (tc.mentioned || tc.computed) {
				continue
			}
			if tc.computed {
				step.want, step.notices = step.deps, nil
			}
			t.Run(tc.name+": "+step.name, func(t *testing.T) {
				if step.drop {
					t.Setenv(common.EnvDropDeps, "1")
				}
				fixture.Rerun(t, composedByName()["julia"], tc.build+step.deps+")\n", fixture.Step{
					Write: files, Resolved: tc.build + step.want + ")\n", Notices: step.notices,
				})
			})
		}
	}
}
