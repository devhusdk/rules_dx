package php

import (
	"cmp"
	"context"
	"io/fs"
	"path"
	"path/filepath"
	"reflect"
	"slices"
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
	if len(result.Gen) != 3 || len(result.Imports) != 3 {
		t.Fatalf("generated %d rules and %d import sets, want 3 each", len(result.Gen), len(result.Imports))
	}
	lib, support, test := result.Gen[0], result.Gen[1], result.Gen[2]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Errorf("library = %s(%s), want php_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "Demo.php,src/Sub/Thing.php" {
		t.Errorf("library srcs = %q", got)
	}
	if support.Kind() != LibraryKind || support.Name() != "demo_test_support" || !support.AttrBool("testonly") {
		t.Errorf("support = %s(%s) testonly %t, want a testonly php_library(demo_test_support)", support.Kind(), support.Name(), support.AttrBool("testonly"))
	}
	if got := strings.Join(support.AttrStrings("srcs"), ","); got != "tests/helpers/Helper.php" {
		t.Errorf("support srcs = %q", got)
	}
	if test.Kind() != TestKind || test.Name() != "sub_thing_test" {
		t.Errorf("test = %s(%s), want php_test(sub_thing_test)", test.Kind(), test.Name())
	}
	libImports := common.MustAs[common.ImportSet](result.Imports[0]).Names
	if !reflect.DeepEqual(libImports, []string{"Demo\\Sub\\Thing", "Exception", "Vendor\\Lib"}) {
		t.Errorf("library imports = %v", libImports)
	}
	testImports := common.MustAs[common.ImportSet](result.Imports[2]).Names
	if !reflect.DeepEqual(testImports, []string{"Demo\\Sub\\Thing", "PHPUnit\\Framework\\TestCase"}) {
		t.Errorf("test imports = %v", testImports)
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
		"pkg/tests/XTest.php":     "<?php\nclass XTest extends PHPUnit\\Framework\\TestCase {}\n",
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

func TestGenerateEmitsNoBinaryWithoutAShebang(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "pkg/tool", map[string]string{
		"pkg/tool/bin/run.php": "<?php\necho 1;\n",
	}, []string{})
	if len(result.Gen) != 0 {
		t.Errorf("generated %d rules for a script-only directory, want none", len(result.Gen))
	}
}

func TestGenerateWritesBinariesForPrograms(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{
			Write: map[string]string{
				"area.php":      "#!/usr/bin/env php\n<?php\nuse Demo\\Missing;\nnew Missing();\n",
				"serve":         "<?php\necho 1;\n",
				"tool.php":      "<?php\necho 1;\n",
				"Lib.php":       "<?php\nclass Lib {}\n",
				"composer.json": `{"bin": ["serve"]}`,
			},
			Want: map[string]string{
				"area_bin": BinaryKind, "area_bin.srcs": `["area.php"]`,
				"serve_bin": BinaryKind, "serve_bin.srcs": `["serve"]`,
				"demo": LibraryKind, "demo.srcs": `["Lib.php","tool.php"]`,
			},
			Refused: []string{"php: //pkg/demo:area_bin: unresolved import \"Demo\\\\Missing\"; no composer.lock.json is in scope; for a package from composer.json, declare composer.lock.json in MODULE.bazel with a lock tag of @rules_dx//php:extensions.bzl, and run dx generate --apply; add a local php_library that declares the class, or a # gazelle:resolve / resolve_regexp mapping; or add \"# gazelle:dx_ignore_import php Demo\\Missing\" to pkg/demo/BUILD.bazel"},
		},
	)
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
		"pkg/tests/DemoTest.php": "<?php\nclass DemoTest extends PHPUnit\\Framework\\TestCase {}\n",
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
	if !reflect.DeepEqual(got, []string{"Acme\\Face", "Acme\\Thing", "file //pkg/src/Thing.php", "autoload_files //pkg/functions.php", "Acme\\helper"}) {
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
		"functions.php":         {"autoload_files //pkg/functions.php", "Acme\\helper"},
		":functions.php":        {"autoload_files //pkg/functions.php", "Acme\\helper"},
		"//pkg:functions.php":   {"autoload_files //pkg/functions.php", "Acme\\helper"},
		"//other:functions.php": nil,
		":generated.php":        {"autoload_files //pkg/generated.php"},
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

func TestResolveSkipsNamesThatAreAlwaysLoaded(t *testing.T) {
	names := []string{`Composer\Autoload\ClassLoader`, `Composer\InstalledVersions`, `Dom\HTMLDocument`, `Pdo\Mysql`, `PHPUnit\Framework\TestCase`}
	lang, r := resolveImports(t, names)
	if lang.Failed() {
		t.Fatalf("imports were reported: %v", lang.Errors())
	}
	if deps := r.AttrStrings("deps"); len(deps) != 0 {
		t.Errorf("deps = %v, want none", deps)
	}
	unknown, _ := resolveImports(t, []string{`Composer\Semver\Semver`, `Pdo\Missing`})
	if errs := unknown.Errors(); len(errs) != 2 {
		t.Errorf("errors = %v, want one for each name that nothing loads", errs)
	}
}

func TestProvidersOfNamesThatAreAlwaysLoaded(t *testing.T) {
	const directives = "# gazelle:dx_external composer app/composer.lock.json\n"
	files := map[string]string{
		"composer.lock.json": `{"ecosystem": "composer", "packages": [
			{"name": "google/protobuf", "provides": ["Google\\Protobuf"]},
			{"name": "phpunit/phpunit", "provides": ["PHPUnit\\Framework\\TestCase"]}]}`,
		"Own.php":  "<?php\nnamespace PHPUnit\\Own;\nclass Base {}\n",
		"Main.php": "<?php\nnew \\Google\\Protobuf\\Timestamp();\nnew \\PHPUnit\\Own\\Base();\nclass Main extends \\PHPUnit\\Framework\\TestCase {}\n",
	}
	build := directives + "php_library(name = \"own\", srcs = [\"Own.php\"])\n"
	fixture.CheckMergedDeps(t, NewLanguage, files, build, `[":own", "@composer//google/protobuf"]`)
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
		"php_binary hello ",
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("generated %v, want %v", got, want)
	}
	if len(result.Imports) != 3 {
		t.Fatalf("imports = %v, want three sets", result.Imports)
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

func TestGeneratePlacesTestTreeFiles(t *testing.T) {
	const (
		testCase = "<?php\nclass C extends PHPUnit\\Framework\\TestCase {}\n"
		plain    = "<?php\nclass C {}\n"
		manifest = `{"autoload-dev": {"psr-4": {"P\\\\": ["tests/", "spec"]}, "psr-0": [], "classmap": ["extra"], "files": ["tests/functions.php", "pkg/tests/functions.php"]}}`
	)
	support := `php_library pkg_test_support srcs=tests/Helper.php autoload= testonly`
	for _, tc := range []struct {
		name  string
		rel   string
		build string
		files map[string]string
		want  []string
	}{
		{
			name:  "helper beside a test",
			files: map[string]string{"pkg/tests/ATest.php": testCase, "pkg/tests/Helper.php": plain},
			want:  []string{support, "php_test a_test srcs=tests/ATest.php autoload="},
		},
		{
			name: "test names without a concrete subclass",
			files: map[string]string{
				"pkg/A.php": plain, "pkg/RootTest.php": plain, "pkg/src/LoadTest.php": plain, "pkg/src/RealTest.php": "<?php\nclass RealTest extends C {}\n",
				"pkg/tests/BaseTest.php": "<?php\nabstract class BaseTest extends PHPUnit\\Framework\\TestCase {}\n", "pkg/tests/PlainTest.php": plain,
			},
			want: []string{
				"php_library pkg srcs=A.php,RootTest.php,src/LoadTest.php,src/RealTest.php autoload=",
				"php_library pkg_test_support srcs=tests/BaseTest.php,tests/PlainTest.php autoload= testonly",
			},
		},
		{
			name:  "composer autoload-dev files",
			files: map[string]string{"composer.json": manifest, "pkg/tests/functions.php": "<?php\n", "pkg/tests/Helper.php": plain},
			want:  []string{"php_library pkg_test_support srcs=tests/Helper.php autoload=tests/functions.php testonly"},
		},
		{
			name:  "only composer autoload-dev files",
			files: map[string]string{"composer.json": manifest, "pkg/tests/functions.php": "<?php\n"},
			want:  []string{"php_library pkg_test_support srcs= autoload=tests/functions.php testonly"},
		},
		{
			name:  "autoload files of the existing library stay",
			build: `php_library(name = "pkg_test_support", testonly = True, autoload_files = ["tests/other.php"])`,
			files: map[string]string{"composer.json": manifest, "pkg/tests/functions.php": "<?php\n", "pkg/tests/other.php": "<?php\n"},
			want:  []string{"php_library pkg_test_support srcs= autoload=tests/other.php,tests/functions.php"},
		},
		{
			name:  "existing library of autoload files",
			build: `php_library(name = "pkg_test_support", testonly = True, autoload_files = ["tests/functions.php"])`,
			files: map[string]string{"composer.json": manifest, "pkg/tests/functions.php": "<?php\n"},
			want:  []string{"php_library pkg_test_support srcs= autoload=tests/functions.php"},
		},
		{
			name:  "composer autoload-dev file beside the package",
			rel:   "spec/unit",
			files: map[string]string{"composer.json": `{"autoload-dev": {"files": ["spec/unit/functions.php"]}}`, "spec/unit/functions.php": "<?php\n", "spec/unit/A.php": plain},
			want:  []string{"php_library unit srcs=A.php autoload=", "php_library unit_test_support srcs= autoload=functions.php testonly"},
		},
		{
			name:  "composer autoload-dev file the package library uses",
			rel:   "spec/unit",
			files: map[string]string{"composer.json": `{"autoload-dev": {"files": ["spec/unit/functions.php"]}}`, "spec/unit/functions.php": "<?php\nclass Loader {}\n", "spec/unit/A.php": "<?php\nclass A extends Loader {}\n"},
			want:  []string{"php_library unit srcs=A.php autoload=", "php_library unit_test_support srcs= autoload=functions.php"},
		},
		{
			name:  "composer autoload-dev file of an existing library in a test directory",
			rel:   "tests",
			build: `php_library(name = "tests", srcs = ["Helper.php", "functions.php"])`,
			files: map[string]string{"composer.json": `{"autoload-dev": {"files": ["tests/functions.php"]}}`, "tests/BUILD.bazel": "", "tests/functions.php": "<?php\n", "tests/Helper.php": plain},
			want:  []string{"php_library tests srcs=Helper.php autoload=functions.php"},
		},
		{
			name:  "composer autoload-dev file of a new library in a test directory",
			rel:   "tests/unit",
			files: map[string]string{"composer.json": `{"autoload-dev": {"files": ["tests/unit/functions.php"]}}`, "tests/unit/BUILD.bazel": "", "tests/unit/functions.php": "<?php\n", "tests/unit/Helper.php": plain},
			want:  []string{"php_library unit srcs=Helper.php autoload=functions.php testonly"},
		},
		{
			name:  "composer autoload-dev file of an existing library in an autoload-dev directory",
			rel:   "spec/unit",
			build: `php_library(name = "unit", srcs = ["functions.php"])`,
			files: map[string]string{"composer.json": `{"autoload-dev": {"classmap": ["spec/"], "files": ["spec/unit/functions.php"]}}`, "spec/unit/functions.php": "<?php\n"},
			want:  []string{"php_library unit srcs= autoload=functions.php"},
		},
		{
			name: "tests other files build on",
			files: map[string]string{
				"pkg/tests/ATest.php": "<?php\nclass ATest extends PHPUnit\\Framework\\TestCase { function a() { new ATest(); } }\n",
				"pkg/tests/BTest.php": "<?php\nclass BTest extends ATest {}\n",
				"pkg/tests/CTest.php": "<?php\nclass CTest extends BTest {}\n",
			},
			want: []string{
				"php_library pkg_test_support srcs=tests/ATest.php,tests/BTest.php autoload= testonly",
				"php_test a_test srcs=tests/ATest.php autoload=",
				"php_test b_test srcs=tests/BTest.php autoload=",
				"php_test c_test srcs=tests/CTest.php autoload=",
			},
		},
		{
			name: "tests other files build on in an autoload-dev package",
			rel:  "spec/unit/tests",
			files: map[string]string{
				"composer.json": manifest, "spec/unit/tests/BUILD.bazel": "", "spec/unit/tests/ATest.php": "<?php\nclass ATest extends PHPUnit\\Framework\\TestCase {}\n",
				"spec/unit/tests/Helper.php": "<?php\nclass Helper { const A = ATest::class; }\n",
			},
			want: []string{"php_library tests srcs=ATest.php,Helper.php autoload= testonly", "php_test a_test srcs=ATest.php autoload="},
		},
		{
			name:  "autoload-dev directory with its own package",
			rel:   "spec/unit",
			files: map[string]string{"composer.json": manifest, "spec/unit/Helper.php": plain},
			want:  []string{"php_library unit srcs=Helper.php autoload= testonly"},
		},
		{
			name:  "nearest composer manifest decides",
			rel:   "spec/unit",
			files: map[string]string{"composer.json": manifest, "spec/composer.json": "{}", "spec/unit/Helper.php": plain},
			want:  []string{"php_library unit srcs=Helper.php autoload="},
		},
		{
			name:  "handwritten test keeps its helper",
			build: `php_test(name = "suite", srcs = ["tests/ATest.php", "tests/Helper.php"])`,
			files: map[string]string{"pkg/tests/ATest.php": testCase, "pkg/tests/Helper.php": plain, "pkg/tests/Other.php": plain},
			want: []string{
				"php_library pkg_test_support srcs=tests/Other.php autoload= testonly",
				"php_test suite srcs=tests/ATest.php,tests/Helper.php autoload=",
			},
		},
		{
			name:  "existing test keeps its file",
			build: `php_test(name = "a_test", srcs = ["tests/ATest.php"])`,
			files: map[string]string{"pkg/tests/ATest.php": plain},
			want:  []string{"php_test a_test srcs=tests/ATest.php autoload="},
		},
		{
			name:  "handwritten library keeps its helper",
			build: `php_library(name = "helpers", srcs = ["tests/Helper.php"])`,
			files: map[string]string{"pkg/tests/Helper.php": plain, "pkg/tests/Other.php": plain},
			want: []string{
				"php_library pkg_test_support srcs=tests/Other.php autoload= testonly",
				"php_library helpers srcs=tests/Helper.php autoload=",
			},
		},
		{
			name:  "helper leaves the package library",
			build: `php_library(name = "pkg", srcs = ["A.php", "tests/Helper.php"])`,
			files: map[string]string{"pkg/A.php": plain, "pkg/tests/Helper.php": plain},
			want:  []string{"php_library pkg srcs=A.php autoload=", support},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			rel := cmp.Or(tc.rel, "pkg")
			root := t.TempDir()
			fixture.WriteAll(t, root, tc.files)
			file, err := rule.LoadData("BUILD.bazel", rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			var regular []string
			for name := range tc.files {
				if path.Dir(name) == rel {
					regular = append(regular, path.Base(name))
				}
			}
			lang := common.MustAs[*phpLang](NewLanguage())
			result := lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames}, Dir: filepath.Join(root, rel), Rel: rel, File: file, RegularFiles: regular})
			if lang.Failed() {
				t.Fatalf("errors = %v", lang.Errors())
			}
			var got []string
			for _, r := range result.Gen {
				line := r.Kind() + " " + r.Name() + " srcs=" + strings.Join(r.AttrStrings("srcs"), ",") + " autoload=" + strings.Join(r.AttrStrings("autoload_files"), ",")
				if r.AttrBool("testonly") {
					line += " testonly"
				}
				got = append(got, line)
			}
			if !slices.Equal(got, tc.want) {
				t.Errorf("rules = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestGenerateMergesAutoloadFiles(t *testing.T) {
	const functions = "<?php\nfunction a() {}\n"
	manifest := func(files string) string { return `{"autoload-dev": {"files": [` + files + `]}}` }
	fixture.Rerun(
		t, NewLanguage, "",
		fixture.Step{
			Write: map[string]string{
				"composer.json":   manifest(`"tests/b.php"`),
				"tests/ATest.php": "<?php\nclass ATest extends PHPUnit\\Framework\\TestCase {}\n",
				"tests/b.php":     functions,
			},
			Want: map[string]string{"demo_test_support.autoload_files": `["tests/b.php"]`, "demo_test_support.testonly": "True"},
		},
		fixture.Step{Want: map[string]string{"demo_test_support.autoload_files": `["tests/b.php"]`}},
		fixture.Step{
			Write: map[string]string{"composer.json": manifest(`"tests/b.php", "tests/a.php"`), "tests/a.php": functions, "tests/Helper.php": "<?php\nclass Helper {}\n"},
			Want:  map[string]string{"demo_test_support.autoload_files": `["tests/b.php","tests/a.php"]`, "demo_test_support.srcs": `["tests/Helper.php"]`},
		},
		fixture.Step{Want: map[string]string{"demo_test_support.autoload_files": `["tests/b.php","tests/a.php"]`}},
	)
}

func TestGenerateDropsMissingAutoloadFiles(t *testing.T) {
	const functions = "<?php\nfunction a() {}\n"
	manifest := func(files string) string { return `{"autoload-dev": {"files": [` + files + `]}}` }
	type want = map[string]string
	const support = "demo_test_support"
	for _, tc := range []struct {
		name, rel, build string
		steps            []fixture.Step
	}{
		{
			name: "renamed file",
			steps: []fixture.Step{
				{
					Write: map[string]string{"composer.json": manifest(`"tests/a.php"`), "tests/a.php": functions, "tests/Helper.php": "<?php\nclass Helper {}\n"},
					Want:  want{support + ".autoload_files": `["tests/a.php"]`},
				},
				{
					Write: map[string]string{"composer.json": manifest(`"tests/b.php"`), "tests/b.php": functions}, Remove: []string{"tests/a.php"},
					Want: want{support + ".autoload_files": `["tests/b.php"]`, support + ".srcs": `["tests/Helper.php"]`},
				},
				{
					Write: map[string]string{"composer.json": manifest("")}, Remove: []string{"tests/b.php"},
					Want: want{support + ".autoload_files": "", support + ".srcs": `["tests/Helper.php"]`},
				},
			},
		},
		{
			name: "library of autoload files",
			steps: []fixture.Step{
				{
					Write: map[string]string{"composer.json": manifest(`"tests/a.php", "tests/b.php"`), "tests/a.php": functions, "tests/b.php": "<?php\n"},
					Want:  want{support + ".autoload_files": `["tests/a.php","tests/b.php"]`},
				},
				{Write: map[string]string{"composer.json": manifest(`"tests/a.php"`)}, Remove: []string{"tests/b.php"}, Want: want{support + ".autoload_files": `["tests/a.php"]`}},
				{Write: map[string]string{"composer.json": manifest("")}, Remove: []string{"tests/a.php"}, Want: want{support: ""}},
			},
		},
		{
			name: "helper removed beside an autoload file",
			steps: []fixture.Step{
				{
					Write: map[string]string{"composer.json": manifest(`"tests/a.php"`), "tests/a.php": functions, "tests/Helper.php": "<?php\nclass Helper {}\n"},
					Want:  want{support + ".srcs": `["tests/Helper.php"]`},
				},
				{Remove: []string{"tests/Helper.php"}, Want: want{support + ".srcs": "", support + ".autoload_files": `["tests/a.php"]`}},
			},
		},
		{
			name: "library of autoload files in a test directory", rel: "tests",
			steps: []fixture.Step{
				{Write: map[string]string{"../composer.json": manifest(`"tests/a.php"`), "a.php": functions}, Want: want{"tests.autoload_files": `["a.php"]`}},
				{Want: want{"tests.autoload_files": `["a.php"]`}},
				{Write: map[string]string{"../composer.json": manifest(`"tests/b.php"`), "b.php": functions}, Remove: []string{"a.php"}, Want: want{"tests.autoload_files": `["b.php"]`}},
			},
		},
		{
			name: "autoload file that uses PHPUnit in a test directory", rel: "tests",
			steps: []fixture.Step{
				{
					Write: map[string]string{
						"../composer.json": manifest(`"tests/a.php"`), "Helper.php": "<?php\nclass Helper {}\n",
						"a.php": "<?php\nuse PHPUnit\\Framework\\Assert;\nfunction a() { Assert::assertTrue(true); }\n",
					},
					Want: want{"tests.srcs": `["Helper.php"]`, "tests.autoload_files": `["a.php"]`, "tests.testonly": "True"},
				},
				{Want: want{"tests.srcs": `["Helper.php"]`, "tests.autoload_files": `["a.php"]`, "tests.testonly": "True"}},
			},
		},
		{
			name:  "attributes of a library whose sources are all gone",
			build: "php_library(\n    name = \"demo_test_support\",\n    testonly = True,\n    srcs = [\"tests/Old.php\"],\n    autoload_files = [\"tests/a.php\"],\n    visibility = [\"//app:__pkg__\"],\n)\n",
			steps: []fixture.Step{
				{
					Write: map[string]string{"composer.json": manifest(`"tests/a.php"`), "tests/a.php": functions},
					Want:  want{support + ".srcs": "", support + ".autoload_files": `["tests/a.php"]`, support + ".testonly": "True", support + ".visibility": `["//app:__pkg__"]`},
				},
				{
					Write: map[string]string{"composer.json": manifest(`"tests/b.php"`), "tests/b.php": functions}, Remove: []string{"tests/a.php"},
					Want: want{support + ".autoload_files": `["tests/b.php"]`, support + ".testonly": "True", support + ".visibility": `["//app:__pkg__"]`},
				},
				{
					Write: map[string]string{"composer.json": manifest(""), "tests/New.php": "<?php\nclass New_ {}\n"}, Remove: []string{"tests/b.php"},
					Want: want{support + ".srcs": `["tests/New.php"]`, support + ".autoload_files": "", support + ".testonly": "True", support + ".visibility": `["//app:__pkg__"]`},
				},
			},
		},
		{
			name:  "library with its own name",
			build: "php_library(\n    name = \"startup\",\n    autoload_files = [\"a.php\", \"gone.php\"],\n    deps = [\"//app:loaded_by_name\"],\n)\n",
			steps: []fixture.Step{{
				Write: map[string]string{"a.php": functions},
				Want:  want{"startup.autoload_files": `["a.php"]`, "startup.deps": `["//app:loaded_by_name"]`},
			}},
		},
		{
			name:  "labels and generated files stay",
			build: "genrule(\n    name = \"gen\",\n    outs = [\"made.php\"],\n)\n\nphp_library(\n    name = \"demo\",\n    srcs = [\"A.php\"],\n    autoload_files = [\"//other:c.php\", \":a.php\", \"gone.php\", \"made.php\"],\n)\n",
			steps: []fixture.Step{{
				Write: map[string]string{"A.php": "<?php\nclass A {}\n", "a.php": functions},
				Want:  want{"demo.srcs": `["A.php"]`, "demo.autoload_files": `["//other:c.php",":a.php","made.php"]`},
			}},
		},
	} {
		t.Run(tc.name, func(t *testing.T) { fixture.RerunAt(t, NewLanguage, cmp.Or(tc.rel, "pkg/demo"), tc.build, tc.steps...) })
	}
}

func TestGenerateReportsUnreadableAutoloadFiles(t *testing.T) {
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{"pkg/A.php": "<?php\nclass A {}\n", "pkg/functions.php/child": ""})
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte(`php_library(name = "pkg", srcs = ["A.php"], autoload_files = ["functions.php"])`))
	if err != nil {
		t.Fatal(err)
	}
	lang := common.MustAs[*phpLang](NewLanguage())
	result := lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg", File: file, RegularFiles: []string{"A.php"}})
	written := len(result.Gen) == 1 && slices.Equal(result.Gen[0].AttrStrings("autoload_files"), []string{"functions.php"})
	if !written || !strings.Contains(strings.Join(lang.Errors(), "\n"), "read functions.php:") {
		t.Errorf("generated %v, errors = %v, want the library as written and a read error of functions.php", result.Gen, lang.Errors())
	}
}

func TestGenerateReadsThePHPUnitConfig(t *testing.T) {
	build := `php_test(name = "a_test", srcs = ["ATest.php"], bootstrap = "own.php")`
	for name, tc := range map[string]struct{ config, want, set, failure string }{
		"no config keeps the attribute":     {want: "own.php"},
		"a config without a bootstrap wins": {config: "<phpunit/>", set: "//:phpunit_config"},
		"a config in its declared encoding": {config: "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><!-- caf\xe9 --><phpunit/>", set: "//:phpunit_config"},
		"a broken config fails":             {config: "<phpunit", failure: "phpunit.xml"},
		"a Latin-1 config is read":          {config: `<?xml version="1.0" encoding="ISO-8859-1"?><phpunit bootstrap="boot.php"/>`, set: "//:phpunit_config"},
	} {
		t.Run(name, func(t *testing.T) {
			root := t.TempDir()
			files := map[string]string{"pkg/tests/ATest.php": "<?php\nclass ATest extends PHPUnit\\Framework\\TestCase {}\n", "pkg/tests/BUILD.bazel": build}
			if tc.config != "" {
				files["phpunit.xml"] = tc.config
			}
			fixture.WriteAll(t, root, files)
			file, err := rule.LoadFile(filepath.Join(root, "pkg", "tests", "BUILD.bazel"), "pkg/tests")
			if err != nil {
				t.Fatal(err)
			}
			lang := common.MustAs[*phpLang](NewLanguage())
			result := lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root, ValidBuildFileNames: []string{"BUILD.bazel"}}, Dir: filepath.Join(root, "pkg", "tests"), Rel: "pkg/tests", File: file, RegularFiles: []string{"ATest.php"}})
			if errors := strings.Join(lang.Errors(), "\n"); lang.Failed() != (tc.failure != "") || !strings.Contains(errors, tc.failure) {
				t.Fatalf("errors = %q, want %q", errors, tc.failure)
			}
			if tc.failure != "" {
				return
			}
			if len(result.Gen) != 1 {
				t.Fatalf("generated %d rules, want 1", len(result.Gen))
			}
			if got := result.Gen[0].AttrString(bootstrapAttr); got != tc.want {
				t.Errorf("bootstrap = %s, want %s", got, tc.want)
			}
			if got := result.Gen[0].AttrString("config"); got != tc.set {
				t.Errorf("config = %s, want %s", got, tc.set)
			}
		})
	}
}

func TestGenerateReportsInvalidComposerManifest(t *testing.T) {
	files := map[string]string{"composer.json": "{", "pkg/A.php": "<?php\nclass A {}\n", "pkg/docs/notes.txt": ""}
	for rel, want := range map[string]bool{"pkg": true, "pkg/docs": false} {
		root := t.TempDir()
		fixture.WriteAll(t, root, files)
		lang := common.MustAs[*phpLang](NewLanguage())
		var regular []string
		if want {
			regular = []string{"A.php"}
		}
		lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, rel), Rel: rel, RegularFiles: regular})
		if lang.Failed() != want || want && !strings.Contains(strings.Join(lang.Errors(), "\n"), "composer.json") {
			t.Errorf("%s: errors = %v, want a composer.json error %t", rel, lang.Errors(), want)
		}
	}
}

func TestGenerateFollowsSymlinkedSourceDirectoriesOnce(t *testing.T) {
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{
		"shared/Models/User.php":             "<?php\nclass User {}\n",
		"shared/Fixtures/UserTest.php":       "<?php\nclass UserTest extends PHPUnit\\Framework\\TestCase {}\n",
		"pkg/src/Top.php":                    "<?php\nclass Top {}\n",
		"pkg/tests/Unit/PlaceholderTest.php": "<?php\nclass PlaceholderTest extends PHPUnit\\Framework\\TestCase {}\n",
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

func TestFunctionsOfComposerPackages(t *testing.T) {
	const directives = "# gazelle:dx_external composer app/composer.lock.json\n"
	files := map[string]string{
		"composer.lock.json": `{"ecosystem": "composer", "packages": [
			{"name": "acme/debug", "provides": [], "extra": {"composer_functions": ["Debug\\show"]}},
			{"name": "symfony/deprecation-contracts", "provides": [], "extra": {"composer_functions": ["trigger_deprecation"]}}]}`,
		"Main.php": "<?php\nuse function Debug\\show;\n\\trigger_deprecation('acme/app', '1.0', 'Old.');\nshow();\n",
	}
	fixture.CheckMergedDeps(t, NewLanguage, files, directives+"php_library(name = \"main\", srcs = [\"Main.php\"])\n", `["@composer//acme/debug", "@composer//symfony/deprecation-contracts"]`)
}

func TestQuotedClassesOfComposerPackages(t *testing.T) {
	const directives = "# gazelle:dx_external composer app/composer.lock.json\n"
	lock := `{"ecosystem": "composer", "packages": [
		{"name": "acme/http", "provides": ["Acme\\Http", "Shared"]},
		{"name": "acme/log", "provides": ["Acme\\Log", "Shared"]}]}`
	for _, tc := range []struct{ name, source, build, want string }{
		{"package", `'Acme\Http\Client'`, "", `["@composer//acme/http"]`},
		{"also imported", `[new \Acme\Http\Client(), 'Acme\Http\Client', 'Acme\Log\Logger']`, "", `["@composer//acme/http", "@composer//acme/log"]`},
		{"unknown class", `[new \Acme\Http\Client(), 'Gone\Client']`, "", `["@composer//acme/http"]`},
		{"two packages", `[new \Acme\Http\Client(), 'Shared\Client']`, "", `["@composer//acme/http"]`},
		{"class of another target", `[new \Acme\Log\Logger(), 'Acme\Http\Own']`, "php_library(name = \"own\", srcs = [\"Own.php\"])\n", `["@composer//acme/log"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"composer.lock.json": lock, "Own.php": "<?php\nnamespace Acme\\Http;\nclass Own {}\n", "Main.php": "<?php\n$x = " + tc.source + ";\n"}
			fixture.CheckMergedDeps(t, NewLanguage, files, directives+tc.build, tc.want)
		})
	}
}

func TestATestRunsTheLockedPHPUnit(t *testing.T) {
	const (
		directives = "# gazelle:dx_external composer app/composer.lock.json\n"
		second     = "# gazelle:dx_external composer app/other/composer.lock.json\n"
		held       = `{"ecosystem": "composer", "packages": [{"name": "phpunit/phpunit", "provides": []}]}`
		other      = `{"ecosystem": "composer", "packages": [{"name": "acme/log", "provides": ["Acme\\Log"]}]}`
	)
	test := "<?php\nnew \\Own();\nfinal class MainTest extends \\PHPUnit\\Framework\\TestCase {}\n"
	for _, tc := range []struct{ name, directives, lock, second, want string }{
		{"locked", directives, held, "", `[":own", "@composer//phpunit/phpunit"]`},
		{"not locked", directives, other, "", `[":own"]`},
		{"in two locks", directives + second, held, held, `[":own"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"composer.lock.json": tc.lock, "other/composer.lock.json": tc.second, "tests/MainTest.php": test, "Own.php": "<?php\nclass Own {}\n"}
			fixture.CheckMergedDeps(t, NewLanguage, files, tc.directives+"php_library(name = \"own\", srcs = [\"Own.php\"])\n", tc.want)
		})
	}
}

func TestGenerateRejectsTestsBesideProductionCode(t *testing.T) {
	const testCase = "<?php\nclass ATest extends PHPUnit\\Framework\\TestCase {}\n"
	for _, tc := range []struct {
		name, build string
		files       map[string]string
		regular     []string
		want        []string
	}{
		{
			name:  "test beside the code",
			files: map[string]string{"ATest.php": testCase}, regular: []string{"ATest.php"},
			want: []string{"git mv pkg/ATest.php pkg/tests/ATest.php"},
		},
		{
			name:  "test under src",
			files: map[string]string{"src/Unit/ATest.php": testCase},
			want:  []string{"git mv pkg/src/Unit/ATest.php pkg/tests/Unit/ATest.php"},
		},
		{
			name:  "source of a written test",
			build: `php_test(name = "suite", srcs = ["ATest.php"])`,
			files: map[string]string{"ATest.php": "<?php\n"}, regular: []string{"ATest.php"},
			want: []string{"git mv pkg/ATest.php pkg/tests/ATest.php"},
		},
		{
			name:  "library class named like a test",
			files: map[string]string{"src/DefinedTest.php": "<?php\nclass DefinedTest extends App {}\n"},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			dir := filepath.Join(root, "pkg")
			fixture.WriteAll(t, dir, tc.files)
			fixture.Write(t, dir, "BUILD.bazel", tc.build)
			file, err := rule.LoadFile(filepath.Join(dir, "BUILD.bazel"), "pkg")
			if err != nil {
				t.Fatal(err)
			}
			lang := NewLanguage()
			lang.GenerateRules(language.GenerateArgs{
				Config: &config.Config{RepoRoot: root, ValidBuildFileNames: []string{"BUILD.bazel"}},
				Dir:    dir, Rel: "pkg", File: file, RegularFiles: tc.regular,
			})
			got := fixture.Refusals(t, lang)
			for i, message := range got {
				got[i] = message[strings.Index(message, "git mv"):]
			}
			if strings.Join(got, "\n") != strings.Join(tc.want, "\n") {
				t.Errorf("moves = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestDeletedPHPUnitBootstrapIsDropped(t *testing.T) {
	const build = "php_test(\n    name = \"a_test\",\n    srcs = [\"ATest.php\"],\n    bootstrap = \"bootstrap.php\",\n    config = \"//pkg:phpunit_config\",\n)\n"
	fixture.RerunAt(t, NewLanguage, "pkg/tests", build,
		fixture.Step{Write: map[string]string{
			"../phpunit.xml": `<phpunit bootstrap="tests/bootstrap.php"/>`,
			"bootstrap.php":  "<?php\n",
			"ATest.php":      "<?php\nclass ATest extends PHPUnit\\Framework\\TestCase {}\n",
		}, Want: map[string]string{"a_test.bootstrap": `"bootstrap.php"`}},
		fixture.Step{Remove: []string{"bootstrap.php"}, Want: map[string]string{"a_test": TestKind, "a_test.bootstrap": ""}},
	)
}

func TestResolveLoadsALaravelApplicationForItsTestCase(t *testing.T) {
	const directives = "# gazelle:dx_external composer app/composer.lock.json\n"
	files := map[string]string{
		"composer.json":     `{}`,
		"bootstrap/app.php": "<?php\nreturn null;\n",
		"routes/web.php":    "<?php\n",
		"Case.php":          "<?php\nnamespace Tests;\nuse Illuminate\\Foundation\\Testing\\TestCase as Base;\nclass AppCase extends Base {}\n",
		"composer.lock.json": `{"ecosystem": "composer", "packages": [
			{"name": "laravel/framework", "provides": ["Illuminate"]}]}`,
	}
	build := directives +
		"php_library(name = \"boot\", srcs = [\"bootstrap/app.php\"])\n" +
		"php_library(name = \"web\", srcs = [\"routes/web.php\"])\n"
	fixture.CheckMergedDeps(t, NewLanguage, files, build, `[":boot", ":web", "@composer//laravel/framework"]`)
}

func TestResolveLoadsASymfonyApplicationForItsKernelTestCase(t *testing.T) {
	const directives = "# gazelle:dx_external composer app/composer.lock.json\n"
	files := map[string]string{
		"composer.json":            `{"require": {"php": ">=8.2", "symfony/yaml": "^7.4"}, "require-dev": {"symfony/browser-kit": "^7.4"}}`,
		".env":                     "APP_ENV=dev\n",
		".env.test":                "APP_SECRET=test\n",
		"config/bundles.php":       "<?php\nreturn [];\n",
		"config/routes.yaml":       "a: b\n",
		"templates/home.html.twig": "home\n",
		"src/Kernel.php":           "<?php\n",
		"src/Entity/.gitignore":    "",
		"Case.php":                 "<?php\nnamespace App\\Tests;\nuse Symfony\\Bundle\\FrameworkBundle\\Test\\WebTestCase;\nclass AppCase extends WebTestCase {}\n",
		"composer.lock.json": `{"ecosystem": "composer", "packages": [
			{"name": "symfony/framework-bundle", "provides": ["Symfony\\Bundle\\FrameworkBundle"]},
			{"name": "symfony/yaml", "provides": ["Symfony\\Component\\Yaml"]},
			{"name": "symfony/browser-kit", "provides": ["Symfony\\Component\\BrowserKit"]}]}`,
	}
	build := directives +
		"php_library(name = \"boot\", srcs = [\"config/bundles.php\"])\n" +
		"php_library(name = \"kernel\", srcs = [\"src/Kernel.php\"])\n"
	merged := fixture.CheckMergedDeps(t, NewLanguage, files, build,
		`[":boot", ":kernel", "@composer//symfony/browser-kit", "@composer//symfony/framework-bundle", "@composer//symfony/yaml"]`)
	file, err := rule.LoadData("BUILD.bazel", "app", []byte(merged))
	if err != nil {
		t.Fatal(err)
	}
	i := slices.IndexFunc(file.Rules, func(r *rule.Rule) bool { return r.Attr("data") != nil })
	if i < 0 {
		t.Fatalf("no rule has data:\n%s", merged)
	}
	want := []string{".env", ".env.test", "composer.json", "config/routes.yaml", "src/Entity/.gitignore", "templates/home.html.twig"}
	if got := file.Rules[i].AttrStrings("data"); !slices.Equal(got, want) {
		t.Errorf("data = %q, want %q", got, want)
	}
}
