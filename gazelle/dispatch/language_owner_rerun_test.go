package dispatch

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestRunsAgainWithFilesInSeveralTargets(t *testing.T) {
	type files = map[string]string
	const (
		perl   = "package Demo;\n1;\n"
		pester = "Describe 'x' { It 'y' { 1 | Should -Be 1 } }\n"
		gomain = "package main\n\nfunc main() {}\n"
		rebar  = "{application, demo, [{vsn, \"1.0\"}, {modules, []}, {applications, [kernel, stdlib]}]}.\n"
	)
	target := func(kind, name, rest string) string {
		return kind + "(\n    name = \"" + name + "\",\n" + rest + ")\n\n"
	}
	srcs := func(name string) string { return "    srcs = [\"" + name + "\"],\n" }
	for _, tc := range []struct {
		name, lang, build string
		steps             []fixture.Step
	}{
		{
			name: "every library of a file gets its stub", lang: "python",
			build: target("python_library", "first", srcs("a.py")) + target("python_library", "second", srcs("a.py")),
			steps: []fixture.Step{
				{Write: files{"a.py": "A = 1\n", "b.py": "B = 1\n"}, Want: files{"first": "python_library", "second": "python_library", "a": "", "b": "python_library"}},
				{Write: files{"a.pyi": "A: int\n"}, Want: files{"first.srcs": `["a.py","a.pyi"]`, "second.srcs": `["a.py","a.pyi"]`, "a": ""}},
				{Want: files{"first.srcs": `["a.py","a.pyi"]`, "second.srcs": `["a.py","a.pyi"]`, "a": ""}},
			},
		},
		{
			name: "a library of several files stays whole", lang: "python",
			build: target("python_library", "both", "    srcs = [\n        \"a.py\",\n        \"b.py\",\n    ],\n"),
			steps: []fixture.Step{
				{Write: files{"a.py": "A = 1\n", "b.py": "B = 1\n"}, Want: files{"both.srcs": `["a.py","b.py"]`, "a": "", "b": ""}},
				{Write: files{"c.py": "C = 1\n"}, Want: files{"both.srcs": `["a.py","b.py"]`, "c": "python_library"}},
				{Remove: []string{"b.py"}, Want: files{"both.srcs": `["a.py"]`, "a": "", "b": ""}},
			},
		},
		{
			name: "every module of a file follows it", lang: "ocaml",
			build: target("ocaml_module", "first", "    src = \"a.ml\",\n") + target("ocaml_module", "second", "    src = \"a.ml\",\n"),
			steps: []fixture.Step{
				{Write: files{"a.ml": "let x = 1\n"}, Want: files{"first": "ocaml_module", "second": "ocaml_module", "a": ""}},
				{Write: files{"a.mli": "val x : int\n"}, Want: files{"first.sig": `"a.mli"`, "second.sig": `"a.mli"`, "a": ""}},
				{Want: files{"first.sig": `"a.mli"`, "second.sig": `"a.mli"`, "a": ""}},
			},
		},
		{
			name: "every target of an application follows its sources", lang: "erlang",
			build: target("erlang_app", "demo", srcs("src/a.erl")) + target("erlang_app", "slow", "    srcs = [\"src/a.erl\"],\n    app_name = \"demo\",\n"),
			steps: []fixture.Step{
				{Write: files{"src/demo.app.src": rebar, "src/a.erl": "-module(a).\n"}, Want: files{"demo.srcs": `["src/a.erl"]`, "slow.srcs": `["src/a.erl"]`}},
				{Write: files{"src/b.erl": "-module(b).\n"}, Want: files{"demo.srcs": `["src/a.erl","src/b.erl"]`, "slow.srcs": `["src/a.erl","src/b.erl"]`}},
			},
		},
		{
			name: "every target of an application follows its sources", lang: "elixir",
			build: target("elixir_app", "demo", srcs("lib/a.ex")) + target("elixir_app", "slow", "    srcs = [\"lib/a.ex\"],\n    app_name = \"demo\",\n"),
			steps: []fixture.Step{
				{
					Write: files{"mix.exs": "defmodule Demo.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :demo, version: \"1.0.0\"]\n  end\nend\n", "lib/a.ex": "defmodule A do\nend\n"},
					Want:  files{"demo.srcs": `["lib/a.ex"]`, "slow.srcs": `["lib/a.ex"]`},
				},
				{Write: files{"lib/b.ex": "defmodule B do\nend\n"}, Want: files{"demo.srcs": `["lib/a.ex","lib/b.ex"]`, "slow.srcs": `["lib/a.ex","lib/b.ex"]`}},
			},
		},
		{
			name: "two kept libraries hold their own file", lang: "powershell",
			build: "# keep\n" + target("powershell_library", "first", srcs("A.psm1")) + "# keep\n" + target("powershell_library", "second", srcs("B.psm1")),
			steps: []fixture.Step{
				{Write: files{"A.psm1": "function A { 1 }\n", "B.psm1": "function B { 1 }\n"}, Want: files{"first.srcs": `["A.psm1"]`, "second.srcs": `["B.psm1"]`, "demo": ""}},
				{Write: files{"C.psm1": "function C { 1 }\n"}, Want: files{"first.srcs": `["A.psm1"]`, "second.srcs": `["B.psm1"]`, "demo.srcs": `["C.psm1"]`}},
			},
		},
		{
			name: "new files join the binary with the package's name", lang: "go",
			build: target("go_binary", "demo", srcs("main.go")) + target("go_binary", "other", srcs("other.go")),
			steps: []fixture.Step{
				{Write: files{"main.go": gomain, "other.go": "package main\n\nfunc g() {}\n"}, Want: files{"demo.srcs": `["main.go"]`, "other.srcs": `["other.go"]`}},
				{Write: files{"extra.go": "package main\n\nfunc h() {}\n"}, Want: files{"demo.srcs": `["extra.go","main.go"]`, "other.srcs": `["other.go"]`}},
				{Want: files{"demo.srcs": `["extra.go","main.go"]`, "other.srcs": `["other.go"]`}},
			},
		},
		{
			name: "a loop makes the tests", lang: "powershell",
			build: "[powershell_test(\n    name = f + \"_check\",\n    srcs = [f],\n) for f in glob([\"*.Tests.ps1\"])]\n",
			steps: []fixture.Step{
				{Write: files{"A.Tests.ps1": pester}, Want: files{"a_test": "", "A.Tests.ps1_check": "", "demo": ""}},
				{Write: files{"B.Tests.ps1": pester}, Want: files{"a_test": "", "b_test": "", "demo": ""}},
			},
		},
		{
			name: "a loop makes the tests", lang: "python",
			build: "[python_test(\n    name = f + \"_check\",\n    srcs = [f],\n) for f in glob([\"*_test.py\"])]\n",
			steps: []fixture.Step{
				{Write: files{"a_test.py": "import unittest\n"}, Want: files{"a_test": "", "a_test.py_check": ""}},
				{Write: files{"b_test.py": "import unittest\n"}, Want: files{"a_test": "", "b_test": ""}},
			},
		},
		{
			name: "a split keeps its files", lang: "perl",
			build: target("perl_library", "split", srcs("lib/Demo.pm")),
			steps: []fixture.Step{
				{Write: files{"lib/Demo.pm": perl}, Want: files{"split.srcs": `["lib/Demo.pm"]`, "demo": ""}},
				{Write: files{"lib/Other.pm": "package Other;\n1;\n"}, Want: files{"split.srcs": `["lib/Demo.pm"]`, "demo.srcs": `["lib/Other.pm"]`}},
				{Want: files{"split.srcs": `["lib/Demo.pm"]`, "demo.srcs": `["lib/Other.pm"]`}},
			},
		},
		{
			name: "a split keeps its files", lang: "lua",
			build: target("lua_library", "split", srcs("a.lua")),
			steps: []fixture.Step{
				{Write: files{"a.lua": "return {}\n"}, Want: files{"split.srcs": `["a.lua"]`, "demo": ""}},
				{Write: files{"b.lua": "return {}\n"}, Want: files{"split.srcs": `["a.lua"]`, "demo.srcs": `["b.lua"]`}},
				{Want: files{"split.srcs": `["a.lua"]`, "demo.srcs": `["b.lua"]`}},
			},
		},
		{
			name: "a genrule reads the file", lang: "ocaml",
			build: target("genrule", "gen", "    srcs = [\"a.ml\"],\n    outs = [\"a.txt\"],\n    cmd = \"cp $< $@\",\n"),
			steps: []fixture.Step{
				{Write: files{"a.ml": "let x = 1\n"}, Want: files{"a": "ocaml_module", "gen": "genrule"}},
				{Want: files{"a": "ocaml_module", "gen": "genrule"}},
			},
		},
		{
			name: "the package exports the file", lang: "python",
			build: "exports_files([\"a.py\"])\n",
			steps: []fixture.Step{
				{Write: files{"a.py": "A = 1\n"}, Want: files{"a.srcs": `["a.py"]`}},
				{Want: files{"a.srcs": `["a.py"]`}},
			},
		},
	} {
		t.Run(tc.lang+" "+tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()[tc.lang], tc.build, tc.steps...)
		})
	}
}
