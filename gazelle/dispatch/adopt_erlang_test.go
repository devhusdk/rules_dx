package dispatch

import (
	"maps"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const (
	loadErlang = "load(\"@rules_dx//erlang:defs.bzl\", \"erlang_app\", \"erlang_binary\", \"erlang_escript_archive\", \"erlang_nif\", \"erlang_test\")\n\n"
	shopServer = "{application, shop, [{vsn, \"1.0\"}, {mod, {shop, []}}]}.\n"
	shopApp    = "{application, shop, [{vsn, \"1.0\"}, {modules, []}, {applications, [kernel, stdlib]}]}.\n"
)

func erlangTarget(kind, name string, attrs ...string) string {
	return kind + "(\n    name = \"" + name + "\",\n    " + strings.Join(attrs, ",\n    ") + ",\n)\n\n"
}

func TestErlangTargetsWithTheirOwnNames(t *testing.T) {
	type files = map[string]string
	module := func(name string) string { return "-module(" + name + ").\n" }
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name:  "an application keeps its modules, a new one joins the conventional application, a deleted one leaves",
			build: loadErlang + erlangTarget("erlang_app", "one", `srcs = ["src/a.erl", "src/b.erl"]`, `hdrs = ["include/a.hrl"]`) + erlangTarget("erlang_app", "two", `srcs = ["src/c.erl"]`),
			steps: []fixture.Step{
				{Write: files{"src/shop.app.src": shopApp, "src/a.erl": module("a"), "src/b.erl": module("b"), "src/c.erl": module("c"), "include/a.hrl": ""}, Want: files{"one.srcs": `["src/a.erl","src/b.erl"]`, "two.srcs": `["src/c.erl"]`, "shop": ""}},
				{Write: files{"src/d.erl": module("d"), "include/d.hrl": ""}, Want: files{"one.srcs": `["src/a.erl","src/b.erl"]`, "one.hdrs": `["include/a.hrl"]`, "two.srcs": `["src/c.erl"]`, "shop.srcs": `["src/d.erl"]`, "shop.hdrs": `["include/d.hrl"]`}},
				{Remove: []string{"src/b.erl"}, Want: files{"one.srcs": `["src/a.erl"]`, "two.srcs": `["src/c.erl"]`, "shop.srcs": `["src/d.erl"]`}},
			},
		},
		{
			name: "rebar.config gives an escript, which leaves with its application",
			steps: []fixture.Step{
				{
					Write: files{"rebar.config": "{escript_main_app, shop}.\n", "src/shop.app.src": shopApp, "src/shop.erl": module("shop")},
					Want:  files{"shop": "erlang_escript_archive", "shop.app": `":shop_app"`, "shop.headers": "", "shop_app": "erlang_app", "shop_app.app_name": `"shop"`},
				},
				{Write: files{"src/cart.erl": module("cart")}, Want: files{"shop.app": `":shop_app"`, "shop_app.srcs": `["src/cart.erl","src/shop.erl"]`, "shop_escript": ""}},
				{Write: files{"rebar.config": "{escript_main_app, shop}.\n{escript_emu_args, \"%%! +S 1\\n\"}.\n"}, Want: files{"shop.headers": `["shebang","{emu_args,\"+S1-escriptmainshop\"}"]`}},
				{Remove: []string{"src/shop.erl", "src/cart.erl"}, Want: files{"shop": "", "shop_app": ""}},
			},
		},
		{
			name: "an application with a start module gets a server, which leaves with it",
			steps: []fixture.Step{
				{Write: files{"src/shop.app.src": shopServer, "src/shop.erl": module("shop")}, Want: files{"shop": "erlang_app", "server": "erlang_binary", "server.app": `":shop"`, "server.sys_config": ""}},
				{Write: files{"rebar.config": "{shell, [{apps, [shop]}, {config, \"config/sys.config\"}]}.\n"}, Want: files{"server.sys_config": ""}},
				{Write: files{"config/sys.config": "[].\n"}, Want: files{"server.sys_config": `"config/sys.config"`}},
				{Remove: []string{"config/sys.config"}, Want: files{"server": "erlang_binary", "server.sys_config": ""}},
				{Remove: []string{"src/shop.erl"}, Want: files{"shop": "", "server": ""}},
			},
		},
		{
			name:  "a server that someone wrote keeps its configuration",
			build: loadErlang + erlangTarget("erlang_app", "shop", `srcs = ["src/shop.erl"]`) + erlangTarget("erlang_binary", "server", `app = ":shop"`, `sys_config = "config/prod.config"`),
			steps: []fixture.Step{{
				Write: files{"src/shop.app.src": shopServer, "src/shop.erl": module("shop"), "rebar.config": "{shell, [{config, \"config/sys.config\"}]}.\n", "config/sys.config": "[].\n", "config/prod.config": "[].\n"},
				Want:  files{"server.sys_config": `"config/prod.config"`, "shop_server": ""},
			}},
		},
		{
			name:  "a program that someone wrote for the application stays the only one",
			build: loadErlang + erlangTarget("erlang_app", "shop", `srcs = ["src/shop.erl"]`) + erlangTarget("erlang_binary", "till", `app = ":shop"`),
			steps: []fixture.Step{{
				Write: files{"src/shop.app.src": shopServer, "src/shop.erl": module("shop")},
				Want:  files{"till.app": `":shop"`, "server": "", "shop_server": ""},
			}},
		},
		{
			name: "an application with an escript gets no server",
			steps: []fixture.Step{{
				Write: files{"rebar.config": "{escript_name, till}.\n", "src/shop.app.src": shopServer, "src/shop.erl": module("shop")},
				Want:  files{"till": "erlang_escript_archive", "server": ""},
			}},
		},
		{
			name:  "an application that has the name keeps it",
			build: loadErlang + erlangTarget("erlang_app", "shop", `srcs = ["src/shop.erl"]`),
			steps: []fixture.Step{{
				Write: files{"rebar.config": "{escript_name, shop}.\n", "src/shop.app.src": shopApp, "src/shop.erl": module("shop")},
				Want:  files{"shop": "erlang_app", "shop_escript.app": `":shop"`, "shop_escript.headers": `["shebang","{emu_args,\"-escriptmainshop\"}"]`},
			}},
		},
		{
			name:  "an escript that someone wrote for the application stays the only one",
			build: loadErlang + erlangTarget("erlang_app", "shop", `srcs = ["src/shop.erl"]`) + erlangTarget("erlang_escript_archive", "till", `app = ":shop"`, `headers = ["shebang"]`),
			steps: []fixture.Step{{
				Write: files{"rebar.config": "{escript_main_app, shop}.\n", "src/shop.app.src": shopApp, "src/shop.erl": module("shop")},
				Want:  files{"shop": "erlang_app", "till.headers": `["shebang"]`, "shop_escript": ""},
			}},
		},
		{
			name: "an application with a NIF gets no escript",
			steps: []fixture.Step{{
				Write: files{"rebar.config": "{escript_name, till}.\n", "src/shop.app.src": shopApp, "src/shop.erl": module("shop"), "c_src/shop.c": ""},
				Want:  files{"shop": "erlang_app", "shop_nif": "erlang_nif", "till": ""},
			}},
		},
		{
			name:  "a test keeps its modules, a new one joins the conventional test",
			build: loadErlang + erlangTarget("erlang_app", "shop", `srcs = ["src/a.erl"]`) + erlangTarget("erlang_test", "unit", `srcs = ["test/a_tests.erl", "test/gone_tests.erl"]`, `app = ":shop"`),
			steps: []fixture.Step{
				{Write: files{"src/shop.app.src": shopApp, "src/a.erl": module("a"), "test/a_tests.erl": module("a_tests")}, Want: files{"unit.srcs": `["test/a_tests.erl"]`, "shop_test": ""}},
				{Write: files{"test/b_tests.erl": module("b_tests")}, Want: files{"unit.srcs": `["test/a_tests.erl"]`, "shop_test.srcs": `["test/b_tests.erl"]`}},
			},
		},
		{
			name:  "two NIFs keep their files",
			build: loadErlang + erlangTarget("erlang_nif", "fast", `srcs = ["c_src/fast.c"]`) + erlangTarget("erlang_nif", "slow", `srcs = ["c_src/slow.c"]`) + erlangTarget("erlang_app", "shop", `srcs = ["src/a.erl"]`, `nifs = [":fast", ":slow"]`),
			steps: []fixture.Step{
				{Write: files{"src/shop.app.src": shopApp, "src/a.erl": module("a"), "c_src/fast.c": "", "c_src/slow.c": ""}, Want: files{"fast.srcs": `["c_src/fast.c"]`, "slow.srcs": `["c_src/slow.c"]`, "shop.nifs": `[":fast",":slow"]`, "shop_nif": ""}},
				{Write: files{"c_src/new.c": ""}, Want: files{"fast.srcs": `["c_src/fast.c"]`, "slow.srcs": `["c_src/slow.c"]`, "shop_nif.srcs": `["c_src/new.c"]`, "shop.nifs": `[":fast",":slow",":shop_nif"]`}},
			},
		},
		{
			name:  "an application without an .app.src loses a deleted module",
			build: loadErlang + erlangTarget("erlang_app", "ui", `srcs = ["src/a.erl", "src/b.erl"]`),
			steps: []fixture.Step{
				{Write: files{"src/a.erl": module("a"), "src/b.erl": module("b")}, Want: files{"ui.srcs": `["src/a.erl","src/b.erl"]`}},
				{Remove: []string{"src/b.erl"}, Want: files{"ui.srcs": `["src/a.erl"]`}},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["erlang"], tc.build, tc.steps...)
		})
	}
}

func TestDepsOfErlangTargetsWithTheirOwnNames(t *testing.T) {
	const (
		one = "    deps = [\":core\"],\n"
		two = "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n"
	)
	app := func(name, attrs string) string {
		return "erlang_app(\n    name = \"" + name + "\",\n    srcs = [\"src/" + name + ".erl\"],\n" + attrs
	}
	public := "    visibility = [\"//visibility:public\"],\n"
	build := loadErlang + app("core", public) + ")\n\n" + app("extra", public) + ")\n\n"
	ui := build + app("ui", "")
	unit := build + app("ui", "") + ")\n\nerlang_test(\n    name = \"unit\",\n    size = \"small\",\n    srcs = [\"test/ui_tests.erl\"],\n    app = \":ui\",\n"
	base := map[string]string{"src/shop.app.src": shopApp, "src/core.erl": "-module(core).\n", "src/extra.erl": "-module(extra).\n", "src/ui.erl": "-module(ui).\n"}
	for _, tc := range []struct {
		name, build, kind, target, file, source string
		mentioned, computed                     bool
	}{
		{name: "call", build: ui, source: "run() -> core:run().\n"},
		{name: "behaviour", build: ui, source: "-behaviour(core).\n"},
		{name: "include_lib", build: ui, source: "-include_lib(\"core/include/core.hrl\").\n"},
		{name: "callback module", build: ui, source: "start() -> gen_server:start_link(core, [], []).\n", mentioned: true},
		{name: "started application", build: ui, source: "start() -> application:ensure_all_started(core).\n", mentioned: true},
		{name: "module in a variable", build: ui, source: "run(Name) -> Name:run().\n", computed: true},
		{name: "apply", build: ui, source: "run(Name) -> apply(Name, run, []).\n", computed: true},
		{name: "built atom", build: ui, source: "name(Text) -> list_to_atom(Text).\n", computed: true},
		{name: "macro of a header", build: ui, source: "run() -> ?BACKEND:run().\n", computed: true},
		{name: "header of another target", build: ui, source: "-include(\"types.hrl\").\n", computed: true},
		{name: "include_lib of a test", build: unit, kind: "erlang_test", target: "unit", file: "test/ui_tests.erl", source: "-include_lib(\"core/include/core.hrl\").\n"},
		{name: "call of a test", build: unit, kind: "erlang_test", target: "unit", file: "test/ui_tests.erl", source: "run_test() -> core:run().\n", mentioned: true},
	} {
		if tc.kind == "" {
			tc.kind, tc.target, tc.file = "erlang_app", "ui", "src/ui.erl"
		}
		files := maps.Clone(base)
		files[tc.file] = "-module(" + strings.TrimSuffix(tc.file[strings.Index(tc.file, "/")+1:], ".erl") + ").\n" + tc.source
		notice := []string{tc.kind + ` "` + tc.target + `" in pkg/demo/BUILD.bazel lists :extra in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`}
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
				fixture.Rerun(t, composedByName()["erlang"], tc.build+step.deps+")\n", fixture.Step{
					Write: files, Resolved: tc.build + step.want + ")\n", Notices: step.notices,
				})
			})
		}
	}
}

func TestDepsOfAnErlangAppWithTheDefaultSources(t *testing.T) {
	named := func(name string) string { return "erlang_app(\n    name = \"" + name + "\",\n" }
	for _, tc := range []struct{ name, core, ui, coreFile, uiFile string }{
		{"the app imports", "    srcs = [\"other/core.erl\"],\n", "", "other/core.erl", "src/ui.erl"},
		{"the app is imported", "", "    srcs = [\"other/ui.erl\"],\n", "src/core.erl", "other/ui.erl"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := loadErlang + named("core") + tc.core + ")\n\n" + named("ui") + tc.ui
			fixture.Rerun(t, composedByName()["erlang"], build+")\n", fixture.Step{
				Write:    map[string]string{tc.coreFile: "-module(core).\n", tc.uiFile: "-module(ui).\nrun() -> core:run().\n"},
				Resolved: build + "    deps = [\":core\"],\n)\n",
			})
		})
	}
}
