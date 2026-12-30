package scala

import (
	"context"
	"fmt"
	"maps"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestGeneratePackageLevelLibrary(t *testing.T) {
	regular := []string{"Demo.scala", "Helper.scala", "notes.txt"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/Demo.scala":   "package demo\n\nimport com.example.Widget\n\nclass Demo\n",
		"pkg/demo/Helper.scala": "package demo\n\nimport java.util.List\n\nclass Helper\n",
		"pkg/demo/notes.txt":    "not a source\n",
	}, regular)
	if len(result.Gen) != 1 || len(result.Imports) != 1 {
		t.Fatalf("generated %d rules and %d import sets, want 1 each", len(result.Gen), len(result.Imports))
	}
	lib := result.Gen[0]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Fatalf("library = %s(%s), want scala_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "Demo.scala,Helper.scala" {
		t.Errorf("library srcs = %q, want Demo.scala,Helper.scala", got)
	}
	got := common.MustAs[common.ImportSet](result.Imports[0])
	if strings.Join(got.Names, ",") != "com.example.Widget" {
		t.Errorf("library imports = %+v, want [com.example.Widget]", got.Names)
	}
}

func TestGenerateTestSourcesBecomeTestRules(t *testing.T) {
	regular := []string{"Demo.scala", "DemoTest.scala"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/Demo.scala":     "package demo\n\nclass Demo\n",
		"pkg/demo/DemoTest.scala": "package demo\n\nimport com.example.OnlyByTest\n\nclass DemoTest\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "Demo.scala" {
		t.Errorf("library srcs = %q, want Demo.scala", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]); len(got.Names) != 0 {
		t.Errorf("library imports = %+v, want empty", got.Names)
	}
	test := result.Gen[1]
	if test.Kind() != "scala_test" || test.Name() != "demo_test" {
		t.Errorf("test rule = %s(%s), want scala_test(demo_test)", test.Kind(), test.Name())
	}
	if got := strings.Join(test.AttrStrings("srcs"), ","); got != "DemoTest.scala" {
		t.Errorf("test srcs = %q, want DemoTest.scala", got)
	}
}

func TestGenerateMixedPackagesFail(t *testing.T) {
	regular := []string{"A.scala", "B.scala"}
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/A.scala": "package alpha\n\nclass A\n",
		"pkg/demo/B.scala": "package beta\n\nclass B\n",
	}, regular)
	fixture.WantRefusal(t, got, "scala: pkg/demo: mixed packages alpha, beta in one directory;")
}

func TestGenerateTakesFilesOfTheDefaultPackageWithPackagedOnes(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/A.scala": "package alpha\n\nclass A\n",
		"pkg/demo/B.scala": "class B\n",
	}, []string{"A.scala", "B.scala"})
	if len(result.Gen) != 1 || strings.Join(result.Gen[0].AttrStrings("srcs"), ",") != "A.scala,B.scala" {
		t.Errorf("generated %v, want one library of both files", result.Gen)
	}
}

func TestGenerateLeavesSetsOfACrossProjectToTheLibraryJoiningThem(t *testing.T) {
	files := map[string]string{
		"jvm/src/main/scala/Platform.scala":                   "package seq\n\nclass Platform\n",
		"shared/src/main/scala/seq/Paged.scala":               "package seq\n\nclass Paged extends PagedSpecific\n",
		"shared/src/main/scala-2.13+/seq/PagedSpecific.scala": "package seq\n\ntrait PagedSpecific {\n  def empty: Paged = null\n}\n",
	}
	if result := fixture.GenerateAt(t, NewLanguage(), "shared/src/main", files, nil); len(result.Gen) != 0 {
		t.Errorf("shared/src/main generated %v, want none", result.Gen)
	}
}

func TestGenerateTellsTestsByContentOutsideMaven(t *testing.T) {
	const base = "shared/src/test/scala/demo/"
	files := map[string]string{
		base + "Base.scala":     "package demo\n\nabstract class Base extends org.junit.TestCase {\n  @org.junit.Test def shared(): Unit = ()\n}\n",
		base + "Helper.scala":   "package demo\n\nobject Helper\n",
		base + "gh29.scala":     "package demo\n\nclass gh29 extends Base {\n  @org.junit.Test def reproduces(): Unit = ()\n}\n",
		base + "Fixtures.scala": "package demo\n\nclass Fixtures {\n  @org.junit.Test def reused(): Unit = ()\n}\n",
		base + "UseTest.scala":  "package demo\n\nclass UseTest extends Fixtures {\n  @org.junit.Test def uses(): Unit = ()\n}\n",
	}
	sources := []string{"Base.scala", "Fixtures.scala", "Helper.scala", "UseTest.scala", "gh29.scala"}
	for _, tc := range []struct {
		name, pom, library, tests string
		skipped                   int
	}{
		{"sbt", "", "Base.scala,Fixtures.scala,Helper.scala", "UseTest.scala,gh29.scala", 0},
		{"Maven", "shared/pom.xml", "Base.scala,Fixtures.scala,Helper.scala,gh29.scala", "UseTest.scala", 2},
	} {
		t.Run(tc.name, func(t *testing.T) {
			common.TakeSkippedFiles()
			tree := maps.Clone(files)
			if tc.pom != "" {
				tree[tc.pom] = "<project/>\n"
			}
			var libraries, tests []string
			for _, r := range fixture.GenerateAt(t, NewLanguage(), strings.TrimSuffix(base, "/"), tree, sources).Gen {
				if r.Kind() == LibraryKind {
					libraries = append(libraries, r.AttrStrings("srcs")...)
				} else {
					tests = append(tests, r.AttrStrings("srcs")...)
				}
			}
			slices.Sort(tests)
			if got := strings.Join(libraries, ","); got != tc.library {
				t.Errorf("libraries take %s, want %s", got, tc.library)
			}
			if got := strings.Join(tests, ","); got != tc.tests {
				t.Errorf("tests run %s, want %s", got, tc.tests)
			}
			if got := common.TakeSkippedFiles(); len(got) != tc.skipped {
				t.Errorf("reported %+v, want %d files", got, tc.skipped)
			}
		})
	}
}

func TestGenerateDropsTheTestOfARemovedFileNamedByContent(t *testing.T) {
	const source = "package demo\n\nclass gh29 {\n  @org.junit.Test def reproduces(): Unit = ()\n}\n"
	fixture.RerunAt(t, NewLanguage, "src/test/scala/demo", "",
		fixture.Step{Write: map[string]string{"gh29.scala": source}, Want: map[string]string{"gh29.srcs": `["gh29.scala"]`}},
		fixture.Step{Remove: []string{"gh29.scala"}, Want: map[string]string{"gh29": ""}},
	)
}

func TestGenerateMainFollowsSources(t *testing.T) {
	fixture.RerunAt(t, NewLanguage, "src/main/scala/pkg/demo", "",
		fixture.Step{Write: map[string]string{"Main.scala": "package demo\n\nobject Main {\n  def main(args: Array[String]): Unit = {}\n}\n"}, Want: map[string]string{"demo.srcs": `["Main.scala"]`, "Main": BinaryKind, "Main.main_class": `"demo.Main"`, "Main.runtime_deps": `[":demo"]`, "Main.srcs": ""}},
		fixture.Step{Write: map[string]string{"Main.scala": "package moved\n\nobject Main extends App\n"}, Want: map[string]string{"Main.main_class": `"moved.Main"`}},
		fixture.Step{Remove: []string{"Main.scala"}, Want: map[string]string{"demo": "", "Main": ""}},
	)
}

func TestGenerateMainKeepsHandwrittenBinaries(t *testing.T) {
	const main = "package demo\n\nobject Main {\n  def main(args: Array[String]): Unit = {}\n}\n"
	for _, tc := range []struct{ name, build, srcs string }{
		{"with sources", "scala_binary(\n    name = \"cli\",\n    srcs = [\"Main.scala\"],\n    main_class = \"demo.Main\",\n)\n", `["Demo.scala"]`},
		{"of a class", "scala_binary(\n    name = \"cli\",\n    main_class = \"demo.Main\",\n    runtime_deps = [\":demo\"],\n)\n", `["Demo.scala","Main.scala"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			merged := fixture.RerunAt(t, NewLanguage, "src/main/scala/pkg/demo", tc.build,
				fixture.Step{Write: map[string]string{"Demo.scala": "package demo\n\nclass Demo\n", "Main.scala": main}, Want: map[string]string{"demo.srcs": tc.srcs, "Main": ""}},
			)
			if got := string(merged.Format()); !strings.Contains(got, tc.build) {
				t.Errorf("the handwritten binary changed in\n%s", got)
			}
		})
	}
}

func TestImportsIndexLibrarySources(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(LibraryKind, "demo")
	lib.SetAttr("srcs", []string{"Demo.scala", "Helper.scala", "DemoTest.scala", "notes.txt"})
	imports := lang.Imports(&config.Config{}, lib, nil)
	if len(imports) != 3 || imports[0].Lang != languageName || imports[0].Imp != "Demo" || imports[1].Imp != "Helper" || imports[2].Imp != "DemoTest" {
		t.Errorf("imports = %+v, want Demo+Helper+DemoTest identities", imports)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule("filegroup", "demo"), nil); got != nil {
		t.Errorf("other-kind imports = %+v, want nil", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(LibraryKind, "empty"), nil); got != nil {
		t.Errorf("srcless imports = %+v, want nil", got)
	}
}

func TestResolveSkipsStdlibImports(t *testing.T) {
	lang := common.MustAs[*common.SingleLang](NewLanguage())
	fixture.ResolveImports(t, lang, LibraryKind, "", nil, "scala.util.List")
	if lang.Failed() {
		t.Fatal("a stdlib import was reported")
	}
}

func TestGenerateRootPackage(t *testing.T) {
	fixture.CheckRootLibrary(t, NewLanguage(), LibraryKind, map[string]string{"Lib.scala": "package lib\n\nclass Lib\n"}, "Lib.scala")
}

func resolveImports(t *testing.T, directives string, srcs map[string]string, imports ...string) (*rule.Rule, *common.SingleLang) {
	t.Helper()
	lang := common.MustAs[*common.SingleLang](NewLanguage())
	return fixture.ResolveImports(t, lang, LibraryKind, directives, srcs, imports...), lang
}

func TestResolveExternalImportNeedsAMapping(t *testing.T) {
	r, lang := resolveImports(t, "# gazelle:resolve scala cats.effect.IO //third_party:ext\n", nil, "cats.effect.IO")
	if lang.Failed() {
		t.Fatal("a mapped external import was reported")
	}
	if got := r.AttrStrings("deps"); len(got) != 1 || got[0] != "//third_party:ext" {
		t.Fatalf("deps = %v", got)
	}
	r, lang = resolveImports(t, "", nil, "cats.effect.IO")
	if !lang.Failed() {
		t.Fatal("an unmapped external import was not reported")
	}
	if got := r.AttrStrings("deps"); len(got) != 0 {
		t.Fatalf("deps = %v", got)
	}
	lang.AfterResolvingDeps(context.Background())
	msg := strings.Join(common.Messages(common.Errors.Take()), "\n")
	if !strings.Contains(msg, "# gazelle:resolve mapping on the qualified import or its package") || !strings.Contains(msg, "cats.effect.IO") {
		t.Fatalf("errors = %q, want the qualified name and the unresolved hint", msg)
	}
}

func TestBareNameIgnoreNoLongerMatches(t *testing.T) {
	r, lang := resolveImports(t, "# gazelle:dx_ignore_import scala Widget\n", nil, "com.example.Widget")
	if !lang.Failed() {
		t.Fatal("a bare-name ignore still covered the qualified import")
	}
	if got := r.AttrStrings("deps"); len(got) != 0 {
		t.Fatalf("deps = %v", got)
	}
	lang.AfterResolvingDeps(context.Background())
	msg := strings.Join(common.Messages(common.Errors.Take()), "\n")
	if !strings.Contains(msg, `unresolved import "com.example.Widget"`) || !strings.Contains(msg, "stale # gazelle:dx_ignore_import scala Widget") {
		t.Fatalf("errors = %q, want the unresolved import and the stale ignore", msg)
	}
}

func TestResolveQualifiedImportFindsLocalClass(t *testing.T) {
	r, lang := resolveImports(t, "", map[string]string{"greeter/Greeter.scala": "package com.example\n\nclass Greeter\n"}, "com.example.Greeter")
	if lang.Failed() {
		t.Fatal("a local class import was reported")
	}
	if got := r.AttrStrings("deps"); len(got) != 1 || got[0] != "//greeter" {
		t.Fatalf("deps = %v", got)
	}
	r, lang = resolveImports(t, "", map[string]string{"other/Greeter.scala": "package com.other\n\nclass Greeter\n"}, "com.example.Greeter")
	if !lang.Failed() || len(r.AttrStrings("deps")) != 0 {
		t.Fatalf("a same-named class in another package bound: deps = %v", r.AttrStrings("deps"))
	}
}

func TestTopLevelFunctionResolvesToPackage(t *testing.T) {
	srcs := map[string]string{
		"util/Strings.scala":     "package com.example.util\n\ndef shout(s: String): String = s\n",
		"grades/BuildInfo.scala": "package grades\n\nobject BuildInfo\ndef shout(s: String): String = s\n",
	}
	for _, imp := range []string{"com.example.util.shout", "com.example.util.*", "com.example.util.Other"} {
		r, lang := resolveImports(t, "", srcs, imp)
		if lang.Failed() {
			t.Fatalf("%s was reported", imp)
		}
		if got := r.AttrStrings("deps"); len(got) != 1 || got[0] != "//util" {
			t.Fatalf("%s: deps = %v, want //util", imp, got)
		}
	}
	r, lang := resolveImports(t, "", srcs, "grades.BuildInfo")
	if lang.Failed() || strings.Join(r.AttrStrings("deps"), ",") != "//grades" {
		t.Fatalf("grades.BuildInfo: deps = %v", r.AttrStrings("deps"))
	}
	r, lang = resolveImports(t, "", srcs, "grades.whisper")
	if !lang.Failed() || len(r.AttrStrings("deps")) != 0 {
		t.Fatalf("grades.whisper: deps = %v", r.AttrStrings("deps"))
	}
}

func TestPackageObjectBelongsToItsFolder(t *testing.T) {
	object := "package app.core\n\nimport scala.util.Try\n\npackage object demo {\n  type Session = String\n  def open(): Session = \"\"\n}\n"
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/package.scala": object,
		"pkg/demo/Account.scala": "package app.core.demo\n\ncase class Account(name: String)\n",
	}, []string{"Account.scala", "package.scala"})
	if len(result.Gen) != 1 || strings.Join(result.Gen[0].AttrStrings("srcs"), ",") != "Account.scala,package.scala" {
		t.Fatalf("generated %v, want one library of both files", result.Gen)
	}
	for _, imp := range []string{"app.core.demo.*", "app.core.demo.Session", "app.core.demo.open"} {
		r, lang := resolveImports(t, "", map[string]string{"pkg/demo/package.scala": object}, imp)
		if got := strings.Join(r.AttrStrings("deps"), ","); lang.Failed() || got != "//pkg/demo" {
			t.Errorf("%s: deps = %q, want //pkg/demo; errors = %v", imp, got, lang.Errors())
		}
	}
}

func TestPackageObjectElsewhereKeepsItsClause(t *testing.T) {
	for _, src := range []string{
		"package demo\npackage object util {\n}\n",
		"package lib\npackage object demo {\n}\nclass Extra\n",
	} {
		got := fixture.Refuse(t, NewLanguage(), map[string]string{"pkg/demo/package.scala": src, "pkg/demo/A.scala": "package other\n\nclass A\n"}, []string{"A.scala", "package.scala"})
		want := strings.Fields(src)[1]
		fixture.WantRefusal(t, got, "scala: pkg/demo: mixed packages "+strings.Join(slices.Sorted(slices.Values([]string{want, "other"})), ", ")+" in one directory;")
	}
}

func resolveSource(t *testing.T, pkg, directives string, srcs map[string]string, source string) (string, []string) {
	t.Helper()
	lang := common.MustAs[*common.SingleLang](NewLanguage())
	parsed := Parse([]byte(source))
	r := fixture.ResolveSet(t, lang, LibraryKind, pkg, directives, srcs, common.ImportSet{Names: parsed.Imports, ImportScope: parsed.ImportScope})
	return strings.Join(r.AttrStrings("deps"), " "), lang.Errors()
}

func checkResolved(t *testing.T, deps string, errs []string, wantDeps, wantErr string) {
	t.Helper()
	if deps != wantDeps {
		t.Errorf("deps = %q, want %q", deps, wantDeps)
	}
	if wantErr == "" && len(errs) > 0 || wantErr != "" && (len(errs) != 1 || !strings.Contains(errs[0], wantErr)) {
		t.Errorf("errors = %q, want %q", errs, wantErr)
	}
}

func TestResolveImportsOfDefinitions(t *testing.T) {
	const other = "package com.acme\n\nclass Unrelated\n"
	for _, tc := range []struct{ name, definition, imported string }{
		{"object", "object Kinds", "com.acme.Kinds._"},
		{"case class", "case class Kinds(n: Int)", "com.acme.Kinds"},
		{"trait", "sealed trait Kinds", "com.acme.Kinds"},
		{"enum", "enum Kinds { case A }", "com.acme.Kinds.A"},
		{"type", "type Kinds = Int", "com.acme.Kinds"},
		{"function", "def kinds(n: Int): Int = n", "com.acme.kinds"},
		{"value", "val kinds = 1", "com.acme.kinds"},
		{"given", "given kinds: Ordering[Kinds] = ???", "com.acme.kinds"},
		{"extension", "extension (n: Int) def kinds: Int = n", "com.acme.kinds"},
		{"package block", "package inner { object Kinds }", "com.acme.inner.Kinds"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			srcs := map[string]string{"defs/All.scala": "package com.acme\n\n" + tc.definition + "\n", "other/Other.scala": other}
			deps, errs := resolveSource(t, "consumer", "", srcs, "package demo\n\nimport "+tc.imported+"\n")
			checkResolved(t, deps, errs, "//defs", "")
		})
	}
}

func TestResolveRelativeImports(t *testing.T) {
	srcs := map[string]string{
		"acme/util/Strings.scala": "package com.acme.util\n\nobject Strings\n",
		"acme/app/All.scala":      "package com.acme.app\n\nobject Kinds\n",
		"acme/Acme.scala":         "package com.acme\n\nobject Root\n",
		"abs/Client.scala":        "package util\n\nclass Client\n",
	}
	for _, tc := range []struct{ name, directives, source, deps, err string }{
		{"own package", "", "package com.acme.app\nimport Kinds._\n", "//acme/app", ""},
		{"enclosing clause", "", "package com.acme\npackage app\nimport util.Strings\n", "//acme/util", ""},
		{"enclosing block", "", "package com.acme {\n package app {\n  import util.Strings\n }\n}\n", "//acme/util", ""},
		{"one clause opens one package", "", "package com.acme.app\nimport Root._\n", "", `unresolved import "Root.*"`},
		{"enclosing before absolute", "", "package com.acme\nimport util._\n", "//acme/util", ""},
		{"absolute", "", "package com.other\nimport util.Client\n", "//abs", ""},
		{"rooted", "", "package com.acme\nimport _root_.util.Client\n", "//abs", ""},
		{"rooted is not relative", "", "package com.acme\nimport _root_.Root._\n", "", `unresolved import "Root.*"`},
		{"rooted and relative", "", "package com.acme\nimport util._\nimport _root_.util._\n", "//abs //acme/util", ""},
		{"directive", "# gazelle:resolve scala util.Strings //third_party:strings\n", "package com.acme\nimport util.Strings\n", "//third_party:strings", ""},
		{"unknown object", "", "package com.acme.app\nimport Missing._\n", "", `unresolved import "Missing.*"`},
		{"unknown member path", "", "package com.acme.app\nimport Missing.Inner\n", "", `unresolved import "Missing.Inner"`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			deps, errs := resolveSource(t, "consumer", tc.directives, srcs, tc.source)
			checkResolved(t, deps, errs, tc.deps, tc.err)
		})
	}
}

func TestResolveImportsThroughAnImport(t *testing.T) {
	srcs := map[string]string{
		"acme/util/Strings.scala": "package com.acme.util\n\nobject Strings\n",
		"acme/app/All.scala":      "package com.acme.app\n\nobject Kinds { val inner = 1 }\n\nobject names { object inner }\n",
	}
	for _, tc := range []struct{ name, source, deps, err string }{
		{"object", "import com.acme.app.Kinds\nimport Kinds._\n", "//acme/app", ""},
		{"value of an object", "import com.acme.app.Kinds.inner\nimport inner.deep._\n", "//acme/app", ""},
		{"rename", "import com.acme.{util => u}\nimport u.Strings\n", "//acme/util", ""},
		{"value in a lowercase object", "import com.acme.app.names\nimport names.inner.deep._\n", "//acme/app", ""},
		{"unknown", "import com.missing.Kinds\nimport Kinds._\n", "", `unresolved import "com.missing.Kinds"`},
		{"unknown in an own package", "import com.acme.util\nimport util.Missing.x\nimport util.missing.Kinds\n", "//acme/util", `unresolved import "com.acme.util.missing.Kinds"`},
		{"unknown after a chain", "import com.missing.kinds\nimport kinds.inner\nimport inner.deep\n", "", `unresolved import "com.missing.kinds"`},
		{"library below a standard package", "import scala.util\nimport util.parsing.combinator._\n", "", `unresolved import "scala.util.parsing.combinator.*"`},
		{"library below a relative package", "import util.parsing\nimport parsing.combinator._\n", "", `unresolved import "util.parsing"`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			deps, errs := resolveSource(t, "consumer", "", srcs, "package demo\n"+tc.source)
			checkResolved(t, deps, errs, tc.deps, tc.err)
		})
	}
}

func TestResolveImportsInScalaPackage(t *testing.T) {
	for _, tc := range []struct{ name, source, err string }{
		{"class", "import collection.Seq\n", ""},
		{"package", "import collection.mutable\n", ""},
		{"wildcard", "import concurrent.duration._\n", ""},
		{"nested package", "import collection.mutable.ListBuffer\n", ""},
		{"alias of the package object", "import Ordering.Int\n", ""},
		{"function", "import math.max\n", ""},
		{"language feature", "import language.implicitConversions\n", ""},
		{"rooted", "import _root_.collection.Seq\n", `unresolved import "collection.Seq"`},
		{"unknown class", "import util.Strings\n", `unresolved import "util.Strings"`},
		{"unknown object", "import Missing._\n", `unresolved import "Missing.*"`},
		{"another root package", "import io.circe\n", `unresolved import "io.circe"`},
		{"a class of another root package", "import io.circe.Json\n", `unresolved import "io.circe.Json"`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			deps, errs := resolveSource(t, "consumer", "", nil, "package demo\n"+tc.source)
			checkResolved(t, deps, errs, "", tc.err)
		})
	}
}

func TestAWrittenLibraryWithARelativeImport(t *testing.T) {
	const build = `load("@rules_dx//scala:defs.bzl", "scala_library")

scala_library(
    name = "core",
    srcs = ["Core.scala"],
)

scala_library(
    name = "ui",
    srcs = ["App.scala"],
%s)
`
	fixture.Rerun(t, NewLanguage, fmt.Sprintf(build, ""), fixture.Step{
		Write: map[string]string{
			"Core.scala": "package com.acme.core\n\nclass Core\n",
			"App.scala":  "package com.acme\npackage ui\n\nimport core.Core\n\nclass App(core: Core)\n",
		},
		Resolved: fmt.Sprintf(build, "    deps = [\":core\"],\n"),
	})
}

func TestResolveSourceSets(t *testing.T) {
	const source = "package com.acme\n\nobject Platform\n"
	all := []string{"lib/js/src/main", "lib/jvm/src/main", "lib/native/src/main", "lib/shared/src/main"}
	for _, tc := range []struct {
		name, from string
		in         []string
		deps, err  string
	}{
		{"jvm", "lib/jvm/src/test", all, "//lib/jvm/src/main //lib/shared/src/main", ""},
		{"shared", "lib/shared/src/test", all, "//lib/jvm/src/main //lib/shared/src/main", ""},
		{"no cross project", "app", all, "//lib/jvm/src/main //lib/shared/src/main", ""},
		{"shared library itself", "lib/shared/src/main", all, "", ""},
		{"platform library itself", "lib/jvm/src/main", all, "//lib/shared/src/main", ""},
		{"only platforms", "lib/shared/src/test", all[:3], "//lib/jvm/src/main", ""},
		{"two shared libraries", "app", append([]string{"lib/shared/src/other"}, all...), "", "ambiguous import"},
		{"two projects", "app", []string{"one/shared/src/main", "two/jvm/src/main"}, "", "ambiguous import"},
		{"unrelated folders", "app", []string{"js/lib", "jvm/lib"}, "", "ambiguous import"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			srcs := make(map[string]string)
			for _, dir := range tc.in {
				srcs[dir+"/Platform.scala"] = source
			}
			deps, errs := resolveSource(t, tc.from, "", srcs, "package demo\nimport com.acme._\n")
			checkResolved(t, strings.ReplaceAll(deps, ":main", ""), errs, tc.deps, tc.err)
		})
	}
}

func TestLeftOut(t *testing.T) {
	for _, tc := range []struct {
		name, module, rel string
		folders           []string
		want              bool
	}{
		{"js beside shared", "", "lib/js/src/main/scala", []string{"lib/shared/src"}, true},
		{"native beside jvm", "", "lib/native/src/test/scala/a", []string{"lib/jvm/src"}, true},
		{"js at the root", "", "js/src/main/scala", []string{"shared/src"}, true},
		{"js without other platforms", "", "lib/js/src/main/scala", []string{"lib/core/src"}, false},
		{"jvm", "", "lib/jvm/src/main/scala", []string{"lib/shared/src"}, false},
		{"folder without a version", "", "src/main/scala", nil, false},
		{"other version", "", "src/main/scala-2.12/a", nil, true},
		{"next major version", "", "src/main/scala-3", nil, true},
		{"same version", "", "src/main/scala-2.13", nil, false},
		{"same major version", "", "src/main/scala-2", nil, false},
		{"from an older version", "", "src/main/scala-2.12+", nil, false},
		{"from a newer version", "", "src/main/scala-3+", nil, true},
		{"up to an older version", "", "src/main/scala-2.12-", nil, true},
		{"up to the same version", "", "src/main/scala-2.13-", nil, false},
		{"up to the same version beside from it", "", "src/main/scala-2.13-", []string{"src/main/scala-2.13+"}, true},
		{"from the same version beside up to it", "", "src/main/scala-2.13+", []string{"src/main/scala-2.13-"}, false},
		{"up to a newer version beside from it", "2.12.21", "src/main/scala-2.13-", []string{"src/main/scala-2.13+"}, false},
		{"up to the same version beside another range", "", "src/main/scala-2.13-", []string{"src/main/scala-3+"}, false},
		{"not a version", "", "src/main/scala-jvm", nil, false},
		{"not a source root", "", "tools/scala-3", nil, false},
		{"version of the module", "3.3.9", "src/main/scala-3", nil, false},
		{"old version of the module", "3.3.9", "src/main/scala-2.13", nil, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			for _, folder := range append(tc.folders, tc.rel) {
				fixture.Write(t, root, folder+"/A.scala", "package a\n")
			}
			module := "bazel_dep(name = \"rules_dx\")\n"
			if tc.module != "" {
				module += fmt.Sprintf("scala = use_extension(\"@rules_dx//scala:extensions.bzl\", \"scala\")\nscala.toolchain(scala_version = %q)\n", tc.module)
			}
			fixture.Write(t, root, "MODULE.bazel", module)
			cfg := config.New()
			cfg.RepoRoot = root
			if got := leftOut(cfg, tc.rel); got != tc.want {
				t.Errorf("leftOut(%s) = %t, want %t", tc.rel, got, tc.want)
			}
		})
	}
}

func TestExternalPrefixDoesNotBindLocalParent(t *testing.T) {
	srcs := map[string]string{"acme/Core.scala": "package com.acme\n\nclass Core\n"}
	r, lang := resolveImports(t, "", srcs, "com.acme.lib.Client")
	if !lang.Failed() || len(r.AttrStrings("deps")) != 0 {
		t.Fatalf("an external import bound to the local parent package: deps = %v", r.AttrStrings("deps"))
	}
	r, lang = resolveImports(t, "# gazelle:resolve scala com.acme.lib //third_party:lib\n", srcs, "com.acme.lib.Client", "com.acme.Core")
	if lang.Failed() || strings.Join(r.AttrStrings("deps"), ",") != "//acme,//third_party:lib" {
		t.Fatalf("deps = %v", r.AttrStrings("deps"))
	}
}

func TestGenerateKeepsMappedStdLibLookalike(t *testing.T) {
	files := map[string]string{"pkg/demo/Demo.scala": "package demo\nimport scala.xml.Elem\n"}
	root := t.TempDir()
	for name, content := range files {
		fixture.Write(t, root, name, content)
	}
	cfg := fixture.ResolverConfig(t, fixture.DirectivesFile(t, "# gazelle:resolve scala scala.xml.Elem //third_party:test\n").Directives)
	cfg.RepoRoot = root
	result := NewLanguage().GenerateRules(language.GenerateArgs{Config: cfg, Dir: filepath.Join(root, "pkg", "demo"), Rel: "pkg/demo", RegularFiles: []string{"Demo.scala"}})
	got, _ := common.UnwrapImportSet(result.Imports[0])
	if len(got) != 1 || got[0] != "scala.xml.Elem" {
		t.Fatalf("imports = %v, want scala.xml.Elem", got)
	}
}

func TestResolveMavenInstall(t *testing.T) {
	fixture.CheckMavenInstall(t, NewLanguage, LibraryKind)
}
