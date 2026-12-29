package dispatch

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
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
			name: "a binary embeds the library of its sources", lang: "go",
			build: target("go_library", "demo_lib", srcs("main.go")) + target("go_binary", "demo", "    embed = [\":demo_lib\"],\n"),
			steps: []fixture.Step{
				{Write: files{"main.go": gomain}, Want: files{"demo": "go_binary", "demo.srcs": "", "demo_lib.srcs": `["main.go"]`}},
				{Write: files{"extra.go": "package main\n\nfunc h() {}\n"}, Want: files{"demo.srcs": `["extra.go"]`, "demo.embed": `[":demo_lib"]`, "demo_lib.srcs": `["main.go"]`}},
				{Want: files{"demo.srcs": `["extra.go"]`, "demo.embed": `[":demo_lib"]`, "demo_lib.srcs": `["main.go"]`}},
			},
		},
		{
			name: "a binary of another name embeds the library through another", lang: "go",
			build: target("go_library", "base", srcs("main.go")) + target("go_library", "tool_lib", "    embed = [\":base\"],\n") + target("go_binary", "tool", "    embed = [\"//pkg/demo:tool_lib\"],\n"),
			steps: []fixture.Step{
				{Write: files{"main.go": gomain}, Want: files{"tool": "go_binary", "tool.srcs": "", "demo": ""}},
				{Want: files{"tool": "go_binary", "tool.srcs": "", "demo": ""}},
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

func TestRunsAgainWithTargetsWhoseFilesDxCannotRead(t *testing.T) {
	type files = map[string]string
	const (
		load  = "load(\"@other//:defs.bzl\", \"find\")\n\n"
		rebar = "{application, demo, [{vsn, \"1.0\"}, {modules, []}, {applications, [kernel, stdlib]}]}.\n"
	)
	for _, tc := range []struct {
		name, lang, kind, attr, more string
		write, want                  files
	}{
		{name: "a binary", lang: "go", kind: "go_binary", attr: "srcs", write: files{"main.go": "package main\n\nfunc main() {}\n"}, want: files{"demo": ""}},
		{name: "what a binary embeds", lang: "go", kind: "go_binary", attr: "embed", write: files{"main.go": "package main\n\nfunc main() {}\n"}, want: files{"demo": ""}},
		{name: "the library a binary embeds", lang: "go", kind: "go_library", attr: "srcs", more: "\ngo_binary(\n    name = \"tool\",\n    embed = [\":own\"],\n)\n", write: files{"main.go": "package main\n\nfunc main() {}\n"}, want: files{"demo": "", "tool.srcs": ""}},
		{name: "a library", lang: "perl", kind: "perl_library", attr: "srcs", write: files{"lib/Demo.pm": "package Demo;\n1;\n"}, want: files{"demo": ""}},
		{name: "a library", lang: "lua", kind: "lua_library", attr: "srcs", write: files{"a.lua": "return {}\n"}, want: files{"demo": ""}},
		{name: "a library", lang: "php", kind: "php_library", attr: "srcs", write: files{"A.php": "<?php\nclass A {}\n"}, want: files{"demo": ""}},
		{name: "a library", lang: "dart", kind: "dart_library", attr: "srcs", write: files{"pubspec.yaml": "name: demo\nenvironment:\n  sdk: ^3.0.0\n", "lib/a.dart": "int a() => 1;\n"}, want: files{"demo": ""}},
		{name: "a library", lang: "powershell", kind: "powershell_library", attr: "srcs", write: files{"A.psm1": "function A { 1 }\n"}, want: files{"demo": ""}},
		{name: "a library", lang: "python", kind: "python_library", attr: "srcs", write: files{"a.py": "A = 1\n"}, want: files{"a": ""}},
		{name: "a library", lang: "typescript", kind: "typescript_library", attr: "srcs", write: files{"tsconfig.json": "{}\n", "a.ts": "export const a = 1;\n"}, want: files{"a": ""}},
		{name: "a test", lang: "perl", kind: "perl_test", attr: "srcs", write: files{"t/a.t": "use Test::More;\nok(1);\ndone_testing;\n"}, want: files{"a_test": ""}},
		{name: "a test", lang: "lua", kind: "lua_test", attr: "srcs", write: files{"a_test.lua": "assert(true)\n"}, want: files{"a_test": ""}},
		{name: "a test", lang: "php", kind: "php_test", attr: "srcs", write: files{"tests/ATest.php": "<?php\nclass ATest extends PHPUnit\\Framework\\TestCase {}\n"}, want: files{"a_test": ""}},
		{name: "a test", lang: "powershell", kind: "powershell_test", attr: "srcs", write: files{"A.Tests.ps1": "Describe 'A' { It 'works' { 1 | Should -Be 1 } }\n"}, want: files{"a_test": ""}},
		{name: "a library", lang: "javascript", kind: "javascript_library", attr: "srcs", write: files{"a.js": "export const a = 1;\n"}, want: files{"a": ""}},
		{name: "a test", lang: "javascript", kind: "javascript_test", attr: "srcs", write: files{"../../package.json": "{\"devDependencies\": {\"jest-cli\": \"1.0.0\", \"jest-junit\": \"1.0.0\"}}\n", "a.test.js": "test('a', () => {});\n"}, want: files{"a_test": ""}},
		{name: "a module", lang: "ocaml", kind: "ocaml_module", attr: "src", write: files{"a.ml": "let x = 1\n"}, want: files{"a": ""}},
		{name: "an application", lang: "erlang", kind: "erlang_app", attr: "srcs", write: files{"src/demo.app.src": rebar, "src/a.erl": "-module(a).\n"}, want: files{"demo": ""}},
		{name: "a test", lang: "erlang", kind: "erlang_test", attr: "srcs", write: files{"src/demo.app.src": rebar, "src/a.erl": "-module(a).\n", "test/a_tests.erl": "-module(a_tests).\n"}, want: files{"demo": "erlang_app", "demo_test": ""}},
		{name: "an application", lang: "elixir", kind: "elixir_app", attr: "srcs", write: files{"mix.exs": "defmodule Demo.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :demo, version: \"1.0.0\"]\n  end\nend\n", "lib/a.ex": "defmodule A do\nend\n"}, want: files{"demo": ""}},
	} {
		t.Run(tc.lang+" "+tc.name, func(t *testing.T) {
			unchecked := []common.UncheckedFile{{Path: "pkg/demo/BUILD.bazel", Reason: "unreadable_target", Rule: tc.kind + ` "own"`}}
			tc.want["own"], tc.want["own."+tc.attr] = tc.kind, "find()"
			fixture.Rerun(t, composedByName()[tc.lang], load+tc.kind+"(\n    name = \"own\",\n    "+tc.attr+" = find(),\n)\n"+tc.more,
				fixture.Step{Write: tc.write, Want: tc.want, Unchecked: unchecked},
				fixture.Step{Want: tc.want, Unchecked: unchecked})
		})
	}
}

func TestRunsAgainWithTargetsNamedByTheirFullLabel(t *testing.T) {
	type files = map[string]string
	const (
		rebar = "{application, demo, [{vsn, \"1.0\"}, {modules, []}, {applications, [kernel, stdlib]}]}.\n"
		apps  = "erlang_app(\n    name = \"fast\",\n    srcs = [\"src/a.erl\"],\n    app_name = \"demo\",\n)\n\nerlang_app(\n    name = \"slow\",\n    srcs = [\"src/a.erl\"],\n    app_name = \"demo\",\n)\n\n"
	)
	for _, tc := range []struct {
		name, lang, build string
		steps             []fixture.Step
	}{
		{
			name: "the app of a test", lang: "erlang",
			build: apps + "erlang_test(\n    name = \"demo_test\",\n    srcs = [\"test/a_tests.erl\"],\n    app = \"//pkg/demo:slow\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"src/demo.app.src": rebar, "src/a.erl": "-module(a).\n", "test/a_tests.erl": "-module(a_tests).\n"}, Want: files{"fast": "erlang_app", "slow": "erlang_app", "demo_test": "erlang_test"}},
				{Write: files{"test/b_tests.erl": "-module(b_tests).\n"}, Want: files{"demo_test.srcs": `["test/a_tests.erl","test/b_tests.erl"]`}},
			},
		},
		{
			name: "the NIF of an app", lang: "erlang",
			build: "erlang_app(\n    name = \"demo\",\n    srcs = [\"src/a.erl\"],\n    nifs = [\"//pkg/demo:demo_nif\"],\n)\n\nerlang_nif(\n    name = \"demo_nif\",\n    srcs = [\"c_src/demo.c\"],\n    hdrs = [\"c_src/demo.h\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"src/demo.app.src": rebar, "src/a.erl": "-module(a).\n", "c_src/demo.h": ""}, Want: files{"demo": "erlang_app", "demo_nif": ""}},
			},
		},
		{
			name: "a declaration of a library", lang: "typescript",
			build: "typescript_library(\n    name = \"tool\",\n    srcs = [\"tool.ts\"],\n    declaration_srcs = [\"//pkg/demo:types.d.ts\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"tsconfig.json": "{}\n", "tool.ts": "export const a = 1;\n", "types.d.ts": "export type A = string;\n"}, Want: files{"tool": "typescript_library", "types": ""}},
			},
		},
		{
			name: "the main of a test", lang: "lua",
			build: "lua_test(\n    name = \"own\",\n    srcs = [\"a_test.lua\"],\n    main = \"//pkg/demo:a_test.lua\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"a_test.lua": "assert(true)\n"}, Want: files{"own": "lua_test", "a_test": ""}},
			},
		},
	} {
		t.Run(tc.lang+" "+tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()[tc.lang], tc.build, tc.steps...)
		})
	}
}
