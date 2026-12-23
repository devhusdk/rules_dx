package scala

import (
	"context"
	"path/filepath"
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

func TestGenerateMainFollowsSources(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "",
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
			merged := fixture.Rerun(t, NewLanguage, tc.build,
				fixture.Step{Write: map[string]string{"Demo.scala": "package demo\n\nclass Demo\n", "Main.scala": main}, Want: map[string]string{"demo.srcs": tc.srcs, "Main": ""}},
			)
			if got := string(merged.Format()); !strings.Contains(got, tc.build) {
				t.Errorf("the handwritten binary changed in\n%s", got)
			}
		})
	}
}

func TestImportsIndexNonTestSources(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(LibraryKind, "demo")
	lib.SetAttr("srcs", []string{"Demo.scala", "Helper.scala", "DemoTest.scala", "notes.txt"})
	imports := lang.Imports(&config.Config{}, lib, nil)
	if len(imports) != 2 || imports[0].Lang != languageName || imports[0].Imp != "Demo" || imports[1].Imp != "Helper" {
		t.Errorf("imports = %+v, want Demo+Helper identities", imports)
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
	r, lang = resolveImports(t, "", srcs, "grades.shout")
	if !lang.Failed() || len(r.AttrStrings("deps")) != 0 {
		t.Fatalf("grades.shout: deps = %v", r.AttrStrings("deps"))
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
