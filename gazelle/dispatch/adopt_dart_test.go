package dispatch

import (
	"maps"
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
			name:  "two tests run the same file",
			build: build + dartTarget("dart_test", "a_test", `main = "test/a_test.dart"`) + dartTarget("dart_test", "a_test_chrome", `main = "test/a_test.dart"`),
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec, "test/a_test.dart": ""}, Want: files{"a_test": "dart_test", "a_test_chrome": "dart_test"}},
				{Write: files{"test/a_test.dart": "import 'help.dart';\n", "test/help.dart": ""}, Want: files{"a_test.srcs": `["test/help.dart"]`, "a_test_chrome.srcs": `["test/help.dart"]`}},
			},
		},
		{
			name:  "a new helper joins the test that imports it",
			build: build + dartTarget("dart_test", "suite", `main = "test/a_test.dart"`),
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec, "test/a_test.dart": ""}, Want: files{"suite.srcs": ""}},
				{
					Write: files{"test/a_test.dart": "import 'help.dart';\n", "test/help.dart": "import '../tool/more.dart';\n", "tool/more.dart": "import '../lib/b.dart';\n", "lib/b.dart": ""},
					Want:  files{"suite.srcs": `["test/help.dart","tool/more.dart"]`, "shop.srcs": `["lib/b.dart"]`},
				},
				{Write: files{"test/a_test.dart": "import 'b_test.dart';\n", "test/b_test.dart": ""}, Want: files{"suite.srcs": `["test/b_test.dart","test/help.dart","tool/more.dart"]`, "b_test.main": `"test/b_test.dart"`}},
			},
		},
		{
			name:  "a test without main gets one when a helper joins it",
			build: build + dartTarget("dart_test", "suite", `srcs = ["test/a_test.dart"]`),
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec, "test/a_test.dart": "import 'help.dart';\n", "test/help.dart": ""}, Want: files{"suite.srcs": `["test/a_test.dart","test/help.dart"]`, "suite.main": `"test/a_test.dart"`}},
			},
		},
		{
			name:  "a helper that a library takes is a dependency of the others",
			build: build + dartTarget("dart_test", "suite", `main = "test/a_test.dart"`) + dartTarget("dart_library", "fakes", `srcs = ["test/fake.dart"]`, own) + dartTarget("dart_library", "stores", `srcs = ["test/store.dart"]`, own),
			steps: []fixture.Step{
				{
					Write: files{"pubspec.yaml": pubspec, "test/a_test.dart": "import 'help.dart';\n", "test/b_test.dart": "import 'help.dart';\n", "test/fake.dart": "import 'help.dart';\n", "test/store.dart": "import 'help.dart';\n", "test/help.dart": ""},
					Want:  files{"fakes.srcs": `["test/fake.dart","test/help.dart"]`, "stores.srcs": `["test/store.dart"]`, "suite.srcs": "", "b_test.srcs": ""},
				},
			},
		},
		{
			name:  "a target marked keep gets no helper",
			build: build + "# keep\n" + dartTarget("dart_test", "suite", `main = "test/a_test.dart"`) + "dart_test(\n    name = \"listed\",\n    # keep\n    srcs = [\"test/b_test.dart\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec, "test/a_test.dart": "import 'help.dart';\n", "test/b_test.dart": "import 'help.dart';\n", "test/help.dart": ""}, Want: files{"suite.srcs": "", "listed.srcs": `["test/b_test.dart"]`}, Skipped: []string{"pkg/demo/test/help.dart is in no target: suite imports it, but dx leaves the srcs of that target as written; add it there"}},
			},
		},
		{
			name:  "a glob stays as written",
			build: build + dartTarget("dart_test", "suite", `srcs = glob(["test/support/*.dart"])`, `main = "test/a_test.dart"`),
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": pubspec, "test/a_test.dart": "import 'support/one.dart';\nimport 'help.dart';\n", "test/support/one.dart": "", "test/help.dart": ""}, Want: files{"suite.main": `"test/a_test.dart"`, "a_test": "", "suite.srcs": `glob(["test/support/*.dart"])`}, Skipped: []string{"pkg/demo/test/help.dart is in no target: suite imports it, but dx leaves the srcs of that target as written; add it there"}},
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

func TestDartTargetsWithTheirOwnNamesThatImportNewFiles(t *testing.T) {
	const (
		public  = "    visibility = [\"//visibility:public\"],\n"
		library = "dart_library(\n    name = \"shop\",\n    srcs = [\"lib/b.dart\"],\n    package = \":pubspec-metadata\",\n" + public + ")\n"
		ui      = "dart_library(\n    name = \"ui\",\n    srcs = [\"lib/a.dart\"],\n    package = \":pubspec-metadata\",\n" + public
		suite   = "dart_test(\n    name = \"suite\",\n    main = \"test/a_test.dart\",\n"
		helped  = "dart_test(\n    name = \"suite\",\n    srcs = [\"test/help.dart\"],\n    main = \"test/a_test.dart\",\n"
		dep     = "    deps = [\":shop\"],\n"
	)
	for _, tc := range []struct {
		name, build, want string
		files             map[string]string
	}{
		{"library", ui, ui + dep, map[string]string{"lib/a.dart": "import 'b.dart';\n"}},
		{"library, package", ui, ui + dep, map[string]string{"lib/a.dart": "import 'package:shop/b.dart';\n"}},
		{"test", suite, suite + dep, map[string]string{"test/a_test.dart": "import '../lib/b.dart';\n"}},
		{"test, through a helper", suite, helped + dep, map[string]string{"test/a_test.dart": "import 'help.dart';\n", "test/help.dart": "import 'package:shop/b.dart';\n"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := maps.Clone(tc.files)
			files["pubspec.yaml"], files["lib/b.dart"] = pubspec, ""
			fixture.Rerun(t, composedByName()["dart"], loadDart+metadata+tc.build+")\n", fixture.Step{
				Write: files, Resolved: loadDart + metadata + tc.want + ")\n\n" + library,
			})
		})
	}
}
