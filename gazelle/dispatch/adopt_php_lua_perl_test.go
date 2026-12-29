package dispatch

import (
	"maps"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const (
	loadLua  = "load(\"@rules_dx//lua:defs.bzl\", \"lua_library\", \"lua_test\")\n\n"
	loadPerl = "load(\"@rules_dx//perl:defs.bzl\", \"perl_binary\", \"perl_library\", \"perl_test\")\n\n"
	loadPHP  = "load(\"@rules_dx//php:defs.bzl\", \"php_library\", \"php_test\")\n\n"
)

func TestPHPLuaAndPerlTargetsWithTheirOwnNames(t *testing.T) {
	type files = map[string]string
	target := func(kind, name, attrs string) string {
		return kind + "(\n    name = \"" + name + "\",\n    " + attrs + ",\n)\n"
	}
	for _, tc := range []struct {
		name, lang, build string
		steps             []fixture.Step
	}{
		{
			name: "a library keeps its files, a new file joins the conventional one, a deleted file leaves", lang: "lua",
			build: loadLua + target("lua_library", "ui", `srcs = ["a.lua", "b.lua"]`),
			steps: []fixture.Step{
				{Write: files{"a.lua": "return {}\n", "b.lua": "return {}\n"}, Want: files{"ui.srcs": `["a.lua","b.lua"]`, "demo": ""}},
				{Write: files{"c.lua": "return {}\n"}, Want: files{"ui.srcs": `["a.lua","b.lua"]`, "demo.srcs": `["c.lua"]`}},
				{Remove: []string{"b.lua"}, Want: files{"ui.srcs": `["a.lua"]`, "demo.srcs": `["c.lua"]`}},
				{Remove: []string{"a.lua"}, Want: files{"ui": "", "demo.srcs": `["c.lua"]`}},
			},
		},
		{
			name: "two libraries share a file", lang: "lua",
			build: loadLua + target("lua_library", "one", `srcs = ["a.lua"]`) + "\n" + target("lua_library", "two", `srcs = ["a.lua"]`),
			steps: []fixture.Step{
				{Write: files{"a.lua": "return {}\n", "b.lua": "return {}\n"}, Want: files{"one.srcs": `["a.lua"]`, "two.srcs": `["a.lua"]`, "demo.srcs": `["b.lua"]`}},
			},
		},
		{
			name: "a library keeps a file of another role", lang: "lua",
			build: loadLua + target("lua_library", "ui", `srcs = ["a.lua", "a_test.lua"]`),
			steps: []fixture.Step{
				{Write: files{"a.lua": "return {}\n", "a_test.lua": "return {}\n"}, Want: files{"ui.srcs": `["a.lua","a_test.lua"]`, "demo": ""}},
			},
		},
		{
			name: "a deleted file marked keep stays", lang: "lua",
			build: loadLua + "lua_library(\n    name = \"ui\",\n    srcs = [\n        \"a.lua\",\n        \"later.lua\",  # keep\n    ],\n)\n",
			steps: []fixture.Step{
				{Write: files{"a.lua": "return {}\n"}, Want: files{"ui": "lua_library", "demo": ""}, Resolved: loadLua + "lua_library(\n    name = \"ui\",\n    srcs = [\n        \"a.lua\",\n        \"later.lua\",  # keep\n    ],\n)\n"},
			},
		},
		{
			name: "a test keeps its files", lang: "lua",
			build: loadLua + target("lua_test", "suite", "srcs = [\"a_test.lua\", \"b_test.lua\"],\n    main = \"a_test.lua\""),
			steps: []fixture.Step{
				{Write: files{"a_test.lua": "return {}\n", "b_test.lua": "return {}\n"}, Want: files{"suite.srcs": `["a_test.lua","b_test.lua"]`, "suite.main": `"a_test.lua"`, "a_test": "", "b_test": ""}},
			},
		},
		{
			name: "a test of the conventional name keeps its helper", lang: "lua",
			build: loadLua + target("lua_test", "a_test", "srcs = [\"a_test.lua\", \"helper.lua\"],\n    main = \"a_test.lua\""),
			steps: []fixture.Step{
				{Write: files{"a_test.lua": "return {}\n", "helper.lua": "return {}\n"}, Want: files{"a_test.srcs": `["a_test.lua","helper.lua"]`}},
				{Want: files{"a_test.srcs": `["a_test.lua","helper.lua"]`}},
			},
		},
		{
			name: "a library keeps its files, a new file joins the conventional one, a deleted file leaves", lang: "perl",
			build: loadPerl + target("perl_library", "ui", `srcs = ["lib/A.pm", "lib/B.pm"]`),
			steps: []fixture.Step{
				{Write: files{"lib/A.pm": "1;\n", "lib/B.pm": "1;\n"}, Want: files{"ui.srcs": `["lib/A.pm","lib/B.pm"]`, "demo": ""}},
				{Write: files{"lib/C.pm": "1;\n"}, Want: files{"ui.srcs": `["lib/A.pm","lib/B.pm"]`, "demo.srcs": `["lib/C.pm"]`}},
				{Remove: []string{"lib/B.pm"}, Want: files{"ui.srcs": `["lib/A.pm"]`, "demo.srcs": `["lib/C.pm"]`}},
			},
		},
		{
			name: "a test keeps its files", lang: "perl",
			build: loadPerl + target("perl_test", "suite", `srcs = ["t/a.t", "t/b.t"]`),
			steps: []fixture.Step{
				{Write: files{"t/a.t": "print 1;\n", "t/b.t": "print 1;\n"}, Want: files{"suite.srcs": `["t/a.t","t/b.t"]`, "a_test": "", "b_test": ""}},
				{Remove: []string{"t/b.t"}, Want: files{"suite.srcs": `["t/a.t"]`, "a_test": ""}},
			},
		},
		{
			name: "a library keeps its files, a new file joins the conventional one, a deleted file leaves", lang: "php",
			build: loadPHP + target("php_library", "ui", `srcs = ["A.php", "B.php"]`),
			steps: []fixture.Step{
				{Write: files{"A.php": "<?php\nclass A {}\n", "B.php": "<?php\nclass B {}\n"}, Want: files{"ui.srcs": `["A.php","B.php"]`, "demo": ""}},
				{Write: files{"C.php": "<?php\nclass C {}\n"}, Want: files{"ui.srcs": `["A.php","B.php"]`, "demo.srcs": `["C.php"]`}},
				{Remove: []string{"B.php"}, Want: files{"ui.srcs": `["A.php"]`, "demo.srcs": `["C.php"]`}},
			},
		},
		{
			name: "a test keeps its files", lang: "php",
			build: loadPHP + target("php_test", "suite", `srcs = ["tests/ATest.php", "tests/BTest.php"]`),
			steps: []fixture.Step{
				{Write: files{"tests/ATest.php": "<?php\nclass ATest {}\n", "tests/BTest.php": "<?php\nclass BTest {}\n"}, Want: files{"suite.srcs": `["tests/ATest.php","tests/BTest.php"]`, "a_test": "", "b_test": ""}},
			},
		},
	} {
		t.Run(tc.lang+": "+tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()[tc.lang], tc.build, tc.steps...)
		})
	}
}

func TestATestWhoseNameAnotherTestHas(t *testing.T) {
	for _, tc := range []struct {
		lang, load, kind, content, old, added string
	}{
		{lang: "lua", load: loadLua, kind: "lua_test", content: "return {}\n", old: "old_test.lua", added: "a_test.lua"},
		{lang: "perl", load: loadPerl, kind: "perl_test", content: "print 1;\n", old: "t/old.t", added: "t/a.t"},
		{lang: "php", load: loadPHP, kind: "php_test", content: "<?php\nclass ATest extends PHPUnit\\Framework\\TestCase {}\n", old: "tests/OldTest.php", added: "tests/ATest.php"},
	} {
		t.Run(tc.lang, func(t *testing.T) {
			build := tc.load + tc.kind + "(\n    name = \"a_test\",\n    srcs = [\"" + tc.old + "\"],\n)\n"
			common.TakeNamesTaken()
			fixture.Rerun(t, composedByName()[tc.lang], build,
				fixture.Step{Write: map[string]string{tc.old: tc.content, tc.added: tc.content}, Resolved: build},
			)
			notices := common.TakeNamesTaken()
			want := "pkg/demo/" + tc.added + " gets no " + tc.kind + ` "a_test" and is in no other target: existing ` + tc.kind + ` "a_test" in pkg/demo/BUILD.bazel has that name; rename or delete it to get the target`
			if len(notices) == 0 || slices.ContainsFunc(notices, func(n common.NameTakenNotice) bool { return n.Message != want }) {
				t.Errorf("notices = %q, want %q", notices, want)
			}
			fixture.Rerun(t, composedByName()[tc.lang], build,
				fixture.Step{Write: map[string]string{tc.added: tc.content}, Want: map[string]string{"a_test.srcs": `["` + tc.added + `"]`}},
			)
			if left := common.TakeNamesTaken(); len(left) != 0 {
				t.Errorf("notices of a renamed file = %q, want none", left)
			}
		})
	}
}

func TestDepsOfPHPLuaAndPerlTargetsWithTheirOwnNames(t *testing.T) {
	const (
		public = "    visibility = [\"//visibility:public\"],\n"
		one    = "    deps = [\":core\"],\n"
		two    = "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n"
	)
	library := func(kind, name, src string) string {
		return kind + "(\n    name = \"" + name + "\",\n    srcs = [\"" + src + "\"],\n" + public
	}
	unneeded := func(kind, name string) []string {
		return []string{kind + ` "` + name + `" in pkg/demo/BUILD.bazel lists :extra in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`}
	}
	luaBuild := loadLua + library("lua_library", "core", "core.lua") + ")\n\n" + library("lua_library", "extra", "extra.lua") + ")\n\n"
	perlBuild := loadPerl + library("perl_library", "core", "lib/Core.pm") + ")\n\n" + library("perl_library", "extra", "lib/Extra.pm") + ")\n\n"
	phpBuild := loadPHP + library("php_library", "core", "Core.php") + ")\n\n" + library("php_library", "extra", "Extra.php") + ")\n\n"
	luaFiles := map[string]string{
		"core.lua": "return {}\n", "extra.lua": "return {}\n",
		"a.lua": "require(\"pkg.demo.core\")\nrequire(\"pkg.demo.b\")\n", "b.lua": "return {}\n",
	}
	luaTest := map[string]string{"core.lua": "return {}\n", "extra.lua": "return {}\n", "suite.lua": "require(\"pkg.demo.core\")\n"}
	perlFiles := map[string]string{"lib/Core.pm": "1;\n", "lib/Extra.pm": "1;\n", "lib/A.pm": "use Core;\n1;\n"}
	perlTest := map[string]string{"lib/Core.pm": "1;\n", "lib/Extra.pm": "1;\n", "t/a.t": "use Core;\n"}
	perlScript := map[string]string{"lib/Core.pm": "1;\n", "lib/Extra.pm": "1;\n", "bin/tool.pl": "use Core;\n"}
	phpFiles := map[string]string{
		"Core.php": "<?php\nnamespace Demo;\nclass Core {}\n", "Extra.php": "<?php\nnamespace Demo;\nclass Extra {}\n",
		"A.php": "<?php\nnamespace Shop;\nuse Demo\\Core;\nclass A extends Core {}\n",
	}
	phpAutoload := map[string]string{
		"Core.php": phpFiles["Core.php"], "Extra.php": phpFiles["Extra.php"], "A.php": "<?php\nnamespace Shop;\nclass A {}\n",
		"functions.php": "<?php\nnamespace Shop;\nuse Demo\\Core;\nfunction core(): Core { return new Core(); }\n",
	}
	phpTest := map[string]string{
		"Core.php": phpFiles["Core.php"], "Extra.php": phpFiles["Extra.php"],
		"tests/ATest.php": "<?php\nnamespace Shop;\nuse Demo\\Core;\nuse PHPUnit\\Framework\\TestCase;\nclass ATest extends TestCase { public ?Core $core = null; }\n",
	}
	type depsCase struct {
		name, lang, build, kind, target string
		files                           map[string]string
		computed                        bool
		named                           bool
	}
	cases := []depsCase{
		{name: "library", lang: "lua", build: luaBuild + "lua_library(\n    name = \"ui\",\n    srcs = [\n        \"a.lua\",\n        \"b.lua\",\n    ],\n" + public, kind: "lua_library", target: "ui", files: luaFiles},
		{name: "test that names no file", lang: "lua", build: luaBuild + "lua_test(\n    name = \"suite\",\n", kind: "lua_test", target: "suite", files: luaTest},
		{name: "library", lang: "perl", build: perlBuild + library("perl_library", "ui", "lib/A.pm"), kind: "perl_library", target: "ui", files: perlFiles},
		{name: "test", lang: "perl", build: perlBuild + "perl_test(\n    name = \"suite\",\n    srcs = [\"t/a.t\"],\n", kind: "perl_test", target: "suite", files: perlTest},
		{name: "binary", lang: "perl", build: perlBuild + "perl_binary(\n    name = \"tool\",\n    srcs = [\"bin/tool.pl\"],\n", kind: "perl_binary", target: "tool", files: perlScript},
		{name: "library", lang: "php", build: phpBuild + library("php_library", "ui", "A.php"), kind: "php_library", target: "ui", files: phpFiles},
		{name: "autoload file", lang: "php", build: phpBuild + strings.Replace(library("php_library", "ui", "A.php"), public, "    autoload_files = [\"functions.php\"],\n"+public, 1), kind: "php_library", target: "ui", files: phpAutoload},
		{name: "test", lang: "php", build: phpBuild + "php_test(\n    name = \"suite\",\n    srcs = [\"tests/ATest.php\"],\n", kind: "php_test", target: "suite", files: phpTest},
	}
	with := func(files map[string]string, name, source string) map[string]string {
		out := maps.Clone(files)
		out[name] = source
		return out
	}
	for _, tc := range []struct {
		lang, source string
		computed     bool
	}{
		{lang: "lua", source: "require(\"pkg/demo/core\")\n"},
		{lang: "lua", source: "pcall(require, \"pkg.demo.core\")\n"},
		{lang: "lua", source: "require(\"pkg.demo.\" .. name)\n", computed: true},
		{lang: "lua", source: "require((\"pkg.demo.%s\"):format(name))\n", computed: true},
		{lang: "lua", source: "require(name)\n", computed: true},
		{lang: "lua", source: "dofile(\"core.lua\")\n", computed: true},
		{lang: "perl", source: "eval { require Core; };\n1;\n"},
		{lang: "perl", source: "do \"./lib/Core.pm\";\n1;\n"},
		{lang: "perl", source: "my $class = 'Core';\n1;\n"},
		{lang: "perl", source: "my $file;\nrequire $file;\n1;\n", computed: true},
		{lang: "perl", source: "my $name;\neval \"use $name\";\n1;\n", computed: true},
		{lang: "perl", source: "my $name;\nmy $class = \"Demo::$name\";\n1;\n", computed: true},
		{lang: "php", source: "<?php\nnamespace Shop;\nconst CORE = 'Demo\\\\Core';\n"},
		{lang: "php", source: "<?php\nnamespace Demo;\n/** @return Core */\nfunction a() { return null; }\n"},
		{lang: "php", source: "<?php\nnamespace Shop;\n/** @return \\Demo\\Core */\nfunction a() { return null; }\n"},
		{lang: "php", source: "<?php\nnamespace Shop;\nfunction a($name) { return new $name(); }\n", computed: true},
		{lang: "php", source: "<?php\nnamespace Shop;\nfunction a($name) { return 'Demo\\\\' . $name; }\n", computed: true},
		{lang: "php", source: "<?php\nnamespace Shop;\nrequire __DIR__ . '/Core.php';\n", computed: true},
	} {
		named := depsCase{name: strings.ReplaceAll(tc.source, "\n", " "), lang: tc.lang, target: "ui", named: !tc.computed, computed: tc.computed}
		switch tc.lang {
		case "lua":
			named.build, named.kind, named.files = luaBuild+library("lua_library", "ui", "a.lua"), "lua_library", with(luaTest, "a.lua", tc.source)
			delete(named.files, "suite.lua")
		case "perl":
			named.build, named.kind, named.files = perlBuild+library("perl_library", "ui", "lib/A.pm"), "perl_library", with(perlFiles, "lib/A.pm", tc.source)
		case "php":
			named.build, named.kind, named.files = phpBuild+library("php_library", "ui", "A.php"), "php_library", with(phpFiles, "A.php", tc.source)
		}
		cases = append(cases, named)
	}
	for _, tc := range cases {
		for _, step := range []struct {
			name, deps, want string
			drop             bool
			notices          []string
		}{
			{name: "missing", want: one},
			{name: "unneeded", deps: two, want: two, notices: unneeded(tc.kind, tc.target)},
			{name: "unneeded, drop", deps: two, want: one, drop: true},
		} {
			if step.deps == "" && (tc.named || tc.computed) {
				continue
			}
			if tc.computed {
				step.want, step.notices = step.deps, nil
			}
			t.Run(tc.lang+": "+tc.name+": "+step.name, func(t *testing.T) {
				if step.drop {
					t.Setenv(common.EnvDropDeps, "1")
				}
				fixture.Rerun(t, composedByName()[tc.lang], tc.build+step.deps+")\n", fixture.Step{
					Write: tc.files, Resolved: tc.build + step.want + ")\n", Notices: step.notices,
				})
			})
		}
	}
}
