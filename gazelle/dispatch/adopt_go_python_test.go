package dispatch

import (
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestGoAndPythonTargetsWithTheirOwnNames(t *testing.T) {
	type files = map[string]string
	const (
		goLoad = `load("@rules_dx//go:defs.bzl", "go_bench", "go_binary", "go_library", "go_test")

`
		goLibrary = `go_library(
    name = "engine",
    srcs = ["a.go"],
    importpath = "example.test/demo",
)
`
		pythonLoad = `load("@rules_dx//python:defs.bzl", "python_binary", "python_library", "python_test")

`
		pythonLibraries = `python_library(
    name = "a",
    srcs = ["a.py"],
    imports = ["."],
)

python_library(
    name = "b",
    srcs = ["b.py"],
    imports = ["."],
)
`
		goTest = "package demo\n\nimport \"testing\"\n\nfunc TestIt(t *testing.T) {}\n"
	)
	for _, tc := range []struct {
		name, lang, build string
		steps             []fixture.Step
	}{
		{
			name: "a new file joins the library that has the others", lang: "go", build: goLoad + goLibrary,
			steps: []fixture.Step{
				{Write: files{"a.go": "package demo\n"}, Want: files{"engine.srcs": `["a.go"]`, "demo": ""}},
				{Write: files{"b.go": "package demo\n"}, Want: files{"engine.srcs": `["a.go","b.go"]`, "engine.importpath": `"example.test/demo"`, "demo": ""}},
				{Want: files{"engine.srcs": `["a.go","b.go"]`, "demo": ""}},
				{Remove: []string{"a.go", "b.go"}, Want: files{"engine": ""}},
			},
		},
		{
			name: "a new test embeds the library that has the files", lang: "go", build: goLoad + goLibrary,
			steps: []fixture.Step{
				{Write: files{"a.go": "package demo\n", "a_test.go": goTest}, Want: files{"demo_test.embed": `[":engine"]`, "demo_test.srcs": `["a_test.go"]`, "demo": ""}},
				{Want: files{"demo_test.embed": `[":engine"]`, "demo_test.srcs": `["a_test.go"]`, "demo": ""}},
			},
		},
		{
			name: "a test keeps its files and a new test file goes to the package's test", lang: "go",
			build: goLoad + goLibrary + "\ngo_test(\n    name = \"slow\",\n    srcs = [\"a_test.go\"],\n    embed = [\":engine\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"a.go": "package demo\n", "a_test.go": goTest}, Want: files{"slow.srcs": `["a_test.go"]`, "demo_test": ""}},
				{Write: files{"b_test.go": "package demo\n\nimport \"testing\"\n\nfunc TestB(t *testing.T) {}\n"}, Want: files{"slow.srcs": `["a_test.go"]`, "demo_test.srcs": `["b_test.go"]`}},
				{Remove: []string{"a_test.go"}, Want: files{"slow": "", "demo_test.srcs": `["b_test.go"]`}},
			},
		},
		{
			name: "two libraries keep their files", lang: "go",
			build: goLoad + goLibrary + "\ngo_library(\n    name = \"extra\",\n    srcs = [\"b.go\"],\n    importpath = \"example.test/demo/extra\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"a.go": "package demo\n", "b.go": "package demo\n"}, Want: files{"engine.srcs": `["a.go"]`, "extra.srcs": `["b.go"]`, "demo": ""}},
				{Want: files{"engine.srcs": `["a.go"]`, "extra.srcs": `["b.go"]`, "demo": ""}},
			},
		},
		{
			name: "embedded files follow the sources of a library", lang: "go", build: goLoad + goLibrary,
			steps: []fixture.Step{
				{Write: files{"a.go": "package demo\n\nimport _ \"embed\"\n\n//go:embed page.html\nvar page string\n", "page.html": "x\n"}, Want: files{"engine.embedsrcs": `["page.html"]`}},
				{Want: files{"engine.embedsrcs": `["page.html"]`}},
			},
		},
		{
			name: "a folder with two packages keeps targets that have every file", lang: "go",
			build: goLoad + goLibrary + "\ngo_binary(\n    name = \"demo\",\n    srcs = [\"main.go\"],\n    deps = [\":engine\"],\n)\n\ngo_test(\n    name = \"demo_test\",\n    srcs = [\"a_test.go\"],\n    embed = [\":engine\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"a.go": "package demo\n", "main.go": "package main\n\nimport _ \"example.test/demo\"\n\nfunc main() {}\n", "a_test.go": goTest}, Want: files{"engine.srcs": `["a.go"]`, "demo.srcs": `["main.go"]`, "demo.deps": `[":engine"]`, "demo_test.srcs": `["a_test.go"]`}},
				{Remove: []string{"a_test.go"}, Want: files{"engine.srcs": `["a.go"]`, "demo.srcs": `["main.go"]`, "demo_test": ""}},
			},
		},
		{
			name: "a folder with only tests keeps the test that has them", lang: "go",
			build: goLoad + "go_test(\n    name = \"demo_test\",\n    srcs = [\"a_test.go\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"a_test.go": goTest}, Want: files{"demo_test.srcs": `["a_test.go"]`, "demo": ""}},
			},
		},
		{
			name: "a cgo library keeps its files and its name", lang: "go",
			build: goLoad + "go_library(\n    name = \"demo\",\n    srcs = [\"a.go\"],\n    cgo = True,\n    importpath = \"example.test/demo\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"a.go": "package demo\n\nimport \"C\"\n"}, Want: files{"demo.srcs": `["a.go"]`, "demo.cgo": "True"}},
			},
		},
		{
			name: "a python binary keeps its library", lang: "python",
			build: pythonLoad + pythonLibraries + "\npython_binary(\n    name = \"serve\",\n    args = [\"--port=80\"],\n    imports = [\".\"],\n    main = \"a.py\",\n    deps = [\":a\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"a.py": "import b\n\nif __name__ == \"__main__\":\n    b.run()\n", "b.py": "def run():\n    pass\n"}, Want: files{"serve.deps": `[":a"]`, "serve.args": `["--port=80"]`, "a_bin": ""}},
				{Want: files{"serve.deps": `[":a"]`, "a_bin": ""}},
			},
		},
	} {
		t.Run(tc.lang+": "+tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()[tc.lang], tc.build, tc.steps...)
		})
	}
}

func TestDepsOfGoAndPythonTargetsWithTheirOwnNames(t *testing.T) {
	const (
		python = `load("@rules_dx//python:defs.bzl", "python_binary", "python_library")

python_library(
    name = "core",
    srcs = ["core.py"],
    imports = ["."],
    visibility = ["//visibility:public"],
)

python_library(
    name = "extra",
    srcs = ["extra.py"],
    imports = ["."],
    visibility = ["//visibility:public"],
)

python_binary(
    name = "serve",
    srcs = ["serve.py"],
    imports = ["."],
    main = "serve.py",
`
		extraDep       = "    deps = [\":extra\"],\n"
		pythonUnneeded = `python_binary "serve" in pkg/demo/BUILD.bazel lists :extra in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`
		goBuild        = `load("@rules_dx//go:defs.bzl", "go_library", "go_test")

go_library(
    name = "engine",
    srcs = ["a.go"],
    importpath = "example.test/demo",
)

go_library(
    name = "helper",
    srcs = ["b.go"],
    importpath = "example.test/helper",
)

go_test(
    name = "slow",
    srcs = ["a_test.go"],
    embed = [":engine"],
`
		goUnneeded = `go_test "slow" in pkg/demo/BUILD.bazel lists :helper in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`
	)
	packagedPython := strings.ReplaceAll(python, `imports = ["."]`, `imports = ["../.."]`)
	pythonFiles := func(serve string) map[string]string {
		return map[string]string{"core.py": "CORE = 1\n", "extra.py": "EXTRA = 1\n", "serve.py": serve}
	}
	goFiles := func(library, test string) map[string]string {
		return map[string]string{"a.go": "package demo\n" + library, "b.go": "package demo\n", "a_test.go": "package demo_test\n\nimport (\n\t\"testing\"\n" + test + ")\n\nfunc TestIt(t *testing.T) {}\n"}
	}
	for _, tc := range []struct {
		name, lang, build, deps string
		files                   map[string]string
		want, dropped           string
		notices                 []string
	}{
		{name: "missing", lang: "python", build: python, files: pythonFiles("import core\n"), want: "    deps = [\":core\"],\n", dropped: "    deps = [\":core\"],\n"},
		{
			name: "unneeded", lang: "python", build: python, files: pythonFiles("import core\n"), deps: "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n",
			want: "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n", dropped: "    deps = [\":core\"],\n", notices: []string{pythonUnneeded},
		},
		{name: "type checking", lang: "python", build: packagedPython, files: pythonFiles("from typing import TYPE_CHECKING\n\nif TYPE_CHECKING:\n    from pkg.demo import extra\n"), deps: extraDep, want: extraDep, dropped: extraDep},
		{name: "type checking, not listed", lang: "python", build: packagedPython, files: pythonFiles("from typing import TYPE_CHECKING\n\nif TYPE_CHECKING:\n    from pkg.demo import extra\n")},
		{name: "type checking beyond the top-level package", lang: "python", build: python, files: pythonFiles("import core\nfrom typing import TYPE_CHECKING\n\nif TYPE_CHECKING:\n    from .extra import X\n"), deps: extraDep, want: "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n", dropped: "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n"},
		{name: "relative import_module", lang: "python", build: packagedPython, files: pythonFiles("from importlib import import_module\n\nimport_module(\".extra\", __package__)\n"), deps: extraDep, want: extraDep, dropped: extraDep},
		{name: "missing", lang: "go", build: goBuild, files: goFiles("", "\t_ \"example.test/helper\"\n"), want: "    deps = [\":helper\"],\n", dropped: "    deps = [\":helper\"],\n"},
		{name: "unneeded", lang: "go", build: goBuild, files: goFiles("", ""), deps: "    deps = [\":helper\"],\n", want: "    deps = [\":helper\"],\n", notices: []string{goUnneeded}},
		{name: "the embedded library itself", lang: "go", build: goBuild, files: goFiles("", "\t_ \"example.test/demo\"\n")},
	} {
		for _, drop := range []bool{false, true} {
			name := tc.lang + ": " + tc.name
			if drop {
				name += ", drop"
			}
			t.Run(name, func(t *testing.T) {
				want, notices := tc.want, tc.notices
				if drop {
					t.Setenv(common.EnvDropDeps, "1")
					want, notices = tc.dropped, nil
				}
				fixture.Rerun(t, composedByName()[tc.lang], tc.build+tc.deps+")\n", fixture.Step{
					Write: tc.files, Resolved: tc.build + want + ")\n", Notices: notices,
				})
			})
		}
	}
}

func TestAPythonTargetOfAFolderWithoutAnInitFile(t *testing.T) {
	build := func(imports, deps string) string {
		return `load("@rules_dx//python:defs.bzl", "python_library")

python_library(
    name = "core",
    srcs = ["core.py"],
` + imports + `    visibility = ["//visibility:public"],
)

python_library(
    name = "server",
    srcs = ["serve.py"],
` + imports + `    visibility = ["//visibility:public"],
` + deps + ")\n"
	}
	fixture.Rerun(t, composedByName()["python"], build("", ""), fixture.Step{
		Write:    map[string]string{"../__init__.py": "", "core.py": "CORE = 1\n", "serve.py": "from .core import CORE\n"},
		Resolved: build("    imports = [\"../..\"],\n", "    deps = [\":core\"],\n"),
	})
}

func TestAWrittenDepInAnotherRepositoryProvidesTheGoImport(t *testing.T) {
	const module = `go_deps = use_extension("@gazelle//:extensions.bzl", "go_deps")
go_deps.from_file(go_mod = "//:go.mod")
use_repo(go_deps, "com_github_other_errors", cmp_dev = "com_github_google_go_cmp", errs = "com_github_pkg_errors")
`
	unresolved := func(name string) []string {
		return []string{`go: //pkg/demo: unresolved import "` + name + `"; add a go_library with that importpath, require its module directly in go.mod, or an exact # gazelle:resolve mapping; or add "# gazelle:dx_ignore_import go ` + name + `" to pkg/demo/BUILD.bazel`}
	}
	for name, tc := range map[string]struct {
		imported, dep string
		refused       []string
	}{
		"a repository of no module extension":       {imported: "example.test/helper", dep: "@elsewhere//pkg:helper"},
		"another package of that repository":        {imported: "example.test/faults", dep: "@elsewhere//pkg:helper", refused: unresolved("example.test/faults")},
		"a module that go.mod does not require":     {imported: "github.com/pkg/errors", dep: "@errs//:errors"},
		"a module with the same last path element":  {imported: "github.com/pkg/errors", dep: "@com_github_other_errors//:errors", refused: unresolved("github.com/pkg/errors")},
		"a required module under its use_repo name": {imported: "github.com/google/go-cmp/cmp", dep: "@cmp_dev//cmp"},
	} {
		t.Run(name, func(t *testing.T) {
			build := `load("@rules_dx//go:defs.bzl", "go_library")

go_library(
    name = "demo",
    srcs = ["a.go"],
    importpath = "example.test/pkg/demo",
    visibility = ["//visibility:public"],
    deps = ["` + tc.dep + `"],
)
`
			resolved := build
			if len(tc.refused) > 0 {
				resolved = ""
			}
			fixture.Rerun(t, composedByName()["go"], build, fixture.Step{
				Write: map[string]string{
					"../../MODULE.bazel": module,
					"../../go.mod":       "module example.test\n\ngo 1.22\n\nrequire github.com/google/go-cmp v0.6.0\n",
					"a.go":               "package demo\n\nimport _ \"" + tc.imported + "\"\n",
				},
				Resolved: resolved,
				Refused:  tc.refused,
			})
		})
	}
}
