package dispatch

import (
	"maps"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const loadOCaml = "load(\"@rules_dx//ocaml:defs.bzl\", \"ocaml_binary\", \"ocaml_module\", \"ocaml_test\")\n\n"

func TestOCamlTargetsWithTheirOwnNames(t *testing.T) {
	type files = map[string]string
	target := erlangTarget
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name:  "a module follows its interface, a new file gets a module of its own",
			build: loadOCaml + target("ocaml_module", "prices", `src = "core.ml"`, `module_name = "Core"`),
			steps: []fixture.Step{
				{Write: files{"core.ml": "let tax = 1\n"}, Want: files{"prices.src": `"core.ml"`, "core": ""}},
				{Write: files{"core.mli": "val tax : int\n", "shop.ml": "let x = Core.tax\n"}, Want: files{"prices.sig": `"core.mli"`, "shop": "ocaml_module", "core": ""}},
				{Remove: []string{"core.mli"}, Want: files{"prices.sig": "", "prices.src": `"core.ml"`}},
			},
		},
		{
			name:  "a module without its file goes",
			build: loadOCaml + target("ocaml_module", "prices", `src = "core.ml"`),
			steps: []fixture.Step{
				{Write: files{"core.ml": "let tax = 1\n", "shop.ml": "let x = 1\n"}, Want: files{"prices.src": `"core.ml"`, "core": "", "shop": "ocaml_module"}},
				{Remove: []string{"core.ml"}, Want: files{"prices": "", "shop": "ocaml_module"}},
			},
		},
		{
			name:  "a test keeps its main file",
			build: loadOCaml + target("ocaml_test", "unit", `size = "small"`, `main = "core_test.ml"`),
			steps: []fixture.Step{
				{Write: files{"core_test.ml": "let () = ()\n"}, Want: files{"unit.main": `"core_test.ml"`, "core_test": ""}},
				{Write: files{"shop_test.ml": "let () = ()\n"}, Want: files{"unit.main": `"core_test.ml"`, "shop_test": "ocaml_test"}},
			},
		},
		{
			name:  "a signature you wrote stays",
			build: loadOCaml + target("ocaml_module", "prices", `src = "core.ml"`, `sig = "//api:core_sig"`),
			steps: []fixture.Step{
				{Write: files{"core.ml": "let tax = 1\n", "core.mli": "val tax : int\n"}, Want: files{"prices.sig": `"//api:core_sig"`, "core": ""}},
			},
		},
		{
			name:  "a module below the package follows its interface",
			build: loadOCaml + target("ocaml_module", "prices", `src = "sub/core.ml"`, `sig = "sub/core.mli"`),
			steps: []fixture.Step{
				{Write: files{"sub/core.ml": "let tax = 1\n", "sub/core.mli": "val tax : int\n"}, Want: files{"prices.src": `"sub/core.ml"`, "prices.sig": `"sub/core.mli"`}},
				{Remove: []string{"sub/core.mli"}, Want: files{"prices.src": `"sub/core.ml"`, "prices.sig": ""}},
				{Write: files{"sub/core.mli": "val tax : int\n"}, Want: files{"prices.src": `"sub/core.ml"`, "prices.sig": `"sub/core.mli"`}},
			},
		},
		{
			name:  "a module gets the C library its externals need",
			build: loadOCaml + "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\n\n" + target("cc_library", "fast_c", `srcs = ["fast_c.c"]`) + target("ocaml_module", "prices", `src = "core.ml"`),
			steps: []fixture.Step{
				{Write: files{"fast_c.c": "int fast_tax(int a) { return a; }\n", "core.ml": "external tax : int -> int = \"fast_tax\"\n"}, Want: files{"prices.cc_deps": `[":fast_c"]`, "core": ""}},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.RerunAt(t, composedByName()["ocaml"], "test/demo", tc.build, tc.steps...)
		})
	}
}

func TestDepsOfOCamlTargetsWithTheirOwnNames(t *testing.T) {
	const (
		one = "    deps = [\":core\"],\n"
		two = "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n"
	)
	module := func(name, src string) string {
		return "ocaml_module(\n    name = \"" + name + "\",\n    src = \"" + src + "\",\n"
	}
	public := "    visibility = [\"//visibility:public\"],\n"
	build := loadOCaml + module("core", "core.ml") + public + ")\n\n" + module("extra", "extra.ml") + public + ")\n\n"
	ui := build + module("ui", "view.ml")
	unit := build + "ocaml_test(\n    name = \"unit\",\n    size = \"small\",\n    main = \"view_test.ml\",\n"
	unnamed := build + "ocaml_test(\n    name = \"check\",\n    size = \"small\",\n"
	plugin := "# gazelle:resolve ocaml Dynlink //test/demo:extra\n\n" + ui
	preprocessed := ui + "    ppx = \"//tools:ppx\",\n"
	base := map[string]string{"core.ml": "let tax = 1\n", "extra.ml": "let fee = 1\n"}
	for _, tc := range []struct {
		name, build, kind, target, file, source string
		mentioned, computed                     bool
	}{
		{name: "path", source: "let x = Core.tax\n"},
		{name: "open", source: "open Core\nlet x = tax\n"},
		{name: "include", source: "include Core\n"},
		{name: "alias", source: "module C = Core\nlet x = C.tax\n"},
		{name: "path after an open module", source: "open Core\nlet x = Core.tax\n"},
		{name: "test", build: unit, kind: "ocaml_test", target: "unit", file: "view_test.ml", source: "let () = assert (Core.tax = 1)\n"},
		{name: "test without main", build: unnamed, kind: "ocaml_test", target: "check", file: "check.ml", source: "let () = assert (Core.tax = 1)\n"},
		{name: "name in a comment", source: "(* registers Core *)\nlet x = 1\n", mentioned: true},
		{name: "plugin", build: plugin, kind: "ocaml_module", target: "ui", file: "view.ml", source: "let load name = Dynlink.loadfile name\n", computed: true},
		{name: "preprocessor", build: preprocessed, kind: "ocaml_module", target: "ui", file: "view.ml", source: "type t = int [@@deriving show]\n", computed: true},
	} {
		if tc.kind == "" {
			tc.build, tc.kind, tc.target, tc.file = ui, "ocaml_module", "ui", "view.ml"
		}
		files := maps.Clone(base)
		files[tc.file] = tc.source
		notice := []string{tc.kind + ` "` + tc.target + `" in test/demo/BUILD.bazel lists :extra in deps, and none of its sources imports it; "dx check --apply test/demo" removes it, a "# keep" comment on the line keeps it`}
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
				fixture.RerunAt(t, composedByName()["ocaml"], "test/demo", tc.build+step.deps+")\n", fixture.Step{
					Write: files, Resolved: tc.build + step.want + ")\n", Notices: step.notices,
				})
			})
		}
	}
}
