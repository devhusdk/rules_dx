package dispatch

import (
	"fmt"
	"maps"
	"path/filepath"
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/resolve"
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
		whole    = "    deps = [\n        \":core\",\n        \":extra\",\n    ],  # keep\n"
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
		{name: "deps that are kept whole stay", deps: whole, want: whole, dropped: whole},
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
		Notices:  []string{`kotlin: //pkg/demo:ui: unresolved import "nowhere.Gone"; no maven_install.json is in scope; for a package from gradle/libs.versions.toml, list it there and run dx generate --apply, which writes maven_install.json and declares it in MODULE.bazel; add a local library, a Maven artifact with dx add maven:<group>:<artifact> <version>, or a # gazelle:resolve mapping on the qualified import or its package; or add "# gazelle:dx_ignore_import kotlin nowhere.Gone" to pkg/demo/BUILD.bazel`},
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

func TestAnImportFromAPackageOfSeveralProductsNamesAProduct(t *testing.T) {
	const build = `load("@rules_dx//swift:defs.bzl", "swift_binary")

swift_binary(
    name = "tool",
    srcs = ["main.swift"],
%s)
`
	const lock = `{"ecosystem": "swiftpm", "packages": [{"name": "swift-collections", "provides": ["DequeModule", "Internal", "OrderedCollections"], "extra": {
		"swift_products": {"Collections": ["Collections", "DequeModule", "OrderedCollections"], "DequeModule": ["DequeModule"], "OrderedCollections": ["OrderedCollections"]},
		"swift_targets": {
			"Collections": {"module": "Collections"},
			"DequeModule": {"module": "DequeModule"},
			"OrderedCollections": {"module": "OrderedCollections"}}}}]}`
	const own = "    deps = [\"@swiftpkg_pkg.demo//swift-collections:OrderedCollections\"],\n"
	const umbrella = "    deps = [\"@swiftpkg_pkg.demo//swift-collections:Collections\"],\n"
	for _, tc := range []struct{ name, deps, want string }{
		{"none is listed", "", own},
		{"the product is listed", own, own},
		{"a product holding the module is listed", umbrella, umbrella},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["swift"], fmt.Sprintf(build, tc.deps), fixture.Step{
				Write:    map[string]string{"main.swift": "import OrderedCollections\n\nprint(\"hi\")\n", "swiftpm.lock.json": lock},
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
			fixture.RerunAt(t, composedByName()[tc.lang], packageRel(tc.lang),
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
	extra := `java_library "demo" in src/main/java/pkg/demo/BUILD.bazel lists :extra in deps, and none of its sources imports it; "dx check --apply src/main/java/pkg/demo" removes it, a "# keep" comment on the line keeps it`
	fixture.RerunAt(t, composedByName()["java"], packageRel("java"), build,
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

func TestASourceDxCannotReadKeepsTheDeps(t *testing.T) {
	const build = `load("@rules_dx//java:defs.bzl", "java_library")

filegroup(
    name = "more",
    srcs = ["more.txt"],
)

java_library(
    name = "core",
    srcs = ["Core.java"],
)

java_library(
    name = "ui",
    srcs = [
        "App.java",
%s    ],
%s)
`
	const dep = "    deps = [\":core\"],\n"
	t.Setenv(common.EnvDropDeps, "1")
	for _, tc := range []struct{ name, source, want string }{
		{name: "every source is read"},
		{"a target of another package", "        \"//gen:sources\",\n", dep},
		{"a target of another repository", "        \"@gen//:sources\",\n", dep},
		{"a target of this package", "        \":more\",\n", dep},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["java"], fmt.Sprintf(build, tc.source, dep), fixture.Step{
				Write: map[string]string{
					"App.java":  "package demo.ui;\n\nclass App {}\n",
					"Core.java": "package demo.core;\n\npublic class Core {}\n",
				},
				Resolved: fmt.Sprintf(build, tc.source, tc.want),
			})
		})
	}
}

func TestOnlyAnAttributeTheCompileReadsReplacesADep(t *testing.T) {
	type files = map[string]string
	const build = "load(\"@rules_dx//%[1]s:defs.bzl\", \"%[1]s_library\")\n\n%[1]s_library(\n    name = \"Core\",\n    %[3]s = [\"Core.%[2]s\"],\n%[6]s)\n\n" +
		"%[1]s_library(\n    name = \"ui\",\n    srcs = [\"App.%[4]s\"],\n%[5]s)\n"
	attrs := []string{"data", "associates", "exports", "implementation_deps", "internals_visible_to", "narrowed_deps", "private_deps", "runtime_deps"}
	for _, lang := range []struct {
		name, provided, attr, ext, core, app string
		implicit                             string
		compiled                             []string
	}{
		{name: "java", provided: "java", attr: "srcs", ext: "java", core: "package demo.core;\n\npublic class Core {}\n", app: "package demo.ui;\n\nimport demo.core.Core;\n\nclass App { Core core; }\n"},
		{name: "kotlin", provided: "kt", attr: "srcs", ext: "kt", core: "package demo.core\n\nclass Core\n", app: "package demo.ui\n\nimport demo.core.Core\n\nclass App(val core: Core)\n", compiled: []string{"associates"}},
		{name: "scala", provided: "scala", attr: "srcs", ext: "scala", core: "package demo.core\n\nclass Core\n", app: "package demo.ui\n\nimport demo.core.Core\n\nclass App(core: Core)\n"},
		{name: "swift", provided: "swift", attr: "srcs", ext: "swift", core: "public struct Core {}\n", app: "import Core\n\nlet core = Core()\n", compiled: []string{"private_deps"}},
		{name: "haskell", provided: "hs", attr: "srcs", ext: "hs", core: "module Core where\n", app: "module App where\n\nimport Core\n", implicit: "@rules_dx//haskell/lib:base", compiled: []string{"exports", "narrowed_deps"}},
		{name: "cc", provided: "h", attr: "hdrs", ext: "cc", core: "int core();\n", app: "#include \"Core.h\"\n", compiled: []string{"implementation_deps"}},
	} {
		deps := func(items ...string) string {
			if lang.implicit != "" {
				items = append(items, lang.implicit)
			}
			switch len(items) {
			case 0:
				return ""
			case 1:
				return fmt.Sprintf("    deps = [%q],\n", items[0])
			}
			return fmt.Sprintf("    deps = [\n        %q,\n        %q,\n    ],\n", items[0], items[1])
		}
		check := func(name, written, added string) {
			t.Run(lang.name+", "+name, func(t *testing.T) {
				fixture.Rerun(t, composedByName()[lang.name], fmt.Sprintf(build, lang.name, lang.provided, lang.attr, lang.ext, written, deps()), fixture.Step{
					Write:    files{"Core." + lang.provided: lang.core, "App." + lang.ext: lang.app},
					Resolved: fmt.Sprintf(build, lang.name, lang.provided, lang.attr, lang.ext, written+added, deps()),
				})
			})
		}
		check("no attribute", "", deps(":Core"))
		for _, attr := range attrs {
			added := deps(":Core")
			if slices.Contains(lang.compiled, attr) {
				added = deps()
				check(attr+" in a select", "    "+attr+" = select({\n        \"//conditions:default\": [\":Core\"],\n    }),\n", added)
				check(attr+" without a colon", "    "+attr+" = [\"Core\"],\n", added)
			}
			check(attr, "    "+attr+" = [\":Core\"],\n", added)
		}
	}
}

func TestAnAttributeDxDoesNotReadKeepsTheDeps(t *testing.T) {
	const build = `load("@rules_dx//cc:defs.bzl", "cc_library")

cc_library(
    name = "base",
    hdrs = ["base.h"],
)

cc_library(
    name = "ui",
    srcs = ["ui.cc"],
%s)
`
	const dep = "    deps = [\":base\"],\n"
	t.Setenv(common.EnvDropDeps, "1")
	for _, tc := range []struct{ name, attr, want string }{
		{name: "no other attribute"},
		{"a textual header", "    textual_hdrs = [\"ui.inc\"],\n", dep},
		{"textual headers from a glob", "    textual_hdrs = glob([\"*.inc\"]),\n", dep},
		{"a generated file", "    textual_hdrs = [\"made.inc\"],\n", dep},
		{"a target", "    textual_hdrs = [\":ui_inc\"],\n", dep},
		{"an attribute dx does not know", "    later_srcs = [\"ui.inc\"],\n", dep},
		{name: "flags", attr: "    copts = [\"-DBASE=1.0\"],\n"},
		{name: "a switch", attr: "    alwayslink = True,\n"},
		{name: "a folder", attr: "    includes = [\".\"],\n"},
		{name: "a platform", attr: "    target_compatible_with = [\"@platforms//os:linux\"],\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["cc"], fmt.Sprintf(build, tc.attr+dep), fixture.Step{
				Write: map[string]string{
					"base.h": "int base();\n",
					"ui.cc":  "int ui() { return 1; }\n",
					"ui.inc": "#include \"base.h\"\n",
				},
				Resolved: fmt.Sprintf(build, tc.attr+tc.want),
			})
		})
	}
}

func TestATargetNeverGetsADependencyCycle(t *testing.T) {
	const build = `load("@rules_dx//ruby:defs.bzl", "ruby_library")

ruby_library(
    name = "one",
    srcs = ["a.rb"],
%s)

%sruby_library(
    name = "two",
    srcs = ["b.rb"],
%s)
`
	const (
		onOne   = "    deps = [\":one\"],\n"
		onTwo   = "    deps = [\":two\"],\n"
		onAlias = "    deps = [\":other\"],\n"
		alias   = "alias(\n    name = \"other\",\n    actual = \":one\",\n)\n\n"
		second  = "require_relative \"a\"\n"
		first   = "require_relative \"b\"\n"
	)
	refused := func(from, dep string) []string {
		return []string{fmt.Sprintf("//pkg/demo:%[1]s needs //pkg/demo:%[2]s, but //pkg/demo:%[2]s already depends on //pkg/demo:%[1]s, so dx did not add it: Bazel allows no dependency cycle; put the sources of both in one target, or move what both need to a third", from, dep)}
	}
	for _, tc := range []struct {
		name, one, alias, two, a, b, wantOne, wantTwo string
		notices                                       []string
	}{
		{name: "both import each other", a: first, b: second, wantOne: onTwo, notices: refused("two", "one")},
		{name: "one way is written", two: onOne, a: first, b: second, wantTwo: onOne, notices: refused("one", "two")},
		{name: "one way is written through an alias", alias: alias, two: onAlias, a: first, b: second, wantTwo: onAlias, notices: refused("one", "two")},
		{name: "data closes the cycle", two: "    data = [\":one\"],\n", a: first, b: "B = 1\n", wantTwo: "    data = [\":one\"],\n", notices: refused("one", "two")},
		{name: "only one imports the other", a: first, b: "B = 1\n", wantOne: onTwo},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["ruby"], fmt.Sprintf(build, tc.one, tc.alias, tc.two), fixture.Step{
				Write:    map[string]string{"a.rb": tc.a, "b.rb": tc.b},
				Resolved: fmt.Sprintf(build, tc.wantOne, tc.alias, tc.wantTwo),
				Notices:  tc.notices,
			})
		})
	}
}

func TestGeneratedTargetsFollowATurnedImport(t *testing.T) {
	const build = `load("@rules_dx//svelte:defs.bzl", "svelte_library")

svelte_library(
    name = "one",
    srcs = ["one.svelte"],
    visibility = ["//visibility:public"],
%s)

svelte_library(
    name = "two",
    srcs = ["two.svelte"],
    visibility = ["//visibility:public"],
%s)
`
	const (
		importOne = "<script>\n  import One from './one.svelte';\n</script>\n"
		importTwo = "<script>\n  import Two from './two.svelte';\n</script>\n"
		onOne     = "    deps = [\":one\"],\n"
		onTwo     = "    deps = [\":two\"],\n"
	)
	cycle := "//app:two needs //app:one, but //app:one already depends on //app:two, so dx did not add it: Bazel allows no dependency cycle; put the sources of both in one target, or move what both need to a third"
	for _, tc := range []struct {
		name, one, two, first, second, wantOne, wantTwo string
		notices                                         []string
	}{
		{name: "from two to one", one: "<p>one</p>\n", two: importOne, first: onTwo, wantTwo: onOne},
		{name: "from one to two", one: importTwo, two: "<p>two</p>\n", second: onOne, wantOne: onTwo},
		{name: "both ways", one: importTwo, two: importOne, wantOne: onTwo, notices: []string{cycle}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"one.svelte": tc.one, "two.svelte": tc.two}
			checkOneRun(t, "svelte", files, fmt.Sprintf(build, tc.first, tc.second), fmt.Sprintf(build, tc.wantOne, tc.wantTwo), tc.notices...)
		})
	}
}

type depCase struct {
	name, build, kind, target string
	files                     map[string]string
	mentioned, computed       bool
}

type depLang struct{ name, rel, provider, extra string }

func pkgDemoDeps(name string) depLang {
	return depLang{name: name, rel: "pkg/demo", provider: ":core", extra: ":extra"}
}

func checkWrittenDeps(t *testing.T, lang depLang, tc depCase) {
	t.Helper()
	both := []string{lang.provider, lang.extra}
	slices.Sort(both)
	one := "    deps = [\"" + lang.provider + "\"],\n"
	two := "    deps = [\n        \"" + both[0] + "\",\n        \"" + both[1] + "\",\n    ],\n"
	notice := []string{tc.kind + ` "` + tc.target + `" in ` + lang.rel + `/BUILD.bazel lists ` + lang.extra + ` in deps, and none of its sources imports it; "dx check --apply ` + lang.rel + `" removes it, a "# keep" comment on the line keeps it`}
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
			fixture.RerunAt(t, composedByName()[lang.name], lang.rel, tc.build+step.deps+")\n", fixture.Step{
				Write: tc.files, Resolved: tc.build + step.want + ")\n", Notices: step.notices,
			})
		})
	}
}

func checkOneRun(t *testing.T, lang string, files map[string]string, build, want string, wantNotices ...string) {
	t.Helper()
	common.TakeDepNotices()
	if got := fixture.MergeDeps(t, composedByName()[lang], files, build); got != want {
		t.Errorf("resolved\n%s\nwant\n%s", got, want)
	}
	var notices []string
	for _, notice := range common.TakeDepNotices() {
		notices = append(notices, notice.Message)
	}
	if got := slices.Compact(notices); !slices.Equal(got, wantNotices) {
		t.Errorf("dep notices = %q, want %q", got, wantNotices)
	}
}

func TestWrittenTargetsFollowATurnedImport(t *testing.T) {
	const build = `load("@rules_dx//%[1]s:defs.bzl", "%[1]s_library")

%[1]s_library(
    name = "one",
    srcs = ["a.%[2]s"],
%[3]s)

%[1]s_library(
    name = "two",
    srcs = ["b.%[2]s"],
%[4]s)
`
	const (
		onOne = "    deps = [\":one\"],\n"
		onTwo = "    deps = [\":two\"],\n"
	)
	t.Setenv(common.EnvDropDeps, "1")
	for _, lang := range []struct{ name, ext, a, b, aNeedsB, bNeedsA string }{
		{"ruby", "rb", "A = 1\n", "B = 1\n", "require_relative \"b\"\n", "require_relative \"a\"\n"},
		{"protobuf", "proto", "syntax = \"proto3\";\n", "syntax = \"proto3\";\n", "syntax = \"proto3\";\nimport \"app/b.proto\";\n", "syntax = \"proto3\";\nimport \"app/a.proto\";\n"},
	} {
		for _, tc := range []struct{ name, a, b, one, two, wantOne, wantTwo string }{
			{name: "from two to one", a: lang.a, b: lang.bNeedsA, one: onTwo, wantTwo: onOne},
			{name: "from one to two", a: lang.aNeedsB, b: lang.b, two: onOne, wantOne: onTwo},
		} {
			t.Run(lang.name+", "+tc.name, func(t *testing.T) {
				checkOneRun(t, lang.name, map[string]string{"a." + lang.ext: tc.a, "b." + lang.ext: tc.b},
					fmt.Sprintf(build, lang.name, lang.ext, tc.one, tc.two), fmt.Sprintf(build, lang.name, lang.ext, tc.wantOne, tc.wantTwo))
			})
		}
	}
}

func TestADroppedErlangDepClosesNoCycle(t *testing.T) {
	const build = `load("@rules_dx//erlang:defs.bzl", "erlang_app", "erlang_test")

erlang_app(
    name = "demo",
    srcs = ["src/demo.erl"],
    visibility = ["//visibility:public"],
)

erlang_app(
    name = "other",
    srcs = ["lib/other.erl"],
    data = [":demo_test"],
)

erlang_test(
    name = "demo_test",
    srcs = [%s],
    app = ":demo",
%s)
`
	checkOneRun(t, "erlang", map[string]string{
		"src/demo.app.src":    "{application, demo, []}.\n",
		"src/demo.erl":        "-module(demo).\n",
		"lib/other.erl":       "-module(other).\n",
		"test/demo_tests.erl": "-module(demo_tests).\n-include_lib(\"eunit/include/eunit.hrl\").\n",
		"test/old.hrl":        "-include_lib(\"other/include/other.hrl\").\n",
	}, fmt.Sprintf(build, "\n        \"test/demo_tests.erl\",\n        \"test/old.hrl\",\n    ", "    deps = [\":other\"],\n"),
		fmt.Sprintf(build, "\"test/demo_tests.erl\"", ""))
}

func TestTargetsOfAMappedKind(t *testing.T) {
	const (
		javaBuild = `# gazelle:map_kind java_library my_java_library //:defs.bzl

load("//:defs.bzl", "my_java_library")

my_java_library(
    name = "one",
    srcs = ["A.java"],
%s)

my_java_library(
    name = "two",
    srcs = ["B.java"],
%s)
`
		erlangBuild = `# gazelle:map_kind erlang_test my_erlang_test //:defs.bzl

load("@rules_dx//erlang:defs.bzl", "erlang_app")
load("//:defs.bzl", "my_erlang_test")

erlang_app(
    name = "demo",
    srcs = ["src/demo.erl"],
    visibility = ["//visibility:public"],
)

erlang_app(
    name = "other",
    srcs = ["lib/other.erl"],
    data = [":demo_test"],
)

my_erlang_test(
    name = "demo_test",
    srcs = [%s],
    app = ":demo",
%s)
`
	)
	erlang := func(files map[string]string) map[string]string {
		maps.Copy(files, map[string]string{
			"src/demo.app.src":    "{application, demo, []}.\n",
			"src/demo.erl":        "-module(demo).\n",
			"lib/other.erl":       "-module(other).\n",
			"test/demo_tests.erl": "-module(demo_tests).\n-include_lib(\"eunit/include/eunit.hrl\").\n",
		})
		return files
	}
	for _, tc := range []struct {
		name, lang  string
		drop        string
		files       map[string]string
		build, want string
	}{
		{
			name: "the import between two libraries turns around", lang: "java", drop: "1",
			files: map[string]string{"A.java": "package demo.a;\n\nimport demo.b.B;\n\npublic class A { B b; }\n", "B.java": "package demo.b;\n\npublic class B {}\n"},
			build: fmt.Sprintf(javaBuild, "", "    deps = [\":one\"],\n"),
			want:  fmt.Sprintf(javaBuild, "    deps = [\":two\"],\n", ""),
		},
		{
			name: "a test keeps the deps written on it", lang: "erlang", files: erlang(map[string]string{}),
			build: fmt.Sprintf(erlangBuild, "\"test/demo_tests.erl\"", "    deps = [\"//lib:extra\"],\n"),
			want:  fmt.Sprintf(erlangBuild, "\"test/demo_tests.erl\"", "    deps = [\"//lib:extra\"],\n"),
		},
		{
			name: "a test loses the dep of a file it no longer lists", lang: "erlang",
			files: erlang(map[string]string{"test/old.hrl": "-include_lib(\"other/include/other.hrl\").\n"}),
			build: fmt.Sprintf(erlangBuild, "\n        \"test/demo_tests.erl\",\n        \"test/old.hrl\",\n    ", "    deps = [\":other\"],\n"),
			want:  fmt.Sprintf(erlangBuild, "\"test/demo_tests.erl\"", ""),
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Setenv(common.EnvDropDeps, tc.drop)
			checkOneRun(t, tc.lang, tc.files, tc.build, tc.want)
		})
	}
}

func TestAnOptionDepWrittenWithoutAColonCountsForACycle(t *testing.T) {
	const build = `%[1]sload("@rules_dx//protobuf:defs.bzl", "protobuf_library")

# keep
%[2]s(
    name = "one",
    srcs = ["a.proto"],
    option_deps = ["app_proto"],
)
`
	const created = `
%s(
    name = "app_proto",
    srcs = ["b.proto"],
    strip_import_prefix = "/",
    visibility = ["//visibility:public"],
)
`
	for kind, directive := range map[string]string{"protobuf_library": "", "my_protobuf_library": "# gazelle:map_kind protobuf_library my_protobuf_library //:defs.bzl\n\n"} {
		t.Run(kind, func(t *testing.T) {
			written := fmt.Sprintf(build, directive, kind)
			files := map[string]string{"a.proto": "syntax = \"proto3\";\n", "b.proto": "syntax = \"proto3\";\nimport \"app/a.proto\";\n"}
			checkOneRun(t, "protobuf", files, written, written+fmt.Sprintf(created, kind),
				"//app:app_proto needs //app:one, but //app:one already depends on //app:app_proto, so dx did not add it: Bazel allows no dependency cycle; put the sources of both in one target, or move what both need to a third")
		})
	}
}

func TestAnAliasOfTheProviderIsTheProvider(t *testing.T) {
	const build = `load("@rules_dx//kotlin:defs.bzl", "kotlin_library")

alias(
    name = "api",
    actual = ":facade",
)

alias(
    name = "facade",
    actual = %s,
)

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
	const listed = "    deps = [\":api\"],\n"
	t.Setenv(common.EnvDropDeps, "1")
	for _, tc := range []struct{ name, actual, want string }{
		{"the provider", `":core"`, listed},
		{"the provider in a select", "select({\n        \"//conditions:default\": \":core\",\n    })", listed},
		{"another target", `":extra"`, "    deps = [\":core\"],\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()["kotlin"], fmt.Sprintf(build, tc.actual, listed), fixture.Step{
				Write: map[string]string{
					"App.kt":   "package demo.ui\n\nimport demo.core.Core\n\nclass App(val core: Core)\n",
					"Core.kt":  "package demo.core\n\nclass Core\n",
					"Extra.kt": "package demo.extra\n\nclass Extra\n",
				},
				Resolved: fmt.Sprintf(build, tc.actual, tc.want),
			})
		})
	}
}

func TestScalaImportsAJavaClass(t *testing.T) {
	scala, java := composedByName()["scala"](), composedByName()["java"]()
	root := t.TempDir()
	cfg := fixture.ResolverConfig(t, nil)
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		if r.Kind() == "java_library" {
			return java
		}
		return scala
	})
	for _, provider := range []struct{ kind, pkg, src, content string }{
		{"java_library", "record", "Writer.java", "package dx.docs;\n\npublic class Writer {}\n"},
		{"scala_library", "model", "Model.scala", "package dx.docs\n\nclass Model\n"},
	} {
		fixture.Write(t, filepath.Join(root, provider.pkg), provider.src, provider.content)
		r := rule.NewRule(provider.kind, provider.pkg)
		r.SetAttr("srcs", []string{provider.src})
		index.AddRule(cfg, r, rule.EmptyFile(filepath.Join(root, provider.pkg, "BUILD.bazel"), provider.pkg))
	}
	index.Finish()
	for imported, want := range map[string]string{"dx.docs.Writer": "//record", "dx.docs.Model": "//model"} {
		r := rule.NewRule("scala_library", "app")
		scala.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{imported}), label.New("", "app", "app"))
		if got := r.AttrStrings("deps"); !slices.Equal(got, []string{want}) {
			t.Errorf("import %s: deps = %q, want %q", imported, got, want)
		}
	}
	fixture.WantRefusals(t, scala, nil)
}
