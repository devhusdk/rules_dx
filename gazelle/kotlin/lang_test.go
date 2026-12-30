package kotlin

import (
	"context"
	"fmt"
	"os"
	"path"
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
	regular := []string{"Demo.kt", "Helper.kt", "notes.txt", "DemoTest.kt"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/Demo.kt":     "package demo\n\nimport com.example.Widget\n\nclass Demo\n",
		"pkg/demo/Helper.kt":   "package demo\n\nimport java.util.List\n\nclass Helper\n",
		"pkg/demo/notes.txt":   "not a source\n",
		"pkg/demo/DemoTest.kt": "package demo\n\nclass DemoTest\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	lib := result.Gen[0]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Fatalf("library = %s(%s), want kotlin_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "Demo.kt,Helper.kt" {
		t.Errorf("library srcs = %q, want Demo.kt,Helper.kt", got)
	}
	got := common.MustAs[common.ImportSet](result.Imports[0])
	if strings.Join(got.Names, ",") != "com.example.Widget" {
		t.Errorf("library imports = %+v, want [com.example.Widget]", got.Names)
	}
}

func TestGenerateTestTarget(t *testing.T) {
	regular := []string{"Demo.kt", "DemoTest.kt"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/Demo.kt":     "package demo\n\nclass Demo\n",
		"pkg/demo/DemoTest.kt": "package demo\n\nimport com.example.OnlyByTest\n\nclass DemoTest\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "Demo.kt" {
		t.Errorf("library srcs = %q, want Demo.kt", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]); len(got.Names) != 0 {
		t.Errorf("library imports = %+v, want empty", got.Names)
	}
	test := result.Gen[1]
	if test.Kind() != TestKind || test.Name() != "demo_test" {
		t.Fatalf("test = %s(%s), want kotlin_test(demo_test)", test.Kind(), test.Name())
	}
	if got := test.AttrString("test_class"); got != "demo.DemoTest" {
		t.Errorf("test_class = %q, want demo.DemoTest", got)
	}
	if got := strings.Join(test.AttrStrings("deps"), ","); got != ":demo" {
		t.Errorf("test deps = %q, want :demo", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[1]); strings.Join(got.Names, ",") != "com.example.OnlyByTest" {
		t.Errorf("test imports = %+v, want [com.example.OnlyByTest]", got.Names)
	}
}

func TestTestTargetName(t *testing.T) {
	if got, err := TestTargetName("InvoiceReaderTest.kt"); err != nil || got != "invoice_reader_test" {
		t.Errorf("TestTargetName = %q, %v", got, err)
	}
}

func TestGenerateMixedPackagesFail(t *testing.T) {
	regular := []string{"A.kt", "B.kt"}
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/A.kt": "package alpha\n\nclass A\n",
		"pkg/demo/B.kt": "package beta\n\nclass B\n",
	}, regular)
	fixture.WantRefusal(t, got, "kotlin: pkg/demo: mixed packages alpha, beta in one directory;")
}

func TestGenerateMainKeepsHandwrittenBinary(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/Demo.kt", "package demo\n\nclass Demo\n")
	fixture.Write(t, root, "pkg/demo/Main.kt", "package demo\n\nobject Main {\n  @JvmStatic fun main(args: Array<String>) {}\n}\n")
	existing := rule.EmptyFile("BUILD.bazel", "")
	bin := rule.NewRule("kotlin_binary", "cli")
	bin.SetAttr("srcs", []string{"Main.kt"})
	bin.Insert(existing)
	existing.Sync()
	lang := NewLanguage()
	result := lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"Demo.kt", "Main.kt"},
		File:         existing,
	})
	created := fixture.Created(t, lang, existing, result)
	if len(created) != 1 || created[0].Kind() != LibraryKind {
		t.Fatalf("generated %d rules, want only the library", len(created))
	}
	if got := created[0].AttrStrings("srcs"); strings.Join(got, ",") != "Demo.kt" {
		t.Errorf("srcs = %v, want only Demo.kt", got)
	}
	if len(result.Empty) != 0 {
		t.Errorf("swept %d rules, want the handwritten binary kept", len(result.Empty))
	}
}

func TestGenerateMainFollowsSources(t *testing.T) {
	const object = "package demo\n\nobject Main {\n  @JvmStatic fun main(args: Array<String>) {}\n}\n"
	fixture.RerunAt(t, NewLanguage, "src/test/kotlin/pkg/demo", "",
		fixture.Step{Write: map[string]string{"Main.kt": "package demo\n\nfun main() {}\n"}, Want: map[string]string{"demo.srcs": `["Main.kt"]`, "Main": BinaryKind, "Main.main_class": `"demo.MainKt"`, "Main.runtime_deps": `[":demo"]`, "Main.srcs": ""}},
		fixture.Step{Write: map[string]string{"Main.kt": object}, Want: map[string]string{"Main.main_class": `"demo.Main"`, "Main_bin": ""}},
		fixture.Step{Write: map[string]string{"Main.kt": strings.Replace(object, "demo", "moved", 1)}, Want: map[string]string{"Main.main_class": `"moved.Main"`}},
		fixture.Step{Remove: []string{"Main.kt"}, Want: map[string]string{"demo": "", "Main": ""}},
	)
}

func TestGenerateMainInFileWithoutStem(t *testing.T) {
	fixture.RerunAt(t, NewLanguage, "src/test/kotlin/pkg/demo", "",
		fixture.Step{Write: map[string]string{".kt": "package demo\n\nfun main() {}\n"}, Want: map[string]string{"demo.srcs": `[".kt"]`, "_bin": BinaryKind, "_bin.main_class": `"demo._Kt"`}},
		fixture.Step{Remove: []string{".kt"}, Want: map[string]string{"demo": "", "_bin": ""}},
	)
}

func TestGenerateMainKeepsHandwrittenClassBinary(t *testing.T) {
	const build = "kotlin_binary(\n    name = \"cli\",\n    main_class = \"demo.MainKt\",\n    runtime_deps = [\":demo\"],\n)\n"
	merged := fixture.RerunAt(t, NewLanguage, "src/test/kotlin/pkg/demo", build,
		fixture.Step{Write: map[string]string{"Main.kt": "package demo\n\nfun main() {}\n"}, Want: map[string]string{"demo.srcs": `["Main.kt"]`, "Main": ""}},
		fixture.Step{Write: map[string]string{"Other.kt": "package demo\n\nclass Other\n"}, Remove: []string{"Main.kt"}, Want: map[string]string{"demo.srcs": `["Other.kt"]`}},
	)
	if got := string(merged.Format()); !strings.Contains(got, build) {
		t.Errorf("the handwritten binary changed in\n%s", got)
	}
}

func TestImportsIndexLibrarySources(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(LibraryKind, "demo")
	lib.SetAttr("srcs", []string{"Demo.kt", "Helper.kt", "DemoTest.kt", "notes.txt"})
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
	fixture.ResolveImports(t, lang, LibraryKind, "", nil, "java.util.List")
	if lang.Failed() {
		t.Fatal("a stdlib import was reported")
	}
}

func TestGenerateRootPackage(t *testing.T) {
	fixture.CheckRootLibrary(t, NewLanguage(), LibraryKind, map[string]string{"Lib.kt": "package lib\n\nclass Lib\n"}, "Lib.kt")
}

func TestGenerateBOMDoesNotMixPackages(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/A.kt": "\xEF\xBB\xBFpackage app\n\nclass A\n",
		"pkg/demo/B.kt": "package app\n\nclass B\n",
	}, []string{"A.kt", "B.kt"})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
}

func resolveImports(t *testing.T, directives string, srcs map[string]string, imports ...string) (*rule.Rule, *common.SingleLang) {
	t.Helper()
	lang := common.MustAs[*common.SingleLang](NewLanguage())
	return fixture.ResolveImports(t, lang, LibraryKind, directives, srcs, imports...), lang
}

func TestResolveExternalImportNeedsAMapping(t *testing.T) {
	r, lang := resolveImports(t, "# gazelle:resolve kotlin kotlinx.coroutines.runBlocking //third_party:ext\n", nil, "kotlinx.coroutines.runBlocking")
	if lang.Failed() {
		t.Fatal("a mapped external import was reported")
	}
	if got := r.AttrStrings("deps"); len(got) != 1 || got[0] != "//third_party:ext" {
		t.Fatalf("deps = %v", got)
	}
	r, lang = resolveImports(t, "", nil, "kotlinx.coroutines.runBlocking")
	if !lang.Failed() {
		t.Fatal("an unmapped external import was not reported")
	}
	if got := r.AttrStrings("deps"); len(got) != 0 {
		t.Fatalf("deps = %v", got)
	}
	lang.AfterResolvingDeps(context.Background())
	msg := strings.Join(common.Messages(common.Errors.Take()), "\n")
	if !strings.Contains(msg, "# gazelle:resolve mapping on the qualified import or its package") || !strings.Contains(msg, "kotlinx.coroutines.runBlocking") {
		t.Fatalf("errors = %q, want the qualified name and the unresolved hint", msg)
	}
}

func TestBareNameIgnoreNoLongerMatches(t *testing.T) {
	r, lang := resolveImports(t, "# gazelle:dx_ignore_import kotlin Widget\n", nil, "com.example.Widget")
	if !lang.Failed() {
		t.Fatal("a bare-name ignore still covered the qualified import")
	}
	if got := r.AttrStrings("deps"); len(got) != 0 {
		t.Fatalf("deps = %v", got)
	}
	lang.AfterResolvingDeps(context.Background())
	msg := strings.Join(common.Messages(common.Errors.Take()), "\n")
	if !strings.Contains(msg, `unresolved import "com.example.Widget"`) || !strings.Contains(msg, "stale # gazelle:dx_ignore_import kotlin Widget") {
		t.Fatalf("errors = %q, want the unresolved import and the stale ignore", msg)
	}
}

func TestResolveQualifiedImportFindsLocalClass(t *testing.T) {
	r, lang := resolveImports(t, "", map[string]string{"greeter/Greeter.kt": "package com.example\n\nclass Greeter\n"}, "com.example.Greeter")
	if lang.Failed() {
		t.Fatal("a local class import was reported")
	}
	if got := r.AttrStrings("deps"); len(got) != 1 || got[0] != "//greeter" {
		t.Fatalf("deps = %v", got)
	}
	r, lang = resolveImports(t, "", map[string]string{"other/Greeter.kt": "package com.other\n\nclass Greeter\n"}, "com.example.Greeter")
	if !lang.Failed() || len(r.AttrStrings("deps")) != 0 {
		t.Fatalf("a same-named class in another package bound: deps = %v", r.AttrStrings("deps"))
	}
}

func TestTopLevelFunctionResolvesToPackage(t *testing.T) {
	srcs := map[string]string{
		"util/Strings.kt":     "package com.example.util\n\nfun shout(s: String) = s\n",
		"grades/BuildInfo.kt": "package grades\n\nobject BuildInfo\nfun shout(s: String) = s\n",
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
	for _, imp := range []string{"grades.BuildInfo", "grades.shout"} {
		r, lang := resolveImports(t, "", srcs, imp)
		if lang.Failed() || strings.Join(r.AttrStrings("deps"), ",") != "//grades" {
			t.Fatalf("%s: deps = %v", imp, r.AttrStrings("deps"))
		}
	}
	r, lang := resolveImports(t, "", srcs, "grades.whisper")
	if !lang.Failed() || len(r.AttrStrings("deps")) != 0 {
		t.Fatalf("grades.whisper: deps = %v", r.AttrStrings("deps"))
	}
}

func TestResolveNamesOfTheSamePackage(t *testing.T) {
	const defs = `class Holder
class Extra
object Single
typealias Alias = Int
fun shout(s: String) = s
fun String.loud() = this
infix fun Int.near(n: Int) = n
val limit = 1
var String.mark: Int
  get() = 1
  set(v) {}
private fun hidden() = 1
`
	for _, tc := range []struct{ name, source, deps string }{
		{"function", "fun run() = shout(\"a\")", "//defs"},
		{"function reference", "val run = ::shout", "//defs"},
		{"function in a class", "class App { fun run() { println(shout(\"a\")) } }", "//defs"},
		{"function called by a method of its name", "class App { fun shout() = shout(\"a\") }", "//defs"},
		{"function in a default value", "class App(val run: Int = shout(\"a\").length)", "//defs"},
		{"function in a named argument", "val run = listOf(element = shout(\"a\"))", "//defs"},
		{"function in a string", "val run = \"${shout(\"a\")}\"", "//defs"},
		{"extension function", "val run = \"a\".loud()", "//defs"},
		{"infix function", "val run = 1 near 2", "//defs"},
		{"property", "val run = limit + 1", "//defs"},
		{"property as a default value", "class App(val run: Int = limit)", "//defs"},
		{"extension property", "val run = \"a\".mark", "//defs"},
		{"second class of a file", "val run = Extra()", "//defs"},
		{"object", "val run = Single", "//defs"},
		{"type alias", "val run: Alias = 1", "//defs"},
		{"private function", "val run = hidden()", ""},
		{"named argument", "val run = make(limit = 1)", ""},
		{"parameter", "fun run(limit: Int) = limit", ""},
		{"local variable", "fun run() { val limit = 2; println(limit) }", ""},
		{"imported name", "import kotlin.text.shout\nval run = shout(\"a\")", ""},
		{"method declaration", "class App { fun shout() {} }", ""},
		{"comment", "// shout(limit)", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang := common.MustAs[*common.SingleLang](NewLanguage())
			parsed := Parse([]byte("package com.acme\n" + tc.source + "\n"))
			srcs := map[string]string{"defs/All.kt": "package com.acme\n" + defs}
			r := fixture.ResolveSet(t, lang, LibraryKind, "consumer", "", srcs, common.ImportSet{Names: parsed.Imports, ImportScope: parsed.ImportScope})
			if deps := strings.Join(r.AttrStrings("deps"), " "); deps != tc.deps || lang.Failed() {
				t.Errorf("deps = %q, want %q; errors = %q", deps, tc.deps, lang.Errors())
			}
		})
	}
}

func TestExternalPrefixDoesNotBindLocalParent(t *testing.T) {
	srcs := map[string]string{"acme/Core.kt": "package com.acme\n\nclass Core\n"}
	r, lang := resolveImports(t, "", srcs, "com.acme.lib.Client")
	if !lang.Failed() || len(r.AttrStrings("deps")) != 0 {
		t.Fatalf("an external import bound to the local parent package: deps = %v", r.AttrStrings("deps"))
	}
	r, lang = resolveImports(t, "# gazelle:resolve kotlin com.acme.lib //third_party:lib\n", srcs, "com.acme.lib.Client", "com.acme.Core")
	if lang.Failed() || strings.Join(r.AttrStrings("deps"), ",") != "//acme,//third_party:lib" {
		t.Fatalf("deps = %v", r.AttrStrings("deps"))
	}
}

func TestGenerateKeepsMappedStdLibLookalike(t *testing.T) {
	files := map[string]string{"pkg/demo/Demo.kt": "package demo\nimport kotlin.test.assertEquals\n"}
	root := t.TempDir()
	for name, content := range files {
		fixture.Write(t, root, name, content)
	}
	cfg := fixture.ResolverConfig(t, fixture.DirectivesFile(t, "# gazelle:resolve kotlin kotlin.test.assertEquals //third_party:test\n").Directives)
	cfg.RepoRoot = root
	result := NewLanguage().GenerateRules(language.GenerateArgs{Config: cfg, Dir: filepath.Join(root, "pkg", "demo"), Rel: "pkg/demo", RegularFiles: []string{"Demo.kt"}})
	got, _ := common.UnwrapImportSet(result.Imports[0])
	if len(got) != 1 || got[0] != "kotlin.test.assertEquals" {
		t.Fatalf("imports = %v, want kotlin.test.assertEquals", got)
	}
}

func TestResolveMavenInstall(t *testing.T) {
	fixture.CheckMavenInstall(t, NewLanguage, LibraryKind)
}

func TestLeftOut(t *testing.T) {
	for rel, want := range map[string]bool{
		"lib/src/jsMain/kotlin/a":     true,
		"src/jsTest/kotlin":           true,
		"lib/src/iosArm64Main/kotlin": true,
		"lib/src/nonJvmMain/kotlin":   true,
		"lib/src/jvmMain/kotlin":      false,
		"lib/src/androidMain/kotlin":  false,
		"lib/src/zlibMain/kotlin":     false,
		"lib/src/jsonMain/kotlin":     false,
		"lib/src/main/kotlin/js":      false,
		"lib/jsMain":                  false,
		"lib/src":                     false,
		"":                            false,
	} {
		c := config.New()
		c.RepoRoot = t.TempDir()
		if got := leftOut(c, rel); got != want {
			t.Errorf("leftOut(%q) = %t, want %t", rel, got, want)
		}
	}
}

func TestLeftOutBesideJVM(t *testing.T) {
	c := config.New()
	c.RepoRoot = t.TempDir()
	for file, content := range map[string]string{
		"src/commonMain/kotlin/a/Api.kt":   "package a\n\nexpect fun name(): String\n\nexpect fun host(): String\n",
		"src/jvmMain/kotlin/a/Jvm.kt":      "package a\n\nactual fun name(): String = \"jvm\"\n",
		"src/nonAppleMain/kotlin/a/Any.kt": "package a\n\nactual fun name(): String = \"any\"\n",
		"src/nonJsMain/kotlin/a/Host.kt":   "package a\n\nactual fun host(): String = \"host\"\n",
		"src/plainMain/kotlin/a/Plain.kt":  "package a\n\nfun plain(): String = \"plain\"\n",
	} {
		full := filepath.Join(c.RepoRoot, filepath.FromSlash(file))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for rel, want := range map[string]bool{
		"src/nonAppleMain/kotlin/a": true,
		"src/nonJsMain/kotlin/a":    false,
		"src/plainMain/kotlin/a":    false,
		"src/jvmMain/kotlin/a":      false,
		"src/commonMain/kotlin/a":   false,
	} {
		if got := leftOut(c, rel); got != want {
			t.Errorf("leftOut(%q) = %t, want %t", rel, got, want)
		}
	}
}

func TestResolveMultiplatformSourceSets(t *testing.T) {
	sources := func(names ...string) []string {
		var dirs []string
		for _, name := range names {
			dirs = append(dirs, "lib/src/"+name+"/kotlin")
		}
		return dirs
	}
	const (
		shared  = "//lib/src/commonMain/kotlin"
		jvm     = "//lib/src/jvmMain/kotlin"
		android = "//lib/src/androidMain/kotlin"
		zlib    = "//lib/src/zlibMain/kotlin"
		joined  = "//lib/src"
	)
	all := sources("commonMain", "jvmMain", "zlibMain")
	for _, tc := range []struct {
		name, from, written string
		in                  []string
		deps, err           string
	}{
		{"another module", "app", "", all, shared + " " + jvm, ""},
		{"main of another module", "app/src/main/kotlin", "", all, shared + " " + jvm, ""},
		{"jvm test", "lib/src/jvmTest/kotlin", "", all, shared + " " + jvm, ""},
		{"common test", "lib/src/commonTest/kotlin", "", all, shared + " " + jvm, ""},
		{"common of another module", "app/src/commonMain/kotlin", "", all, shared + " " + jvm, ""},
		{"common of the same module", "lib/src/commonMain/kotlin/internal", "", all, shared, ""},
		{"jvm of the same module", "lib/src/jvmMain/kotlin/internal", "", all, shared + " " + jvm, ""},
		{"a shared set of the same module", "lib/src/zlibMain/kotlin", "", all, shared, ""},
		{"a shared set of another module", "app/src/zipMain/kotlin", "", all, shared + " " + jvm, ""},
		{"common and jvm together", "app", "", append(sources("zlibMain"), "lib/src"), joined, ""},
		{"android beside common and jvm together", "app/src/androidMain/kotlin", "", append(sources("androidMain"), "lib/src"), joined + " " + android, ""},
		{"the platform library itself", "lib/src/jvmMain/kotlin", "", all, shared, ""},
		{"the common library itself", "lib/src/commonMain/kotlin", "", all, "", ""},
		{"android", "app/src/androidMain/kotlin", "", sources("androidMain", "commonMain", "jvmMain"), android + " " + shared, ""},
		{"only android runs on the jvm", "app", "", sources("androidMain", "commonMain", "zlibMain"), android + " " + shared, ""},
		{"no set for the jvm", "app", "", sources("commonMain", "zlibMain"), "", "ambiguous import"},
		{"a written platform", "app", zlib, all, shared + " " + zlib, ""},
		{"two written platforms", "app", jvm + " " + zlib, all, "", "ambiguous import"},
		{"two modules", "app", "", []string{"one/src/commonMain/kotlin", "two/src/jvmMain/kotlin"}, "", "ambiguous import"},
		{"one set twice", "app", "", append(sources("jvmMain/java"), all...), "", "ambiguous import"},
		{"unrelated folders", "app", "", []string{"commonMain/kotlin", "jvmMain/kotlin"}, "", "ambiguous import"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang := common.MustAs[*common.SingleLang](NewLanguage())
			srcs := make(map[string]string)
			for _, dir := range tc.in {
				srcs[dir+"/Buffer.kt"] = "package com.acme\n\nclass Buffer\n"
			}
			var written string
			for dep := range strings.FieldsSeq(tc.written) {
				written += fmt.Sprintf("%q, ", dep)
			}
			build := fmt.Sprintf("load(\"@rules_dx//kotlin:defs.bzl\", \"kotlin_library\")\n\nkotlin_library(\n    name = %q,\n    srcs = [\"src/main/kotlin/Demo.kt\"],\n    deps = [%s],\n)\n", path.Base(tc.from), written)
			r := fixture.ResolveWritten(t, lang, LibraryKind, tc.from, build, map[string]string{"src/main/kotlin/Demo.kt": "package demo\n\nimport com.acme.Buffer\n"}, srcs)
			if deps := strings.Join(r.AttrStrings("deps"), " "); deps != tc.deps {
				t.Errorf("deps = %q, want %q", deps, tc.deps)
			}
			if errs := lang.Errors(); tc.err == "" && len(errs) > 0 || tc.err != "" && (len(errs) != 1 || !strings.Contains(errs[0], tc.err)) {
				t.Errorf("errors = %q, want %q", errs, tc.err)
			}
		})
	}
}

const resolveCompose = `# gazelle:resolve kotlin androidx.compose.runtime.Composable //lib:runtime
# gazelle:resolve kotlin androidx.compose.runtime //lib:runtime
# gazelle:resolve kotlin androidx.activity.compose.setContent //lib:activity
`

func TestComposeImportsAddCompilerPlugin(t *testing.T) {
	want := `["@rules_dx//kotlin:compose"]`
	rel := "pkg/src/main/kotlin/demo"
	fixture.RerunAt(t, NewLanguage, rel, resolveCompose,
		fixture.Step{Write: map[string]string{"Screen.kt": "package demo\n\nimport androidx.compose.runtime.Composable\n\n@Composable\nfun Screen() {}\n"}, Want: map[string]string{"demo.plugins": want}, Notices: []string{"kotlin_library \"demo\" in pkg/src/main/kotlin/demo/BUILD.bazel: added @rules_dx//kotlin:compose to plugins from its Compose imports"}},
		fixture.Step{Write: map[string]string{"Screen.kt": "package demo\n\nimport androidx.activity.compose.setContent\n\nclass Screen\n"}, Want: map[string]string{"demo.plugins": want}},
		fixture.Step{Write: map[string]string{"Screen.kt": "package demo\n\nimport androidx.compose.runtime.*\n\nclass Screen\n"}, Want: map[string]string{"demo.plugins": want}},
	)
	fixture.RerunAt(t, NewLanguage, rel, resolveCompose,
		fixture.Step{Write: map[string]string{"Screen.kt": "package demo\n\nclass Screen\n"}, Want: map[string]string{"demo.plugins": ""}},
	)
}

func TestComposeImportsBesideOtherPluginsAreNoticed(t *testing.T) {
	written := resolveCompose + `
load("@rules_dx//kotlin:defs.bzl", "kotlin_library")

kotlin_library(
    name = "demo",
    srcs = ["Screen.kt"],
    plugins = ["//tools:serialization"],
)
`
	fixture.RerunAt(t, NewLanguage, "pkg/src/main/kotlin/demo", written,
		fixture.Step{Write: map[string]string{"Screen.kt": "package demo\n\nimport androidx.compose.runtime.Composable\n\nclass Screen\n"}, Want: map[string]string{"demo.plugins": `["//tools:serialization"]`}, Notices: []string{"kotlin_library \"demo\" in pkg/src/main/kotlin/demo/BUILD.bazel imports Compose and lists its own plugins; add @rules_dx//kotlin:compose to plugins unless one of them is the Compose compiler plugin"}},
	)
}

func TestComposePluginLeavesHandwrittenPlugins(t *testing.T) {
	written := resolveCompose + `
load("@rules_dx//kotlin:defs.bzl", "kotlin_library")

kotlin_library(
    name = "demo",
    srcs = ["Screen.kt"],
    plugins = ["//tools:compose"],
)
`
	fixture.RerunAt(t, NewLanguage, "pkg/src/main/kotlin/demo", written,
		fixture.Step{Write: map[string]string{"Screen.kt": "package demo\n\nimport androidx.compose.runtime.Composable\n\nclass Screen\n"}, Want: map[string]string{"demo.plugins": `["//tools:compose"]`}},
	)
}
