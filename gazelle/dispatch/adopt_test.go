package dispatch

import (
	"fmt"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestDepsOfATargetWithItsOwnName(t *testing.T) {
	const (
		added = `load("@rules_dx//kotlin:defs.bzl", "kotlin_library")

kotlin_library(
    name = "core",
    srcs = ["Core.kt"],
)

kotlin_library(
    name = "extra",
    srcs = ["Extra.kt"],
)

kotlin_library(
    name = "ui",
    srcs = ["App.kt"],
%s)
`
		imports  = "package demo.ui\n\nimport demo.core.Core\n\nclass App(val core: Core)\n"
		unneeded = `kotlin_library "ui" in pkg/demo/BUILD.bazel lists :extra in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`
		both     = "    deps = [\n        \":core\",\n        \":extra\",\n    ],\n"
		coreOnly = "    deps = [\":core\"],\n"
		choice   = "    deps = [\":core\"] + select({\n        \"//conditions:default\": [\":extra\"],\n    }),\n"
		kept     = "    deps = [\n        \":core\",\n        \":extra\",  # keep\n    ],\n"
		unread   = "    deps = [\n        \":core\",\n        \":extra\",\n    ] + deps_of(\"ui\"),\n"
		runtime  = "    deps = [\n        \":core\",\n        \"@maven//:org_postgresql_postgresql\",\n    ],\n"
	)
	for _, tc := range []struct {
		name, deps, want string
		notices          []string
		dropped          string
		importsNothing   bool
	}{
		{name: "a missing dep is added", want: coreOnly, dropped: coreOnly},
		{name: "an unneeded dep is reported", deps: both, want: both, notices: []string{unneeded}, dropped: coreOnly},
		{name: "the last unneeded dep is reported", deps: "    deps = [\":extra\"],\n", want: "    deps = [\":extra\"],\n", notices: []string{unneeded}, importsNothing: true},
		{name: "a select stays", deps: choice, want: choice, dropped: choice},
		{name: "a kept dep stays", deps: kept, want: kept, dropped: kept},
		{name: "deps that are partly unreadable stay", deps: unread, want: unread, dropped: unread},
		{name: "a dep no source can show stays", deps: runtime, want: runtime, dropped: runtime},
	} {
		for _, drop := range []bool{false, true} {
			t.Run(fmt.Sprintf("%s, drop %t", tc.name, drop), func(t *testing.T) {
				want, notices := tc.want, tc.notices
				if drop {
					t.Setenv(common.EnvDropDeps, "1")
					want, notices = tc.dropped, nil
				}
				app := imports
				if tc.importsNothing {
					app = "package demo.ui\n\nclass App\n"
				}
				fixture.Rerun(t, composedByName()["kotlin"], fmt.Sprintf(added, tc.deps), fixture.Step{
					Write: map[string]string{
						"App.kt":   app,
						"Core.kt":  "package demo.core\n\nclass Core\n",
						"Extra.kt": "package demo.extra\n\nclass Extra\n",
					},
					Resolved: fmt.Sprintf(added, want),
					Notices:  notices,
				})
			})
		}
	}
}

func TestAnUnplacedImportOfATargetWithItsOwnNameIsANotice(t *testing.T) {
	const build = `load("@rules_dx//kotlin:defs.bzl", "kotlin_library")

kotlin_library(
    name = "extra",
    srcs = ["Extra.kt"],
)

kotlin_library(
    name = "ui",
    srcs = ["App.kt"],
    deps = [":extra"],
)
`
	t.Setenv(common.EnvDropDeps, "1")
	fixture.Rerun(t, composedByName()["kotlin"], build, fixture.Step{
		Write: map[string]string{
			"App.kt":   "package demo.ui\n\nimport nowhere.Gone\n\nclass App(val gone: Gone)\n",
			"Extra.kt": "package demo.extra\n\nclass Extra\n",
		},
		Resolved: build,
		Notices:  []string{`kotlin: //pkg/demo:ui: unresolved import "nowhere.Gone"; add a local library, a Maven lock artifact, or a # gazelle:resolve mapping on the qualified import or its package; or add "# gazelle:dx_ignore_import kotlin nowhere.Gone" to pkg/demo/BUILD.bazel`},
	})
}

func TestATargetOfAnotherProjectKeepsItsDeps(t *testing.T) {
	const build = `load("@rules_dx//kotlin:defs.bzl", "kotlin_library")
load("@rules_kotlin//kotlin:jvm.bzl", "kt_jvm_library")

kotlin_library(
    name = "core",
    srcs = ["Core.kt"],
)

kt_jvm_library(
    name = "ui",
    srcs = ["App.kt"],
    deps = [":gone"],
)
`
	t.Setenv(common.EnvDropDeps, "1")
	fixture.Rerun(t, composedByName()["kotlin"], build, fixture.Step{
		Write: map[string]string{
			"App.kt":  "package demo.ui\n\nimport demo.core.Core\n\nclass App(val core: Core)\n",
			"Core.kt": "package demo.core\n\nclass Core\n",
		},
		Resolved:  build,
		Unchecked: []common.UncheckedFile{{Path: "pkg/demo/App.kt", Reason: "third_party", Rule: `kt_jvm_library "ui"`}},
	})
}

func TestARubyFileRequiredFromItsOwnFolder(t *testing.T) {
	const split = `load("@rules_dx//ruby:defs.bzl", "ruby_library")

ruby_library(
    name = "one",
    srcs = ["a.rb"],
)

ruby_library(
    name = "two",
    srcs = ["b.rb"],
%s)
`
	const dep = "    deps = [\":one\"],\n"
	t.Setenv(common.EnvDropDeps, "1")
	for _, tc := range []struct{ name, written, source, want string }{
		{name: "the missing dep is added", source: "require_relative \"a\"\n", want: dep},
		{name: "the dep stays", written: dep, source: "require_relative \"a\"\n", want: dep},
		{name: "the dep goes with the import", written: dep, source: "B = 1\n"},
		{name: "a file no target lists adds nothing", source: "require_relative \"gone\"\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["ruby"], fmt.Sprintf(split, tc.written), fixture.Step{
				Write:    map[string]string{"a.rb": "A = 1\n", "b.rb": tc.source},
				Resolved: fmt.Sprintf(split, tc.want),
			})
		})
	}
}

func TestADepUsedWithoutAnImportStays(t *testing.T) {
	type files = map[string]string
	t.Setenv(common.EnvDropDeps, "1")
	for _, tc := range []struct {
		name, lang, ext, first, provider, used, unused string
	}{
		{
			name: "a full C# name", lang: "csharp", ext: "cs", first: "One.cs",
			provider: "namespace Shop.Orders;\n\npublic static class Order {}\n",
			used:     "public static class Two { public static object New() => new Shop.Orders.Order(); }\n",
			unused:   "public static class Two { public static object New() => new Shop.OrdersOld(); }\n",
		},
		{
			name: "a Ruby constant", lang: "ruby", ext: "rb", first: "line_item.rb",
			provider: "module LineItem\nend\n",
			used:     "class Two\n  include LineItem\nend\n",
			unused:   "class Two\n  include LineItems\nend\n",
		},
	} {
		for source, want := range map[string]string{tc.used: "    deps = [\":one\"],\n", tc.unused: ""} {
			t.Run(fmt.Sprintf("%s, kept %t", tc.name, want != ""), func(t *testing.T) {
				build := "load(\"@rules_dx//%[1]s:defs.bzl\", \"%[1]s_library\")\n\n%[1]s_library(\n    name = \"one\",\n    srcs = [%[2]q],\n)\n\n" +
					"%[1]s_library(\n    name = \"two\",\n    srcs = [\"Two.%[3]s\"],\n%[4]s)\n"
				fixture.Rerun(t, composedByName()[tc.lang], fmt.Sprintf(build, tc.lang, tc.first, tc.ext, "    deps = [\":one\"],\n"), fixture.Step{
					Write: files{tc.first: tc.provider, "Two." + tc.ext: source}, Resolved: fmt.Sprintf(build, tc.lang, tc.first, tc.ext, want),
				})
			})
		}
	}
}

func TestAListedProductOfALockedPackageIsEnough(t *testing.T) {
	const build = `load("@rules_dx//swift:defs.bzl", "swift_binary")

swift_binary(
    name = "tool",
    srcs = ["main.swift"],
%s)
`
	for _, tc := range []struct{ name, deps, want string }{
		{"none is listed", "", "    deps = [\"@swiftpkg_pkg.demo//swift-log\"],\n"},
		{"the product is listed", "    deps = [\"@swiftpkg_pkg.demo//swift-log:Logging\"],\n", "    deps = [\"@swiftpkg_pkg.demo//swift-log:Logging\"],\n"},
		{"the whole lock is listed", "    deps = [\"@swiftpkg_pkg.demo\"],\n", "    deps = [\"@swiftpkg_pkg.demo\"],\n"},
		{"another package is listed", "    deps = [\"@swiftpkg_pkg.demo//swift-nio:NIO\"],\n", "    deps = [\n        \"@swiftpkg_pkg.demo//swift-log\",\n        \"@swiftpkg_pkg.demo//swift-nio:NIO\",\n    ],\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["swift"], fmt.Sprintf(build, tc.deps), fixture.Step{
				Write: map[string]string{
					"main.swift":        "import Logging\n\nprint(\"hi\")\n",
					"swiftpm.lock.json": `{"ecosystem": "swiftpm", "packages": [{"name": "swift-log", "provides": ["Logging"]}]}`,
				},
				Resolved: fmt.Sprintf(build, tc.want),
			})
		})
	}
}

func TestASplitOfALibraryStays(t *testing.T) {
	type files = map[string]string
	for _, tc := range []struct{ lang, kind, ext, first, second, later string }{
		{"kotlin", "kotlin_library", "kt", "package demo.a\n\nclass A\n", "package demo.b\n\nclass B\n", "package demo.c\n\nclass C\n"},
		{"java", "java_library", "java", "package demo.a;\n\nclass A {}\n", "package demo.b;\n\nclass B {}\n", "package demo.c;\n\nclass C {}\n"},
		{"scala", "scala_library", "scala", "package demo.a\n\nclass A\n", "package demo.b\n\nclass B\n", "package demo.c\n\nclass C\n"},
		{"d", "d_library", "d", "module pkg.demo.A;\n", "module pkg.demo.B;\n", "module pkg.demo.C;\n"},
		{"haskell", "haskell_library", "hs", "module A where\n", "module B where\n", "module C where\n"},
		{"rego", "rego_library", "rego", "package demo.a\n", "package demo.b\n", "package demo.c\n"},
		{"cc", "cc_library", "cc", "int a() { return 1; }\n", "int b() { return 2; }\n", "int c() { return 3; }\n"},
		{"ruby", "ruby_library", "rb", "A = 1\n", "B = 2\n", "C = 3\n"},
		{"zig", "zig_library", "zig", "pub const a = 1;\n", "pub const b = 2;\n", "pub const c = 3;\n"},
	} {
		t.Run(tc.lang, func(t *testing.T) {
			attr, value := "srcs", func(base string) string { return fmt.Sprintf("[%q]", base+"."+tc.ext) }
			if tc.lang == "zig" {
				attr, value = "main", func(base string) string { return fmt.Sprintf("%q", base+"."+tc.ext) }
			}
			name := func(base string) string { return base + "." + tc.ext }
			rule := func(target, base string) string {
				return fmt.Sprintf("\n%s(\n    name = %q,\n    %s = %s,\n)\n", tc.kind, target, attr, value(base))
			}
			split := files{"one." + attr: value("A"), "two." + attr: value("B")}
			fixture.Rerun(t, composedByName()[tc.lang],
				fmt.Sprintf("load(\"@rules_dx//%s:defs.bzl\", %q)\n", tc.lang, tc.kind)+rule("one", "A")+rule("two", "B"),
				fixture.Step{Write: files{name("A"): tc.first, name("B"): tc.second}, Want: split},
				fixture.Step{Write: files{name("C"): tc.later}, Want: files{
					"one." + attr: value("A"), "two." + attr: value("B"), "demo." + attr: value("C"),
				}},
			)
		})
	}
}

func TestAFileInTwoLibrariesStaysInBoth(t *testing.T) {
	const build = `load("@rules_dx//java:defs.bzl", "java_library")

java_library(
    name = "demo",
    srcs = [
        "A.java",
        "B.java",
    ],
    deps = [":extra"],
)

java_library(
    name = "extra",
    srcs = ["Extra.java"],
)

java_library(
    name = "part",
    srcs = ["A.java"],
)
`
	extra := `java_library "demo" in pkg/demo/BUILD.bazel lists :extra in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`
	fixture.Rerun(t, composedByName()["java"], build,
		fixture.Step{
			Write: map[string]string{
				"A.java":     "package demo;\n\nclass A {}\n",
				"B.java":     "package demo;\n\nclass B {}\n",
				"Extra.java": "package other;\n\nclass Extra {}\n",
			},
			Resolved: build,
			Notices:  []string{extra},
		},
		fixture.Step{
			Write: map[string]string{"C.java": "package demo;\n\nclass C {}\n"},
			Want:  map[string]string{"demo.srcs": `["A.java","B.java","C.java"]`, "part.srcs": `["A.java"]`, "extra.srcs": `["Extra.java"]`},
		},
	)
}
