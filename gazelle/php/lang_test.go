package php

import (
	"context"
	"io/fs"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/linktest"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

func TestGenerateLibraryAndTests(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "pkg/demo", map[string]string{
		"pkg/demo/Demo.php":                 "<?php\nnamespace Demo;\nclass Demo extends Sub\\Thing {}\n",
		"pkg/demo/src/Sub/Thing.php":        "<?php\nnamespace Demo\\Sub;\nuse Vendor\\Lib;\nclass Thing extends \\Exception {}\n",
		"pkg/demo/tests/SubThingTest.php":   "<?php\nuse PHPUnit\\Framework\\TestCase;\nuse Demo\\Sub\\Thing;\nclass SubThingTest extends TestCase {}\n",
		"pkg/demo/src/Sub/BUILD/notes.txt":  "",
		"pkg/demo/src/Nested/BUILD.bazel":   "",
		"pkg/demo/src/Nested/Own.php":       "<?php\nclass Own {}\n",
		"pkg/demo/bin/run.php":              "<?php\nnew Demo\\Demo();\n",
		"pkg/demo/tests/helpers/Helper.php": "<?php\nclass Helper {}\n",
	}, []string{"Demo.php", "notes.txt"})
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	lib, test := result.Gen[0], result.Gen[1]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Errorf("library = %s(%s), want php_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "Demo.php,src/Sub/Thing.php" {
		t.Errorf("library srcs = %q", got)
	}
	if test.Kind() != TestKind || test.Name() != "sub_thing_test" {
		t.Errorf("test = %s(%s), want php_test(sub_thing_test)", test.Kind(), test.Name())
	}
	libImports := common.MustAs[common.ImportSet](result.Imports[0]).Names
	if !reflect.DeepEqual(libImports, []string{"Demo\\Sub\\Thing", "Exception", "Vendor\\Lib"}) {
		t.Errorf("library imports = %v", libImports)
	}
	testImports := common.MustAs[common.ImportSet](result.Imports[1]).Names
	if !reflect.DeepEqual(testImports, []string{"Demo\\Sub\\Thing"}) {
		t.Errorf("test imports = %v, want PHPUnit dropped", testImports)
	}
}

func TestGenerateKeepsAutoloadFilesOutOfSrcs(t *testing.T) {
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{
		"pkg/BUILD.bazel":       "php_library(name = \"pkg\", srcs = [], autoload_files = [\"src/functions.php\"])\n",
		"pkg/src/A.php":         "<?php\nclass A {}\n",
		"pkg/src/functions.php": "<?php\nnamespace N;\nfunction f() { new Dep(); }\n",
	})
	f, err := rule.LoadFile(filepath.Join(root, "pkg", "BUILD.bazel"), "pkg")
	if err != nil {
		t.Fatal(err)
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg", File: f, RegularFiles: []string{"BUILD.bazel"},
	})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	if got := result.Gen[0].AttrStrings("srcs"); !reflect.DeepEqual(got, []string{"src/A.php"}) {
		t.Errorf("srcs = %v, want only src/A.php", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]).Names; !reflect.DeepEqual(got, []string{"N\\Dep"}) {
		t.Errorf("imports = %v, want the autoload file's references", got)
	}
}

func TestGenerateSkipsDirectoriesOwnedByParent(t *testing.T) {
	files := map[string]string{
		"pkg/src/Acme/Widget.php": "<?php\nclass Widget {}\n",
		"pkg/tests/XTest.php":     "<?php\n",
	}
	for _, rel := range []string{"pkg/src", "pkg/src/Acme", "pkg/tests"} {
		result := fixture.GenerateAt(t, NewLanguage(), rel, files, []string{"Widget.php"})
		if len(result.Gen) != 0 || len(result.Empty) != 0 {
			t.Errorf("%s generated %d rules, want none", rel, len(result.Gen))
		}
	}
}

func TestGenerateNestedPackageOwnsItsSources(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "pkg/src/Acme", map[string]string{
		"pkg/src/Acme/BUILD.bazel": "",
		"pkg/src/Acme/Widget.php":  "<?php\nclass Widget {}\n",
	}, []string{"BUILD.bazel", "Widget.php"})
	if len(result.Gen) != 1 || result.Gen[0].Name() != "Acme" {
		t.Fatalf("generated %v, want php_library(Acme)", result.Gen)
	}
}

func TestGenerateNeverEmitsBinaries(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "pkg/tool", map[string]string{
		"pkg/tool/bin/run.php": "<?php\necho 1;\n",
	}, []string{})
	if len(result.Gen) != 0 {
		t.Errorf("generated %d rules for a script-only directory, want none", len(result.Gen))
	}
}

func generateFailing(t *testing.T, root, locked string) {
	t.Helper()
	lang := common.MustAs[*phpLang](NewLanguage())
	result := lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg"})
	if !lang.Failed() {
		t.Fatal("unreadable directory was dropped without an error")
	}
	if msg := strings.Join(lang.Errors(), "\n"); !strings.Contains(msg, "pkg") || !strings.Contains(msg, locked) {
		t.Errorf("error %q does not name the package and %s", msg, locked)
	}
	if len(result.Gen) != 0 {
		t.Errorf("generated %d rules for a failed walk, want none", len(result.Gen))
	}
}

func TestGenerateSkipsFilesNamedLikeSourceTrees(t *testing.T) {
	for _, name := range []string{"src", "tests", "test"} {
		t.Run(name, func(t *testing.T) {
			root := t.TempDir()
			fixture.WriteAll(t, root, map[string]string{"pkg/" + name: "#!/bin/sh\n", "pkg/A.php": "<?php\nclass A {}\n"})
			lang := common.MustAs[*phpLang](NewLanguage())
			result := lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg", RegularFiles: []string{"A.php", name}})
			if lang.Failed() || len(result.Gen) != 1 || !reflect.DeepEqual(result.Gen[0].AttrStrings("srcs"), []string{"A.php"}) {
				t.Errorf("generated %v, errors = %v, want one library of A.php", result.Gen, lang.Errors())
			}
		})
	}
}

func TestGenerateReportsSourceTreesThatFailToRead(t *testing.T) {
	real := dirFS
	t.Cleanup(func() { dirFS = real })
	for _, locked := range []string{"src", "src/Models", "tests", "test"} {
		t.Run(locked, func(t *testing.T) {
			root := t.TempDir()
			fixture.WriteAll(t, root, map[string]string{"pkg/" + locked + "/A.php": "<?php\n"})
			dirFS = func(dir string) fs.FS { return fixture.FailReadDir(real(dir), locked) }
			generateFailing(t, root, locked)
		})
	}
}

func TestGenerateAllowsMissingSourceTrees(t *testing.T) {
	lang := common.MustAs[*phpLang](NewLanguage())
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{
		"pkg/tests/DemoTest.php": "<?php\nclass DemoTest {}\n",
	})
	result := lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg"})
	if lang.Failed() {
		t.Fatalf("missing src was reported: %v", lang.Errors())
	}
	if len(result.Gen) != 1 || result.Gen[0].Kind() != TestKind {
		t.Errorf("generated %v, want one php_test", result.Gen)
	}
}

func TestImportsIndexDeclaredNames(t *testing.T) {
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{
		"pkg/src/Thing.php": "<?php\nnamespace Acme;\nclass Thing {}\ninterface Face {}\n",
		"pkg/functions.php": "<?php\nnamespace Acme;\nfunction helper() {}\n",
	})
	lib := rule.NewRule(LibraryKind, "pkg")
	lib.SetAttr("srcs", []string{"src/Thing.php", "notes.txt"})
	lib.SetAttr("autoload_files", []string{"functions.php"})
	f := &rule.File{Path: filepath.Join(root, "pkg", "BUILD.bazel"), Pkg: "pkg"}
	var got []string
	for _, spec := range NewLanguage().Imports(&config.Config{}, lib, f) {
		got = append(got, spec.Imp)
	}
	if !reflect.DeepEqual(got, []string{"Acme\\Face", "Acme\\Thing", "Acme\\helper"}) {
		t.Errorf("imports = %v", got)
	}
	if specs := NewLanguage().Imports(&config.Config{}, rule.NewRule(TestKind, "x"), f); specs != nil {
		t.Errorf("test imports = %v, want nil", specs)
	}
}

func TestImportsIndexAutoloadLabels(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/functions.php", "<?php\nnamespace Acme;\nfunction helper() {}\n")
	for src, want := range map[string][]string{
		"functions.php":         {"Acme\\helper"},
		":functions.php":        {"Acme\\helper"},
		"//pkg:functions.php":   {"Acme\\helper"},
		"//other:functions.php": nil,
		":generated.php":        nil,
	} {
		lang := common.MustAs[*phpLang](NewLanguage())
		lib := rule.NewRule(LibraryKind, "pkg")
		lib.SetAttr("autoload_files", []string{src})
		var got []string
		for _, spec := range lang.Imports(&config.Config{}, lib, &rule.File{Path: filepath.Join(root, "pkg", "BUILD.bazel"), Pkg: "pkg"}) {
			got = append(got, spec.Imp)
		}
		if !reflect.DeepEqual(got, want) || lang.Failed() {
			t.Errorf("%s: imports = %q with errors %q, want %q without errors", src, got, lang.Errors(), want)
		}
	}
}

func resolveImports(t *testing.T, names []string) (*phpLang, *rule.Rule) {
	t.Helper()
	return resolveRenamed(t, names, nil)
}

func resolveRenamed(t *testing.T, names []string, apparentName func(string) string) (*phpLang, *rule.Rule) {
	t.Helper()
	lang := common.MustAs[*phpLang](NewLanguage())
	lang.Before(context.Background())
	cfg := fixture.ResolverConfig(t, nil)
	cfg.ModuleToApparentName = apparentName
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil })
	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet(names), label.New("", "app", "app"))
	return lang, r
}

func TestResolveSkipsBuiltins(t *testing.T) {
	lang, r := resolveImports(t, []string{"Exception", "ArrayObject", "PHP_EOL"})
	if lang.Failed() {
		t.Fatalf("builtin imports were reported: %v", lang.Errors())
	}
	if deps := r.AttrStrings("deps"); len(deps) != 0 {
		t.Errorf("deps = %v, want none", deps)
	}
}

func TestResolveDoesNotTreatNamespacedNamesAsBuiltins(t *testing.T) {
	lang, _ := resolveImports(t, []string{"App\\Exception"})
	if !lang.Failed() {
		t.Error("App\\Exception resolved as a builtin")
	}
}

func TestResolveMapsRunfilesClassToRulesDx(t *testing.T) {
	for repo, apparentName := range fixture.RulesDxNames() {
		lang, r := resolveRenamed(t, []string{"Bazel\\Runfiles\\Runfiles"}, apparentName)
		if lang.Failed() {
			t.Fatalf("runfiles import was reported: %v", lang.Errors())
		}
		if deps, want := r.AttrStrings("deps"), "@"+repo+"//php:runfiles"; len(deps) != 1 || deps[0] != want {
			t.Errorf("deps = %v, want [%s]", deps, want)
		}
	}
}

func TestResolveReportsVendorImportWithHint(t *testing.T) {
	lang, _ := resolveImports(t, []string{"Vendor\\Lib\\Thing"})
	errs := lang.Errors()
	if len(errs) != 1 || !strings.Contains(errs[0], "Vendor\\Lib\\Thing") || !strings.Contains(errs[0], "gazelle:resolve") {
		t.Errorf("errors = %v, want one unresolved Vendor\\Lib\\Thing with a resolve hint", errs)
	}
}

func TestGenerateKeepsHandwrittenTestsWithoutSources(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte(`php_test(name = "bench_report_test", srcs = ["bench.php"])`))
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{"pkg/bench.php": "x\n"})
	result := NewLanguage().GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg", File: file, RegularFiles: []string{"bench.php"}})
	if len(result.Empty) != 0 {
		t.Errorf("empty = %v, want none", result.Empty)
	}
}

func TestGenerateKeepsLibrariesWithLabelSources(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte(`php_library(name = "runfiles", srcs = ["//pkg/private:Runfiles.php"])`))
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{"pkg/BUILD.bazel": "\n"})
	result := NewLanguage().GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg", File: file})
	if len(result.Empty) != 0 {
		t.Errorf("empty = %v, want none", result.Empty)
	}
}

func TestGenerateSkipsSourcesOfHandwrittenRules(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte(`load("@rules_dx//php:defs.bzl", "php_bench")

php_bench(name = "sum_bench", srcs = ["SumBench.php"])`))
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{"pkg/SumBench.php": "<?php\n"})
	result := NewLanguage().GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg", File: file, RegularFiles: []string{"SumBench.php"}})
	if len(result.Gen) != 0 {
		t.Errorf("generated %v, want none", result.Gen)
	}
}

func TestGenerateKeepsHandwrittenLibrarySplit(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "pkg/hello", []byte(`
php_library(name = "format", srcs = ["src/Hello/Format/Upper.php"])
php_library(name = "greeter", srcs = ["src/Hello/Greeter.php"], deps = [":format"])
php_binary(name = "hello", main = "bin/hello.php", deps = [":greeter"])
`))
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{
		"pkg/hello/src/Hello/Format/Upper.php": "<?php\nnamespace Hello\\Format;\nclass Upper {}\n",
		"pkg/hello/src/Hello/Greeter.php":      "<?php\nnamespace Hello;\nuse Hello\\Format\\Upper;\nclass Greeter {}\n",
		"pkg/hello/bin/hello.php":              "<?php\nnew Hello\\Greeter();\n",
	})
	lang := common.MustAs[*phpLang](NewLanguage())
	result := lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg/hello"), Rel: "pkg/hello", File: file})
	if errs := lang.Errors(); len(errs) != 0 {
		t.Fatalf("errors = %v, want none", errs)
	}
	var got []string
	for _, r := range result.Gen {
		got = append(got, r.Kind()+" "+r.Name()+" "+strings.Join(r.AttrStrings("srcs"), ","))
	}
	want := []string{
		"php_library format src/Hello/Format/Upper.php",
		"php_library greeter src/Hello/Greeter.php",
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("generated %v, want %v", got, want)
	}
	if len(result.Imports) != 2 {
		t.Fatalf("imports = %v, want two sets", result.Imports)
	}
	if names, _ := common.UnwrapImportSet(result.Imports[1]); !reflect.DeepEqual(names, []string{`Hello\Format\Upper`}) {
		t.Errorf("imports = %v, want greeter importing Hello\\Format\\Upper", result.Imports)
	}
}

func TestGenerateKeepsEmptySrcsLibrary(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte(`
php_library(name = "pkg", srcs = ["src/Keep.php"])
php_library(name = "factory_deprecations", srcs = [], deps = [":pkg"])
`))
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{"pkg/src/Keep.php": "<?php\nclass Keep {}\n"})
	result := NewLanguage().GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg", File: file})
	for _, r := range result.Empty {
		if r.Name() == "factory_deprecations" {
			t.Errorf("empty lists factory_deprecations, want it kept")
		}
	}
}

func TestGenerateFollowsSymlinkedSourceDirectoriesOnce(t *testing.T) {
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{
		"shared/Models/User.php":             "<?php\nclass User {}\n",
		"shared/Fixtures/UserTest.php":       "<?php\nclass UserTest {}\n",
		"pkg/src/Top.php":                    "<?php\nclass Top {}\n",
		"pkg/tests/Unit/PlaceholderTest.php": "<?php\nclass PlaceholderTest {}\n",
	})
	pkg := filepath.Join(root, "pkg")
	linktest.Link(t, filepath.Join("..", "..", "shared", "Models"), filepath.Join(pkg, "src", "Models"))
	linktest.Link(t, ".", filepath.Join(pkg, "src", "Loop"))
	linktest.Link(t, filepath.Join("..", "..", "shared", "Fixtures"), filepath.Join(pkg, "tests", "Fixtures"))
	lang := common.MustAs[*phpLang](NewLanguage())
	lang.Before(context.Background())
	result := lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: pkg, Rel: "pkg"})
	if lang.Failed() {
		t.Fatalf("errors = %v", lang.Errors())
	}
	var got []string
	for _, r := range result.Gen {
		got = append(got, r.Kind()+":"+strings.Join(r.AttrStrings("srcs"), ","))
	}
	want := []string{
		"php_library:src/Models/User.php,src/Top.php",
		"php_test:tests/Fixtures/UserTest.php",
		"php_test:tests/Unit/PlaceholderTest.php",
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("rules = %v, want %v", got, want)
	}
}

func TestImportsReportUnreadableSource(t *testing.T) {
	for _, attr := range []string{"srcs", "autoload_files"} {
		fixture.CheckUnreadableSource(t, NewLanguage, LibraryKind, attr, "functions.php")
	}
}
