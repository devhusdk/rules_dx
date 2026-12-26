package dispatch

import (
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const (
	loadDart = "load(\"@rules_dx//dart:defs.bzl\", \"dart_binary\", \"dart_library\", \"dart_package_metadata\", \"dart_test\")\n\n"
	metadata = "dart_package_metadata(\n    name = \"pubspec-metadata\",\n    package_name = \"shop\",\n)\n\n"
	pubspec  = "name: shop\nenvironment:\n  sdk: ^3.0.0\n"
)

func dartTarget(kind, name string, attrs ...string) string {
	return kind + "(\n    name = \"" + name + "\",\n    " + strings.Join(attrs, ",\n    ") + ",\n)\n\n"
}

func TestDartTargetsWithTheirOwnNames(t *testing.T) {
	type files = map[string]string
	const own = `package = ":pubspec-metadata"`
	build := loadDart + metadata
	for _, tc := range []struct {
		name, build string
		steps       []fixture.Step
	}{
		{
			name:  "a library keeps its files, a new file joins the conventional one, a deleted file leaves",
			build: build + dartTarget("dart_library", "ui", `srcs = ["lib/a.dart", "lib/b.dart"]`, own),
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec, "lib/a.dart": "", "lib/b.dart": ""}, Want: files{"ui.srcs": `["lib/a.dart","lib/b.dart"]`, "shop": ""}},
				{Write: files{"lib/c.dart": ""}, Want: files{"ui.srcs": `["lib/a.dart","lib/b.dart"]`, "shop.srcs": `["lib/c.dart"]`}},
				{Remove: []string{"lib/b.dart"}, Want: files{"ui.srcs": `["lib/a.dart"]`, "shop.srcs": `["lib/c.dart"]`}},
				{Remove: []string{"lib/a.dart"}, Want: files{"ui": "", "shop.srcs": `["lib/c.dart"]`}},
			},
		},
		{
			name:  "two libraries share a file",
			build: build + dartTarget("dart_library", "one", `srcs = ["lib/a.dart"]`, own) + dartTarget("dart_library", "two", `srcs = ["lib/a.dart"]`, own),
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec, "lib/a.dart": "", "lib/b.dart": ""}, Want: files{"one.srcs": `["lib/a.dart"]`, "two.srcs": `["lib/a.dart"]`, "shop.srcs": `["lib/b.dart"]`}},
			},
		},
		{
			name:  "a test and a binary keep their files",
			build: build + dartTarget("dart_binary", "tool", `srcs = ["bin/src/help.dart"]`, `main = "bin/run.dart"`) + dartTarget("dart_test", "suite", `srcs = ["test/help.dart"]`, `main = "test/a_test.dart"`),
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec, "bin/run.dart": "import 'src/help.dart';\n", "bin/src/help.dart": "", "test/a_test.dart": "import 'help.dart';\n", "test/help.dart": ""}, Want: files{"tool.srcs": `["bin/src/help.dart"]`, "suite.srcs": `["test/help.dart"]`, "run": "", "a_test": ""}},
				{Write: files{"test/b_test.dart": ""}, Want: files{"suite.srcs": `["test/help.dart"]`, "b_test.main": `"test/b_test.dart"`, "a_test": ""}},
			},
		},
		{
			name:  "a test without main keeps its file, and goes with it",
			build: build + dartTarget("dart_test", "suite", `srcs = ["test/a_test.dart"]`),
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec, "test/a_test.dart": ""}, Want: files{"suite": "dart_test", "a_test": ""}},
				{Remove: []string{"test/a_test.dart"}, Want: files{"suite": ""}},
			},
		},
		{
			name:  "a generated program follows the name dx chooses",
			build: loadDart + dartTarget("dart_binary", "shop", `main = "bin/shop.dart"`),
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec, "bin/shop.dart": ""}, Want: files{"shop": "dart_binary"}},
				{Write: files{"lib/a.dart": ""}, Want: files{"shop": "dart_library", "shop_bin.main": `"bin/shop.dart"`}},
			},
		},
		{
			name:  "a Flutter library keeps its files",
			build: build + dartTarget("flutter_library", "ui", `srcs = ["lib/a.dart"]`, own),
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec + "dependencies:\n  flutter:\n    sdk: flutter\n", "lib/a.dart": ""}, Want: files{"ui.srcs": `["lib/a.dart"]`, "shop": ""}},
				{Write: files{"lib/b.dart": ""}, Want: files{"ui.srcs": `["lib/a.dart"]`, "shop.srcs": `["lib/b.dart"]`}},
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["dart"], tc.build, tc.steps...)
		})
	}
}

func TestDepsOfDartTargetsWithTheirOwnNames(t *testing.T) {
	const (
		one = "    deps = [\":core\"],\n"
		two = "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n"
	)
	library := func(name, src string) string {
		return "dart_library(\n    name = \"" + name + "\",\n    srcs = [\"" + src + "\"],\n    package = \":pubspec-metadata\",\n    visibility = [\"//visibility:public\"],\n"
	}
	build := loadDart + metadata + library("core", "lib/core.dart") + ")\n\n" + library("extra", "lib/extra.dart") + ")\n\n"
	ui := build + library("ui", "lib/a.dart")
	suite := build + "dart_test(\n    name = \"suite\",\n    main = \"test/a_test.dart\",\n"
	tool := build + "dart_binary(\n    name = \"tool\",\n    main = \"bin/run.dart\",\n"
	unnamed := build + "dart_test(\n    name = \"check\",\n"
	for _, tc := range []struct {
		name, build, kind, target, file, source string
		mentioned, computed                     bool
	}{
		{name: "library, relative", build: ui, kind: "dart_library", target: "ui", file: "lib/a.dart", source: "import 'core.dart';\n"},
		{name: "library, package", build: ui, kind: "dart_library", target: "ui", file: "lib/a.dart", source: "import 'package:shop/core.dart';\n"},
		{name: "library, export", build: ui, kind: "dart_library", target: "ui", file: "lib/a.dart", source: "export 'core.dart';\n"},
		{name: "test, package", build: suite, kind: "dart_test", target: "suite", file: "test/a_test.dart", source: "import 'package:shop/core.dart';\n"},
		{name: "test, relative", build: suite, kind: "dart_test", target: "suite", file: "test/a_test.dart", source: "import '../lib/core.dart';\n"},
		{name: "test without main", build: unnamed, kind: "dart_test", target: "check", file: "test/check.dart", source: "import '../lib/core.dart';\n"},
		{name: "binary", build: tool, kind: "dart_binary", target: "tool", file: "bin/run.dart", source: "import 'package:shop/core.dart';\n"},
		{name: "spawned file", build: suite, kind: "dart_test", target: "suite", file: "test/a_test.dart", source: "final worker = Uri.file('../lib/core.dart');\n", mentioned: true},
		{name: "spawned package file", build: suite, kind: "dart_test", target: "suite", file: "test/a_test.dart", source: "final worker = Uri.parse('package:shop/core.dart');\n", mentioned: true},
		{name: "part of", build: ui, kind: "dart_library", target: "ui", file: "lib/a.dart", source: "part of 'core.dart';\n", mentioned: true},
		{name: "computed file", build: suite, kind: "dart_test", target: "suite", file: "test/a_test.dart", source: "Uri worker(String name) => Uri.parse('package:shop/$name.dart');\n", computed: true},
		{name: "computed isolate", build: suite, kind: "dart_test", target: "suite", file: "test/a_test.dart", source: "import 'dart:isolate';\nvoid run(Uri uri) => Isolate.spawnUri(uri, [], null);\n", computed: true},
	} {
		files := map[string]string{"pubspec.yaml": pubspec, "lib/core.dart": "", "lib/extra.dart": "", tc.file: tc.source}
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
				fixture.Rerun(t, composedByName()["dart"], tc.build+step.deps+")\n", fixture.Step{
					Write: files, Resolved: tc.build + step.want + ")\n", Notices: step.notices,
				})
			})
		}
	}
}
