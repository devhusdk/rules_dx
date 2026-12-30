package golang

import (
	"errors"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/buildtools/build"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func importNames(t *testing.T, raw any) []string {
	t.Helper()
	names, ok := common.UnwrapImportSet(raw)
	if !ok {
		t.Fatalf("import set = %#v, want common.ImportSet", raw)
	}
	return names
}

func TestGeneratePackageLevelLibrary(t *testing.T) {
	regular := []string{"demo.go", "helper.go", "notes.txt", "demo_test.go"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":                "module example.com/demo\n",
		"pkg/demo/demo.go":      "package demo\n\nimport \"rules_dx/stuff/thing\"\n",
		"pkg/demo/helper.go":    "package demo\n\nimport \"fmt\"\n",
		"pkg/demo/notes.txt":    "not a source\n",
		"pkg/demo/demo_test.go": "package demo_test\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each (library + package-level test)", len(result.Gen), len(result.Imports))
	}
	lib := result.Gen[0]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Fatalf("library = %s(%s), want go_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "demo.go,helper.go" {
		t.Errorf("library srcs = %q, want demo.go,helper.go", got)
	}
	got := importNames(t, result.Imports[0])
	if strings.Join(got, ",") != "rules_dx/stuff/thing" {
		t.Errorf("library imports = %+v, want [rules_dx/stuff/thing]", got)
	}
	testRule := result.Gen[1]
	if testRule.Kind() != TestKind || testRule.Name() != "demo_test" {
		t.Fatalf("test = %s(%s), want go_test(demo_test)", testRule.Kind(), testRule.Name())
	}
	if got := strings.Join(testRule.AttrStrings("srcs"), ","); got != "demo_test.go" {
		t.Errorf("test srcs = %q, want demo_test.go", got)
	}
	if got := strings.Join(testRule.AttrStrings("embed"), ","); got != ":demo" {
		t.Errorf("test embed = %q, want :demo", got)
	}
	if testImports := importNames(t, result.Imports[1]); len(testImports) != 0 {
		t.Errorf("test imports = %+v, want empty (stdlib-only)", testImports)
	}
}

func TestGenerateTestSourcesExcluded(t *testing.T) {
	regular := []string{"demo.go", "demo_test.go"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":                "module example.com/demo\n",
		"pkg/demo/demo.go":      "package demo\n",
		"pkg/demo/demo_test.go": "package demo_test\n\nimport \"rules_dx/stuff/only_by_test\"\n\nfunc TestX(t *testing.T) {}\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "demo.go" {
		t.Errorf("library srcs = %q, want demo.go", got)
	}
	if got := importNames(t, result.Imports[0]); len(got) != 0 {
		t.Errorf("library imports = %+v, want empty (test-only import stays off the library)", got)
	}
	if got := strings.Join(result.Gen[1].AttrStrings("srcs"), ","); got != "demo_test.go" {
		t.Errorf("test srcs = %q, want demo_test.go", got)
	}
	if got := importNames(t, result.Imports[1]); strings.Join(got, ",") != "rules_dx/stuff/only_by_test" {
		t.Errorf("test imports = %+v, want [rules_dx/stuff/only_by_test]", got)
	}
}

func TestGeneratePackageMainBinary(t *testing.T) {
	regular := []string{"main.go", "main_test.go"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":                "module example.com/demo\n",
		"pkg/demo/main.go":      "package main\n\nfunc main() {}\n",
		"pkg/demo/main_test.go": "package main\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
	}, regular)
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want 2", len(result.Gen))
	}
	if k, n := result.Gen[0].Kind(), result.Gen[0].Name(); k != "go_binary" || n != "demo" {
		t.Errorf("first rule = %s %s, want go_binary demo", k, n)
	}
	if got := result.Gen[0].AttrString("importpath"); got != "" {
		t.Errorf("binary importpath = %q, want none", got)
	}
	if got := strings.Join(result.Gen[1].AttrStrings("srcs"), ","); got != "main.go,main_test.go" {
		t.Errorf("test srcs = %q, want main.go,main_test.go", got)
	}
	if len(result.Gen[1].AttrStrings("embed")) != 0 {
		t.Errorf("test embeds a binary, want no embed")
	}
}

func TestGeneratePackageMainMixedFails(t *testing.T) {
	regular := []string{"demo.go", "main.go"}
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/demo.go": "package demo\n",
		"pkg/demo/main.go": "package main\n\nfunc main() {}\n",
	}, regular)
	fixture.WantRefusal(t, got, "go: pkg/demo: package main is mixed with another package in one directory;")
}

func TestGenerateMixedPackagesWithAFileInNoTargetFails(t *testing.T) {
	existing, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte("load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n\ngo_library(name = \"engine\", srcs = [\"demo.go\"])\n"))
	if err != nil {
		t.Fatal(err)
	}
	l := newLang()
	args := fixture.Args(t, "pkg/demo", map[string]string{
		"pkg/demo/demo.go": "package demo\n",
		"pkg/demo/main.go": "package main\n\nfunc main() {}\n",
	}, []string{"demo.go", "main.go"})
	args.File = existing
	fixture.GenerateAndFinish(l, args)
	fixture.WantRefusal(t, fixture.Refusal(t, l), "go: pkg/demo: package main is mixed with another package in one directory;")
}

func TestGenerateMixedPackagesFail(t *testing.T) {
	regular := []string{"a.go", "b.go"}
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/a.go": "package alpha\n",
		"pkg/demo/b.go": "package beta\n",
	}, regular)
	fixture.WantRefusal(t, got, "go: pkg/demo: mixed packages alpha, beta in one directory;")
}

func TestGenerateBuildIgnoredMainSkipped(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/lib.go", "package demo\n")
	fixture.Write(t, root, "pkg/demo/gen.go", "//go:build ignore\n\npackage main\n\nfunc main() {}\n")
	result := generateAt(t, root, "pkg/demo", []string{"gen.go", "lib.go"})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	if got := result.Gen[0].AttrStrings("srcs"); strings.Join(got, ",") != "lib.go" {
		t.Errorf("srcs = %v, want [lib.go]", got)
	}
}

func TestGenerateToolsTaggedPackageSkipped(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/lib.go", "package demo\n")
	fixture.Write(t, root, "pkg/demo/lib_linux.go", "//go:build linux\n\npackage demo\n")
	fixture.Write(t, root, "pkg/demo/tools.go", "//go:build tools\n\npackage tools\n\nimport _ \"example.test/tool\"\n")
	result := generateAt(t, root, "pkg/demo", []string{"lib.go", "lib_linux.go", "tools.go"})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	if got := result.Gen[0].AttrStrings("srcs"); strings.Join(got, ",") != "lib.go,lib_linux.go" {
		t.Errorf("srcs = %v, want [lib.go lib_linux.go]", got)
	}
	if imports := importNames(t, result.Imports[0]); len(imports) != 0 {
		t.Errorf("imports = %v, want none", imports)
	}
}

func TestGenerateUnixAndWindowsFileSkipped(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/lib.go", "package demo\n")
	fixture.Write(t, root, "pkg/demo/posix_win.go", "//go:build unix && windows\n\npackage other\n")
	result := generateAt(t, root, "pkg/demo", []string{"lib.go", "posix_win.go"})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	if got := result.Gen[0].AttrStrings("srcs"); strings.Join(got, ",") != "lib.go" {
		t.Errorf("srcs = %v, want [lib.go]", got)
	}
}

func TestGenerateBuildIgnoredTestSkipped(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/lib.go", "package demo\n")
	fixture.Write(t, root, "pkg/demo/old_test.go", "//go:build ignore\n\npackage other\n")
	result := generateAt(t, root, "pkg/demo", []string{"lib.go", "old_test.go"})
	if len(result.Gen) != 1 || result.Gen[0].Kind() != LibraryKind {
		t.Fatalf("generated %d rules, want one %s", len(result.Gen), LibraryKind)
	}
}

func TestGenerateCustomTaggedTestKept(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/lib.go", "package demo\n")
	fixture.Write(t, root, "pkg/demo/integration_test.go", "//go:build integration\n\npackage demo\n\nimport \"testing\"\n\nfunc TestIntegration(t *testing.T) {}\n")
	result := generateAt(t, root, "pkg/demo", []string{"lib.go", "integration_test.go"})
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want 2", len(result.Gen))
	}
	for _, r := range result.Gen {
		want := "lib.go"
		if r.Kind() == TestKind {
			want = "integration_test.go"
		}
		if got := strings.Join(r.AttrStrings("srcs"), ","); got != want {
			t.Errorf("%s srcs = %s, want %s", r.Kind(), got, want)
		}
	}
}

func TestGenerateOnlyExcludedSourcesSweep(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/gen.go", "//go:build ignore\n\npackage main\n")
	existing, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte("load(\"@rules_dx//go:defs.bzl\", \"go_library\", \"go_test\")\n\ngo_library(name = \"demo\", srcs = [\"gen.go\"])\n\ngo_test(name = \"demo_test\", srcs = [\"old_test.go\"], embed = [\":demo\"])\n"))
	if err != nil {
		t.Fatal(err)
	}
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"gen.go"},
		File:         existing,
	})
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %v, want none", l.Errors())
	}
	if len(result.Gen) != 0 {
		t.Fatalf("generated %d rules, want 0", len(result.Gen))
	}
	names := map[string]bool{}
	for _, r := range result.Empty {
		names[r.Kind()+":"+r.Name()] = true
	}
	if len(result.Empty) != 2 || !names[LibraryKind+":demo"] || !names[TestKind+":demo_test"] {
		t.Fatalf("empty = %+v, want go_library demo and go_test demo_test swept", result.Empty)
	}
}

func TestGenerateBadBuildConstraintFails(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/lib.go", "package demo\n")
	fixture.Write(t, root, "pkg/demo/bad.go", "//go:build &&\n\npackage demo\n")
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"bad.go", "lib.go"},
	})
	if len(l.Errors()) != 1 {
		t.Fatalf("errors = %v, want one build constraint failure", l.Errors())
	}
	if len(result.Gen) != 0 {
		t.Fatalf("generated %d rules, want 0", len(result.Gen))
	}
}

func TestGenerateInternalAndExternalTestsCoexist(t *testing.T) {
	regular := []string{"demo.go", "internal_test.go", "external_test.go", "helper_test.go"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":                    "module example.com/demo\n",
		"pkg/demo/demo.go":          "package demo\n",
		"pkg/demo/internal_test.go": "package demo\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
		"pkg/demo/external_test.go": "package demo_test\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
		"pkg/demo/helper_test.go":   "package demo\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
	}, regular)
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want 2 (library + one package-level test)", len(result.Gen))
	}
	testRule := result.Gen[1]
	if testRule.Kind() != TestKind || testRule.Name() != "demo_test" {
		t.Fatalf("test = %s(%s), want go_test(demo_test)", testRule.Kind(), testRule.Name())
	}
	if got := strings.Join(testRule.AttrStrings("srcs"), ","); got != "external_test.go,helper_test.go,internal_test.go" {
		t.Errorf("test srcs = %q, want sorted package-level set", got)
	}
	if got := strings.Join(testRule.AttrStrings("embed"), ","); got != ":demo" {
		t.Errorf("test embed = %q, want :demo", got)
	}
}

func TestGenerateTestMainAndSharedImport(t *testing.T) {
	regular := []string{"demo.go", "main_test.go", "extra_test.go"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":                 "module example.com/demo\n",
		"pkg/demo/demo.go":       "package demo\n\nimport \"rules_dx/stuff/shared\"\n",
		"pkg/demo/main_test.go":  "package demo\n\nimport (\n\"testing\"\n\"rules_dx/stuff/shared\"\n\"rules_dx/stuff/only_by_test\"\n)\n\nfunc TestMain(m *testing.M) {}\n",
		"pkg/demo/extra_test.go": "package demo_test\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
	}, regular)
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want 2", len(result.Gen))
	}
	if got := importNames(t, result.Imports[0]); strings.Join(got, ",") != "rules_dx/stuff/shared" {
		t.Errorf("library imports = %+v, want [rules_dx/stuff/shared]", got)
	}
	if got := importNames(t, result.Imports[1]); strings.Join(got, ",") != "rules_dx/stuff/only_by_test" {
		t.Errorf("test imports = %+v, want [rules_dx/stuff/only_by_test]", got)
	}
}

func TestGenerateLibraryOnlyWithoutTestSources(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":           "module example.com/demo\n",
		"pkg/demo/demo.go": "package demo\n",
	}, []string{"demo.go"})
	if len(result.Gen) != 1 || len(result.Imports) != 1 {
		t.Fatalf("generated %d rules, want 1 (no test without *_test.go)", len(result.Gen))
	}
	if result.Gen[0].Kind() != LibraryKind {
		t.Errorf("rule = %s, want go_library", result.Gen[0].Kind())
	}
}

func TestGenerateTestOnlyDir(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":                "module example.com/demo\n",
		"pkg/demo/demo_test.go": "package demo_test\n\nimport (\n\t\"testing\"\n\n\t\"rules_dx/stuff/thing\"\n)\n\nfunc TestX(t *testing.T) {}\n",
	}, []string{"demo_test.go"})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want the go_test alone", len(result.Gen))
	}
	got := result.Gen[0]
	if got.Kind() != TestKind || got.Name() != "demo_test" || got.Attr("embed") != nil || got.Attr("data") != nil {
		t.Fatalf("test = %s(%s) embed %v data %v, want go_test(demo_test) without either", got.Kind(), got.Name(), got.AttrStrings("embed"), got.Attr("data"))
	}
	if imports := importNames(t, result.Imports[0]); strings.Join(imports, ",") != "rules_dx/stuff/thing" {
		t.Errorf("test imports = %+v, want [rules_dx/stuff/thing]", imports)
	}
}

func TestGenerateTestOnlyDirOfTwoPackagesFails(t *testing.T) {
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/a_test.go": "package a\n",
		"pkg/demo/b_test.go": "package b_test\n",
	}, []string{"a_test.go", "b_test.go"})
	fixture.WantRefusal(t, got, "go: pkg/demo: mixed packages a, b in one directory;")
}

func TestGenerateTestData(t *testing.T) {
	for _, tc := range []struct {
		name, file string
		want       bool
	}{
		{"a file", "testdata/a.txt", true},
		{"a nested file", "testdata/deep/a.txt", true},
		{"a package of its own", "testdata/BUILD.bazel", false},
		{"no folder", "notes/a.txt", false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			result := fixture.Generate(t, NewLanguage(), map[string]string{
				"go.mod":                "module example.com/demo\n",
				"pkg/demo/demo.go":      "package demo\n",
				"pkg/demo/demo_test.go": "package demo\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
				"pkg/demo/" + tc.file:   "x\n",
			}, []string{"demo.go", "demo_test.go"})
			if got := result.Gen[1].Attr("data") != nil; got != tc.want {
				t.Errorf("data set = %t, want %t", got, tc.want)
			}
		})
	}
}

func TestGenerateMismatchedTestPackageFails(t *testing.T) {
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/demo.go":      "package demo\n",
		"pkg/demo/demo_test.go": "package other\n",
	}, []string{"demo.go", "demo_test.go"})
	fixture.WantRefusal(t, got, "go: pkg/demo: demo_test.go declares package other, want demo or demo_test;")
}

func TestGenerateTestKindMismatchFails(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"pkg/demo/demo.go":      "package demo\n",
		"pkg/demo/demo_test.go": "package demo_test\n\nfunc TestX(t *testing.T) {}\n",
	} {
		fixture.Write(t, root, name, content)
	}
	existing := rule.EmptyFile("BUILD.bazel", "")
	bin := rule.NewRule("go_binary", "demo_test")
	existing.Rules = append(existing.Rules, bin)
	lang := NewLanguage()
	result := lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"demo.go", "demo_test.go"},
		File:         existing,
	})
	if len(result.Gen) != 0 {
		t.Fatalf("generated %d rules over a test kind mismatch, want 0 with a recorded failure", len(result.Gen))
	}
	fixture.WantRefusal(t, fixture.Refusal(t, lang), "go: pkg/demo: target name \"demo_test\" is claimed by generated go_test(pkg/demo) and existing go_binary")
}

func TestGenerateStaleTargetsSwept(t *testing.T) {
	const build = `load("@rules_dx//go:defs.bzl", "go_bench", "go_library", "go_test")

go_library(name = "demo", srcs = ["demo.go"])

go_test(name = "demo_test", srcs = ["demo_test.go"], embed = [":demo"])

go_bench(name = "demo_bench", srcs = ["demo_test.go"], embed = [":demo"])
`
	for _, tc := range []struct {
		name, test string
		gen, empty []string
	}{
		{"no tests", "", []string{"demo"}, []string{"demo_test", "demo_bench"}},
		{"no benchmarks", "package demo\n\nfunc TestBenchmark(t *testing.T) {}\n", []string{"demo", "demo_test"}, []string{"demo_bench"}},
		{"syntax error", "package demo\n\nfunc broken() { x := }\n\nfunc BenchmarkParse(b *testing.B) {}\n", []string{"demo", "demo_test", "demo_bench"}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files, regular := map[string]string{"go.mod": "module example.com/demo\n", "pkg/demo/demo.go": "package demo\n"}, []string{"demo.go"}
			if tc.test != "" {
				files["pkg/demo/demo_test.go"] = tc.test
				regular = append(regular, "demo_test.go")
			}
			args := fixture.Args(t, "pkg/demo", files, regular)
			var err error
			if args.File, err = rule.LoadData("BUILD.bazel", "pkg/demo", []byte(build)); err != nil {
				t.Fatal(err)
			}
			result := NewLanguage().GenerateRules(args)
			names := func(rules []*rule.Rule) []string {
				var out []string
				for _, r := range rules {
					out = append(out, r.Name())
				}
				return out
			}
			if got := names(result.Gen); !slices.Equal(got, tc.gen) {
				t.Errorf("generated %q, want %q", got, tc.gen)
			}
			if got := names(result.Empty); !slices.Equal(got, tc.empty) {
				t.Errorf("empty = %q, want %q", got, tc.empty)
			}
		})
	}
}

func TestGoImportPathUsesModfile(t *testing.T) {
	for _, tc := range []struct {
		gomod string
		want  string
		ok    bool
	}{
		{"module example.com/adopt-go\n\ngo 1.26\n", "example.com/adopt-go/pkg/demo", true},
		{"// leading comment\nmodule example.com/x // trailing\n", "example.com/x/pkg/demo", true},
		{"module \"example.com/quoted\"\n", "example.com/quoted/pkg/demo", true},
		{"go 1.26\n", "", false},
		{"", "", false},
	} {
		root := t.TempDir()
		fixture.Write(t, root, "go.mod", tc.gomod)
		got, ok := goImportPath(&config.Config{RepoRoot: root}, "pkg/demo", newLang())
		if got != tc.want || ok != tc.ok {
			t.Errorf("goImportPath(%q) = %q,%v, want %q,%v", tc.gomod, got, ok, tc.want, tc.ok)
		}
	}
}

func TestGenerateImportPathFromGoMod(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"go.mod":           "module example.com/adopt-go\n\ngo 1.26\n",
		"pkg/demo/demo.go": "package demo\n",
	} {
		fixture.Write(t, root, name, content)
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"demo.go"},
	})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	if got := result.Gen[0].AttrString("importpath"); got != "example.com/adopt-go/pkg/demo" {
		t.Errorf("importpath = %q, want example.com/adopt-go/pkg/demo", got)
	}
}

func TestGenerateImportPathModuleRoot(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"pkg/demo/go.mod":  "module example.com/demo\n",
		"pkg/demo/demo.go": "package demo\n",
	} {
		fixture.Write(t, root, name, content)
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"demo.go"},
	})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	if got := result.Gen[0].AttrString("importpath"); got != "example.com/demo" {
		t.Errorf("importpath = %q, want example.com/demo", got)
	}
}

func TestGenerateNewLibraryWithoutGoModFails(t *testing.T) {
	lang := newLang()
	root := t.TempDir()
	fixture.Write(t, root, "demo.go", "package demo\n")
	result := lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          root,
		RegularFiles: []string{"demo.go"},
	})
	if len(result.Gen) != 0 || len(result.Empty) != 0 || !lang.Failed() {
		t.Fatalf("result = %+v, errors = %v, want a failure and no rules", result, lang.Errors())
	}
}

func TestImportsExportImportpath(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(LibraryKind, "lib")
	lib.SetAttr("srcs", []string{"impl.go", "more.go", "impl_test.go"})
	lib.SetAttr("importpath", "example.test/demo/lib")
	imports := lang.Imports(&config.Config{}, lib, nil)
	if len(imports) != 1 || imports[0].Lang != languageName || imports[0].Imp != "example.test/demo/lib" {
		t.Errorf("imports = %+v, want the library importpath only", imports)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule("filegroup", "demo"), nil); got != nil {
		t.Errorf("other-kind imports = %+v, want nil", got)
	}
	bare := rule.NewRule(LibraryKind, "bare")
	bare.SetAttr("srcs", []string{"bare.go"})
	if got := lang.Imports(&config.Config{}, bare, nil); got != nil {
		t.Errorf("importpath-less imports = %+v, want nil", got)
	}
	testRule := rule.NewRule(TestKind, "lib_test")
	testRule.SetAttr("importpath", "example.test/demo/lib")
	if got := lang.Imports(&config.Config{}, testRule, nil); got != nil {
		t.Errorf("test imports = %+v, want nil (tests are never dependencies)", got)
	}
}

type indexEntry struct {
	pkg        string
	name       string
	importpath string
}

func resolverIndex(lang *goLang, entries ...indexEntry) *resolve.RuleIndex {
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		if _, ok := goKinds[r.Kind()]; ok {
			return lang
		}
		return nil
	})
	for _, entry := range entries {
		r := rule.NewRule(LibraryKind, entry.name)
		r.SetAttr("srcs", []string{"impl.go"})
		r.SetAttr("importpath", entry.importpath)
		index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(entry.pkg, "BUILD.bazel"), entry.pkg))
	}
	index.Finish()
	return index
}

func TestResolveBranches(t *testing.T) {
	l := newLang()
	index := resolverIndex(l,
		indexEntry{"lib/b", "b", "example.test/lib/b"},
		indexEntry{"lib/a", "a", "example.test/lib/a"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	r := rule.NewRule(LibraryKind, "app")
	l.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"example.test/lib/b", "example.test/lib/a"}), label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib/a,//lib/b" {
		t.Errorf("resolved deps = %q", got)
	}

	self := rule.NewRule(LibraryKind, "a")
	l.Resolve(cfg, index, nil, self, common.WrapImportSet([]string{"example.test/lib/a"}), label.New("", "lib/a", "a"))
	if self.Attr("deps") != nil {
		t.Errorf("self dependency was emitted: %v", self.AttrStrings("deps"))
	}

	otherKind := rule.NewRule("filegroup", "other")
	l.Resolve(cfg, index, nil, otherKind, common.WrapImportSet([]string{"example.test/lib/a"}), label.New("", "app", "other"))
	if otherKind.Attr("deps") != nil {
		t.Errorf("non-library resolution emitted deps = %v", otherKind.AttrStrings("deps"))
	}

	std := rule.NewRule(LibraryKind, "uses_std")
	l.Resolve(cfg, index, nil, std, common.WrapImportSet([]string{"fmt"}), label.New("", "app", "uses_std"))
	if std.Attr("deps") != nil || len(l.Errors()) != 0 {
		t.Errorf("stdlib resolution = %v, errors = %v", std.AttrStrings("deps"), l.Errors())
	}

	hand := rule.NewRule(LibraryKind, "hand")
	hand.SetAttr("deps", []string{":kept"})
	l.Resolve(cfg, index, nil, hand, common.WrapImportSet([]string{"example.test/lib/a"}), label.New("", "app", "hand"))
	if got := strings.Join(hand.AttrStrings("deps"), ","); got != "//lib/a,:kept" {
		t.Errorf("merged deps = %q", got)
	}

	l.Resolve(cfg, index, nil, rule.NewRule(LibraryKind, "unknown"), common.WrapImportSet([]string{"example.test/unknown"}), label.New("", "app", "unknown"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "unresolved import") || !strings.Contains(l.Errors()[0], `or add "# gazelle:dx_ignore_import go example.test/unknown" to app/BUILD.bazel`) {
		t.Errorf("unresolved errors = %v", l.Errors())
	}
	l.Resolve(cfg, index, nil, r, nil, label.New("", "app", "app"))
}

func TestResolveExternalGoMod(t *testing.T) {
	l := newLang()
	cfg := fixture.ResolverConfig(t, nil)
	cfg.RepoRoot = t.TempDir()
	fixture.Write(t, cfg.RepoRoot, "go.mod", "module example.test\n\ngo 1.22\n\nrequire (\n\tgithub.com/google/go-cmp v0.6.0\n\tgithub.com/ind/only v1.0.0 // indirect\n\tgithub.com/ignored/mod v1.0.0\n)\n")
	for _, want := range []string{"dx_ignore_import", "dx_external"} {
		if !slices.Contains(l.KnownDirectives(), want) {
			t.Errorf("directives = %v, missing %q", l.KnownDirectives(), want)
		}
	}
	l.Configure(cfg, "", nil)
	file, err := rule.LoadData("BUILD.bazel", "app", []byte("# gazelle:dx_ignore_import go github.com/ignored/mod/pkg\n"))
	if err != nil {
		t.Fatal(err)
	}
	l.Configure(cfg, "app", file)
	r := rule.NewRule(LibraryKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, common.WrapImportSet([]string{"github.com/google/go-cmp/cmp", "github.com/ignored/mod/pkg"}), label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "@com_github_google_go_cmp//cmp" {
		t.Errorf("go.mod deps = %q", got)
	}
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %v", l.Errors())
	}
	if entry := common.MatchingIgnore(cfg, languageName, "github.com/ignored/mod/pkg"); entry == nil || !entry.Used() {
		t.Errorf("ignore beat go.mod but was not marked used: %+v", entry)
	}
	l.Resolve(cfg, resolverIndex(l), nil, rule.NewRule(LibraryKind, "app"), common.WrapImportSet([]string{"github.com/ind/only/x", "github.com/unrequired/y"}), label.New("", "app", "app"))
	errs := l.Errors()
	if len(errs) != 2 || !strings.Contains(errs[0], "only an indirect require") || !strings.Contains(errs[1], `unresolved import "github.com/unrequired/y"; add a go_library with that importpath, require its module directly in go.mod`) {
		t.Errorf("errors = %v", errs)
	}
}

func TestResolveGoModTargetNames(t *testing.T) {
	cases := []struct {
		name, module, imp, want string
	}{
		{"module gazelle names go_default_library", "", "github.com/google/cel-go/cel", "@com_github_google_cel_go//cel:go_default_library"},
		{"renamed module gazelle names go_default_library", "", "cel.dev/cel-go/cel", "@dev_cel_cel_go//cel:go_default_library"},
		{"override asks for go_default_library", `go_deps.gazelle_override(path = "example.org/old", directives = ["gazelle:go_naming_convention go_default_library"])`, "example.org/old/pkg", "@org_example_old//pkg:go_default_library"},
		{"override drops the default", `go_deps.gazelle_override(path = "github.com/google/cel-go", directives = ["gazelle:proto disable"])`, "github.com/google/cel-go/cel", "@com_github_google_cel_go//cel"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			l := newLang()
			cfg := fixture.ResolverConfig(t, nil)
			cfg.RepoRoot = t.TempDir()
			fixture.Write(t, cfg.RepoRoot, "go.mod", "module example.test\n\ngo 1.22\n\nrequire (\n\tcel.dev/cel-go v0.32.0\n\tgithub.com/google/cel-go v0.26.1\n\texample.org/old v1.0.0\n)\n")
			fixture.Write(t, cfg.RepoRoot, "MODULE.bazel", "go_deps = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\")\n"+c.module+"\n")
			l.Configure(cfg, "", nil)
			r := rule.NewRule(LibraryKind, "app")
			l.Resolve(cfg, resolverIndex(l), nil, r, common.WrapImportSet([]string{c.imp}), label.New("", "app", "app"))
			if got := strings.Join(r.AttrStrings("deps"), ","); got != c.want {
				t.Errorf("deps = %q, want %q, errors %v", got, c.want, l.Errors())
			}
		})
	}
}

func TestResolveGoModulesThatBazelModulesProvide(t *testing.T) {
	cases := []struct {
		name, imp, want string
		modules         map[string]string
	}{
		{"rules_go package", "github.com/bazelbuild/rules_go/go/tools/bazel", "@io_bazel//go/tools/bazel", map[string]string{"rules_go": "io_bazel"}},
		{"gazelle package", "github.com/bazelbuild/bazel-gazelle/language", "@bazel_gazelle//language", map[string]string{"gazelle": "bazel_gazelle"}},
		{"gazelle major version", "github.com/bazel-contrib/bazel-gazelle/v2/rule", "@gazelle//v2/rule", map[string]string{"gazelle": "gazelle"}},
		{"no bazel_dep keeps the Go repository", "github.com/bazelbuild/bazel-gazelle/language", "@com_github_bazelbuild_bazel_gazelle//language", nil},
		{"longer name is another module", "github.com/bazelbuild/rules_go_extra/pkg", "@com_github_bazelbuild_rules_go_extra//pkg", map[string]string{"rules_go": "rules_go"}},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			l := newLang()
			cfg := fixture.ResolverConfig(t, nil)
			cfg.RepoRoot = t.TempDir()
			cfg.ModuleToApparentName = func(module string) string { return c.modules[module] }
			fixture.Write(t, cfg.RepoRoot, "go.mod", "module example.test\n\ngo 1.22\n\nrequire (\n\tgithub.com/bazelbuild/rules_go v0.66.0\n\tgithub.com/bazelbuild/rules_go_extra v1.0.0\n\tgithub.com/bazelbuild/bazel-gazelle v0.45.0\n\tgithub.com/bazel-contrib/bazel-gazelle/v2 v2.0.0\n)\n")
			l.Configure(cfg, "", nil)
			r := rule.NewRule(LibraryKind, "app")
			l.Resolve(cfg, resolverIndex(l), nil, r, common.WrapImportSet([]string{c.imp}), label.New("", "app", "app"))
			if got := strings.Join(r.AttrStrings("deps"), ","); got != c.want {
				t.Errorf("deps = %q, want %q, errors %v", got, c.want, l.Errors())
			}
		})
	}
}

func TestResolveDuplicateLeafPackagesStayDistinct(t *testing.T) {
	l := newLang()
	index := resolverIndex(l,
		indexEntry{"a/lib", "lib", "example.test/demo/a/lib"},
		indexEntry{"b/lib", "lib", "example.test/demo/b/lib"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	r := rule.NewRule(LibraryKind, "app")
	l.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"example.test/demo/a/lib", "example.test/demo/b/lib"}), label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//a/lib,//b/lib" {
		t.Errorf("deps = %q, want //a/lib,//b/lib", got)
	}
	only := rule.NewRule(LibraryKind, "only")
	l.Resolve(cfg, index, nil, only, common.WrapImportSet([]string{"example.test/demo/b/lib"}), label.New("", "app", "only"))
	if got := strings.Join(only.AttrStrings("deps"), ","); got != "//b/lib" {
		t.Errorf("deps = %q, want //b/lib", got)
	}
	l.Resolve(cfg, index, nil, rule.NewRule(LibraryKind, "leaf"), common.WrapImportSet([]string{"lib"}), label.New("", "app", "leaf"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], `unresolved import "lib"`) {
		t.Errorf("leaf import errors = %v, want unresolved", l.Errors())
	}
}

func TestResolveLeafMappingIsNotReinterpreted(t *testing.T) {
	l := newLang()
	cfg := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "go go lib //lib"}})
	r := rule.NewRule(LibraryKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, common.WrapImportSet([]string{"example.test/demo/lib"}), label.New("", "app", "app"))
	if r.Attr("deps") != nil {
		t.Errorf("leaf mapping applied to a qualified import: %v", r.AttrStrings("deps"))
	}
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "# gazelle:resolve go lib //lib names only the last path element") {
		t.Errorf("errors = %v, want leaf mapping failure", l.Errors())
	}
	exact := rule.NewRule(LibraryKind, "exact")
	l.Resolve(cfg, resolverIndex(l), nil, exact, common.WrapImportSet([]string{"lib"}), label.New("", "app", "exact"))
	if got := strings.Join(exact.AttrStrings("deps"), ","); got != "//lib" || len(l.Errors()) != 1 {
		t.Errorf("exact leaf import deps = %q, errors = %v", got, l.Errors())
	}
}

func TestResolveTestBranches(t *testing.T) {
	l := newLang()
	index := resolverIndex(l,
		indexEntry{"lib/sib", "sib", "example.test/lib/sib"},
		indexEntry{"pkg/demo", "demo", "example.test/pkg/demo"},
	)
	cfg := fixture.ResolverConfig(t, nil)

	sib := rule.NewRule(TestKind, "demo_test")
	l.Resolve(cfg, index, nil, sib, common.WrapImportSet([]string{"example.test/lib/sib"}), label.New("", "pkg/demo", "demo_test"))
	if got := strings.Join(sib.AttrStrings("deps"), ","); got != "//lib/sib" {
		t.Errorf("test sibling deps = %q, want //lib/sib", got)
	}

	self := rule.NewRule(TestKind, "demo_test")
	self.SetAttr("embed", []string{":demo"})
	l.Resolve(cfg, index, nil, self, common.WrapImportSet([]string{"example.test/pkg/demo"}), label.New("", "pkg/demo", "demo_test"))
	if self.Attr("deps") != nil {
		t.Errorf("same-package test dep was emitted: %v", self.AttrStrings("deps"))
	}

	std := rule.NewRule(TestKind, "uses_std_test")
	l.Resolve(cfg, index, nil, std, common.WrapImportSet([]string{"fmt"}), label.New("", "pkg/demo", "uses_std_test"))
	if std.Attr("deps") != nil || len(l.Errors()) != 0 {
		t.Errorf("stdlib test resolution = %v, errors = %v", std.AttrStrings("deps"), l.Errors())
	}
	l.Resolve(cfg, index, nil, rule.NewRule(TestKind, "unknown_test"), common.WrapImportSet([]string{"example.test/unknown"}), label.New("", "pkg/demo", "unknown_test"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "unresolved import") {
		t.Errorf("unresolved test errors = %v", l.Errors())
	}
}

func TestResolveTestKeepsNonEmbeddedSamePackageDeps(t *testing.T) {
	from := label.New("", "pkg", "pkg_test")
	cases := []struct {
		name    string
		mapping string
		embed   []string
		want    string
	}{
		{"external same package", "go helper @other//pkg:helper", []string{":pkg"}, "@other//pkg:helper"},
		{"external different package", "go helper @other//different:helper", []string{":pkg"}, "@other//different:helper"},
		{"same repo distinct library", "go helper //pkg:helper", []string{":pkg"}, ":helper"},
		{"embedded library", "go helper //pkg:pkg", []string{":pkg"}, ""},
		{"embedded library absolute", "go helper //pkg:pkg", []string{"//pkg:pkg"}, ""},
		{"self reference", "go helper //pkg:pkg_test", []string{":pkg"}, ""},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			l := newLang()
			cfg := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: tc.mapping}})
			r := rule.NewRule(TestKind, "pkg_test")
			r.SetAttr("embed", tc.embed)
			l.Resolve(cfg, resolverIndex(l), nil, r, common.WrapImportSet([]string{"helper"}), from)
			if got := strings.Join(r.AttrStrings("deps"), ","); got != tc.want {
				t.Errorf("deps = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestResolveIndexedTestKeepsNonEmbeddedSamePackageDeps(t *testing.T) {
	l := newLang()
	index := resolverIndex(l,
		indexEntry{"pkg", "pkg", "example.test/pkg"},
		indexEntry{"pkg", "helper", "example.test/pkg/helper"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	r := rule.NewRule(TestKind, "pkg_test")
	r.SetAttr("embed", []string{":pkg"})
	l.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"example.test/pkg", "example.test/pkg/helper"}), label.New("", "pkg", "pkg_test"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != ":helper" {
		t.Errorf("deps = %q, want :helper", got)
	}
}

func TestResolveAmbiguousFails(t *testing.T) {
	l := newLang()
	index := resolverIndex(l,
		indexEntry{"lib/one", "dup", "example.test/dup"},
		indexEntry{"lib/two", "dup", "example.test/dup"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	l.Resolve(cfg, index, nil, rule.NewRule(LibraryKind, "app"), common.WrapImportSet([]string{"example.test/dup"}), label.New("", "app", "app"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "ambiguous import") {
		t.Errorf("ambiguous errors = %v", l.Errors())
	}
}

func TestGenerateCgoStaysHandwritten(t *testing.T) {
	regular := []string{"cgo.go", "helper.go"}
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/cgo.go":    "package demo\n\nimport \"C\"\n",
		"pkg/demo/helper.go": "package demo\n",
	}, regular)
	fixture.WantRefusal(t, got, "go: pkg/demo: cgo.go imports cgo (\"C\");")
}

func TestGenerateCgoTestStaysHandwritten(t *testing.T) {
	regular := []string{"demo.go", "cgo_test.go"}
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/demo.go":     "package demo\n",
		"pkg/demo/cgo_test.go": "package demo_test\n\nimport \"C\"\n\nfunc TestX(t *testing.T) {}\n",
	}, regular)
	fixture.WantRefusal(t, got, "go: pkg/demo: cgo_test.go imports cgo (\"C\");")
}

func TestGeneratePureGoScopeHasNoCgoRaceAttrs(t *testing.T) {
	regular := []string{"demo.go", "demo_test.go"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":                "module example.com/demo\n",
		"pkg/demo/demo.go":      "package demo\n",
		"pkg/demo/demo_test.go": "package demo_test\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
	}, regular)
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want 2", len(result.Gen))
	}
	for _, r := range result.Gen {
		for _, attr := range []string{"cgo", "pure", "race", "msan", "static", "goos", "goarch", "gotags", "cdeps", "copts", "cxxopts", "clinkopts", "cppopts"} {
			if r.Attr(attr) != nil {
				t.Errorf("%s(%s) carries %q, want pure-Go scope without cgo/race attrs", r.Kind(), r.Name(), attr)
			}
		}
	}
}

func generateAt(t *testing.T, root, rel string, regular []string) language.GenerateResult {
	t.Helper()
	if _, err := os.Stat(filepath.Join(root, "go.mod")); errors.Is(err, fs.ErrNotExist) {
		fixture.Write(t, root, "go.mod", "module example.com/demo\n")
	}
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, filepath.FromSlash(rel)),
		Rel:          rel,
		RegularFiles: regular,
	})
	if len(l.Errors()) != 0 {
		t.Fatalf("generate %s: %v", rel, l.Errors())
	}
	return result
}

func resolveGenerated(t *testing.T, root string, libSources []string) (string, string) {
	t.Helper()
	l := newLang()
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		if _, ok := goKinds[r.Kind()]; ok {
			return l
		}
		return nil
	})
	generated := map[string]language.GenerateResult{
		"lib":   generateAt(t, root, "lib", libSources),
		"a/lib": generateAt(t, root, "a/lib", []string{"a.go"}),
		"b/lib": generateAt(t, root, "b/lib", []string{"b.go"}),
		"app":   generateAt(t, root, "app", []string{"app.go", "app_test.go"}),
	}
	for rel, result := range generated {
		for _, r := range result.Gen {
			index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(rel, "BUILD.bazel"), rel))
		}
	}
	index.Finish()
	cfg := fixture.ResolverConfig(t, nil)
	for rel, result := range generated {
		for i, r := range result.Gen {
			l.Resolve(cfg, index, nil, r, result.Imports[i], label.New("", rel, r.Name()))
		}
	}
	if len(l.Errors()) != 0 {
		t.Fatalf("resolve errors = %v", l.Errors())
	}
	if deps := generated["lib"].Gen[1].Attr("deps"); deps != nil {
		t.Errorf("external test of its own package gained deps %v", generated["lib"].Gen[1].AttrStrings("deps"))
	}
	app := generated["app"]
	return strings.Join(app.Gen[0].AttrStrings("deps"), ","), strings.Join(app.Gen[1].AttrStrings("deps"), ",")
}

func TestGeneratedLibraryResolvesByImportpathAcrossRenames(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"go.mod":           "module example.test/demo\n\ngo 1.26\n",
		"lib/impl.go":      "package lib\n",
		"lib/more.go":      "package lib\n\nimport \"strings\"\n\nvar _ = strings.ToUpper\n",
		"lib/impl_test.go": "package lib_test\n\nimport _ \"example.test/demo/lib\"\n\nfunc TestX(t *testing.T) {}\n",
		"a/lib/a.go":       "package lib\n",
		"b/lib/b.go":       "package lib\n",
		"app/app.go":       "package app\n\nimport (\n\t_ \"example.test/demo/a/lib\"\n\t_ \"example.test/demo/lib\"\n)\n",
		"app/app_test.go":  "package app\n\nimport _ \"example.test/demo/b/lib\"\n\nfunc TestX(t *testing.T) {}\n",
	} {
		fixture.Write(t, root, name, content)
	}
	libDeps, testDeps := resolveGenerated(t, root, []string{"impl.go", "impl_test.go", "more.go"})
	if libDeps != "//a/lib,//lib" || testDeps != "//b/lib" {
		t.Fatalf("deps = %q / %q, want //a/lib,//lib / //b/lib", libDeps, testDeps)
	}
	if err := os.Rename(filepath.Join(root, "lib", "impl.go"), filepath.Join(root, "lib", "renamed.go")); err != nil {
		t.Fatal(err)
	}
	libDeps, testDeps = resolveGenerated(t, root, []string{"impl_test.go", "more.go", "renamed.go"})
	if libDeps != "//a/lib,//lib" || testDeps != "//b/lib" {
		t.Fatalf("deps after rename = %q / %q, want //a/lib,//lib / //b/lib", libDeps, testDeps)
	}
}

func TestGenerateRootPackage(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "go.mod", "module example.com/root/v2\n\ngo 1.26\n")
	fixture.Write(t, root, "root.go", "package root\n")
	fixture.Write(t, root, "root_test.go", "package root\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n")
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root, RepoName: "demo-repo"},
		Dir:          root,
		Rel:          "",
		RegularFiles: []string{"go.mod", "root.go", "root_test.go"},
	})
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want go_library and go_test", len(result.Gen))
	}
	if lib := result.Gen[0]; lib.Kind() != LibraryKind || lib.Name() != "root" || lib.AttrString("importpath") != "example.com/root/v2" {
		t.Fatalf("library = %s(%s, importpath=%s), want go_library(root, example.com/root/v2)", lib.Kind(), lib.Name(), lib.AttrString("importpath"))
	}
	if test := result.Gen[1]; test.Kind() != TestKind || test.Name() != "root_test" {
		t.Fatalf("test = %s(%s), want go_test(root_test)", test.Kind(), test.Name())
	}
}

func TestGoRootHint(t *testing.T) {
	cases := map[string]string{
		"module example.com/root/v2\n": "root",
		"module example.com/widget\n":  "widget",
		"module v3\n":                  "v3",
	}
	for mod, want := range cases {
		root := t.TempDir()
		fixture.Write(t, root, "go.mod", mod)
		if got := goRootHint(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root}, newLang()); got != want {
			t.Errorf("goRootHint(%q) = %q, want %q", mod, got, want)
		}
	}
	if got := goRootHint(language.GenerateArgs{Rel: "pkg", Config: &config.Config{RepoRoot: t.TempDir()}}, newLang()); got != "" {
		t.Errorf("goRootHint(pkg) = %q, want empty", got)
	}
	if got := goRootHint(language.GenerateArgs{}, newLang()); got != "" {
		t.Errorf("goRootHint(nil config) = %q, want empty", got)
	}
}

func TestGenerateBenchmarkNextToTest(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":                "module example.com/demo\n",
		"pkg/demo/demo.go":      "package demo\n",
		"pkg/demo/demo_test.go": "package demo\n\nimport \"testing\"\n\nfunc BenchmarkParse(b *testing.B) {}\n",
	}, []string{"demo.go", "demo_test.go"})
	if len(result.Gen) != 3 || len(result.Imports) != 3 {
		t.Fatalf("generated %d rules and %d import sets, want 3 each", len(result.Gen), len(result.Imports))
	}
	bench := result.Gen[2]
	if bench.Kind() != BenchmarkKind || bench.Name() != "demo_bench" {
		t.Fatalf("benchmark = %s(%s), want go_bench(demo_bench)", bench.Kind(), bench.Name())
	}
	if got := strings.Join(bench.AttrStrings("srcs"), ","); got != "demo_test.go" {
		t.Errorf("benchmark srcs = %q, want demo_test.go", got)
	}
	if got := strings.Join(bench.AttrStrings("embed"), ","); got != ":demo" {
		t.Errorf("benchmark embed = %q, want :demo", got)
	}
}

func TestGenerateNoBenchmarkWithoutBenchmarkFunc(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":                "module example.com/demo\n",
		"pkg/demo/demo.go":      "package demo\n",
		"pkg/demo/demo_test.go": "package demo\n\nimport \"testing\"\n\nfunc benchmarkParse(b *testing.B) {}\n\nfunc Benchmarkparse(b *testing.B) {}\n\nfunc BenchmarkX(t *testing.T) {}\n\nfunc TestX(t *testing.T) {}\n",
	}, []string{"demo.go", "demo_test.go"})
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want 2 (library + test)", len(result.Gen))
	}
}

func TestGenerateJSWasmFileDropsSyscallJS(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"go.mod":              "module example.com/demo\n",
		"pkg/demo/demo.go":    "package demo\n",
		"pkg/demo/wasm_js.go": "//go:build js && wasm\n\npackage demo\n\nimport \"syscall/js\"\n\nvar _ = js.Global\n",
	}, []string{"demo.go", "wasm_js.go"})
	if len(result.Imports) == 0 {
		t.Fatal("no import sets generated")
	}
	if got := importNames(t, result.Imports[0]); len(got) != 0 {
		t.Errorf("library imports = %v, want none (syscall/js is stdlib)", got)
	}
}

func TestGenerateEmbedSources(t *testing.T) {
	files := map[string]string{
		"go.mod":                    "module example.com/demo\n",
		"pkg/demo/a.txt":            "",
		"pkg/demo/_b.txt":           "",
		"pkg/demo/web/index.html":   "",
		"pkg/demo/web/.hidden.html": "",
		"pkg/demo/web/js/app.js":    "",
		"pkg/demo/web/js/_app.js":   "",
		"pkg/demo/web/.git/config":  "",
		"pkg/demo/sub/go.mod":       "module sub\n",
		"pkg/demo/sub/c.txt":        "",
	}
	for _, tc := range []struct {
		pattern string
		want    []string
	}{
		{"a.txt", []string{"a.txt"}},
		{"*.txt", []string{"_b.txt", "a.txt"}},
		{"web", []string{"web/index.html", "web/js/app.js"}},
		{"all:web", []string{"web/.hidden.html", "web/index.html", "web/js/_app.js", "web/js/app.js"}},
		{"web/*/*.js", []string{"web/js/_app.js", "web/js/app.js"}},
		{"sub", nil},
		{"missing.txt", nil},
	} {
		t.Run(tc.pattern, func(t *testing.T) {
			tree := maps.Clone(files)
			tree["pkg/demo/demo.go"] = "package demo\n\nimport \"embed\"\n\n//go:embed " + tc.pattern + "\nvar files embed.FS\n"
			result := fixture.Generate(t, NewLanguage(), tree, []string{"demo.go", "a.txt", "_b.txt"})
			if len(result.Gen) != 1 {
				t.Fatalf("generated %d rules, want 1", len(result.Gen))
			}
			if got := result.Gen[0].AttrStrings("embedsrcs"); !slices.Equal(got, tc.want) {
				t.Errorf("embedsrcs = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestGenerateReportsAnUnreadableGoMod(t *testing.T) {
	for _, rel := range []string{"", "pkg/demo"} {
		t.Run("in //"+rel, func(t *testing.T) {
			fixture.CheckReads(t, NewLanguage, "go.mod", func(t *testing.T) language.GenerateArgs {
				args := fixture.Args(t, rel, map[string]string{
					"go.mod":                  "module example.com/demo\n",
					path.Join(rel, "demo.go"): "package demo\n",
				}, []string{"demo.go"})
				name := "lib"
				if rel != "" {
					name = path.Base(rel)
				}
				var err error
				if args.File, err = rule.LoadData("BUILD.bazel", rel, []byte(`go_library(name = "`+name+`", srcs = ["demo.go"], importpath = "example.com/kept")`)); err != nil {
					t.Fatal(err)
				}
				return args
			})
		})
	}
}

func TestGenerateIgnoresTheGoModOfABinary(t *testing.T) {
	args := fixture.Args(t, "cmd/demo", map[string]string{
		"go.mod":           "module example.com/demo\n",
		"cmd/demo/main.go": "package main\n\nfunc main() {}\n",
	}, []string{"main.go"})
	args.Config.Exts = map[string]any{}
	common.CacheDirs(args.Config)
	if !common.IsFile(args.Config, "go.mod") {
		t.Fatal("go.mod is not a file")
	}
	fixture.ReplaceWithDirectory(t, filepath.Join(args.Config.RepoRoot, "go.mod"))
	lang := NewLanguage()
	if result := lang.GenerateRules(args); len(result.Gen) != 1 || result.Gen[0].Kind() != BinaryKind {
		t.Errorf("generated %+v, want one %s", result.Gen, BinaryKind)
	}
	fixture.WantRefusals(t, lang, nil)
}

func TestEveryPackageReportsAnUnreadableGoMod(t *testing.T) {
	cfg := config.New()
	cfg.RepoRoot = t.TempDir()
	fixture.Write(t, cfg.RepoRoot, "go.mod", "module example.com/demo\n")
	common.CacheDirs(cfg)
	if !common.IsFile(cfg, "go.mod") {
		t.Fatal("go.mod is not a file")
	}
	fixture.ReplaceWithDirectory(t, filepath.Join(cfg.RepoRoot, "go.mod"))
	for _, rel := range []string{"first", "second"} {
		lang := newLang()
		goImportPath(cfg, rel, lang)
		if len(lang.Errors()) != 1 {
			t.Errorf("%s: errors = %q, want one", rel, lang.Errors())
		}
	}
}

func TestResolveAmbiguousPrefersTheModuleOfTheNearestGoMod(t *testing.T) {
	const module = "bazel_dep(name = \"gazelle\", version = \"0\")\ngo_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n"
	const needs = "module example.test/m\n\nrequire example.test/dup v1.0.0\n"
	const bare = "module example.test/m\n"
	tagged := module + "go_deps.from_file(go_mod = \"//:go.mod\")\ngo_deps.from_file(go_mod = \"//app:go.mod\")\ngo_deps.from_file(go_mod = \"//other:go.mod\")\nuse_repo(go_deps, \"test_example_dup\")\n"
	onlyRoot := module + "go_deps.from_file(go_mod = \"//:go.mod\")\nuse_repo(go_deps, \"test_example_dup\")\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		deps  []string
		want  string
	}{
		{name: "the nearest requires it", files: map[string]string{"app/go.mod": needs}, want: "@test_example_dup//sub"},
		{name: "the only one requires it", files: map[string]string{"go.mod": needs}, want: "@test_example_dup//sub"},
		{name: "the nearest requires it indirectly", files: map[string]string{"app/go.mod": strings.TrimSuffix(needs, "\n") + " // indirect\n"}},
		{name: "one above requires it", files: map[string]string{"go.mod": needs, "app/go.mod": bare}},
		{name: "an untagged one hides one above", files: map[string]string{"MODULE.bazel": onlyRoot, "go.mod": needs, "app/go.mod": bare}},
		{name: "another tagged one requires it", files: map[string]string{"MODULE.bazel": tagged, "go.mod": bare, "app/go.mod": bare, "other/go.mod": needs}},
		{name: "go.work uses the module", files: map[string]string{"go.work": "go 1.26\n\nuse (\n\t./app\n\t./dup\n)\n", "app/go.mod": needs, "dup/go.mod": "module example.test/dup\n"}},
		{name: "go.work uses a module below the required one", files: map[string]string{"go.work": "go 1.26\n\nuse (\n\t./app\n\t./sub\n)\n", "app/go.mod": needs, "sub/go.mod": "module example.test/dup/sub\n"}},
		{name: "go.work replaces the module with a folder", files: map[string]string{"go.work": "go 1.26\n\nuse ./app\n\nreplace example.test/dup => ./dup\n", "app/go.mod": needs}},
		{name: "go.work beside go.mod uses the module", files: map[string]string{"app/go.work": "go 1.26\n\nuse (\n\t.\n\t../dup\n)\n", "app/go.mod": needs, "dup/go.mod": "module example.test/dup\n"}},
		{name: "go.work uses a shorter module", files: map[string]string{"go.work": "go 1.26\n\nuse (\n\t./app\n\t./all\n)\n", "app/go.mod": needs, "all/go.mod": "module example.test\n"}, want: "@test_example_dup//sub"},
		{name: "go.work cannot be parsed", files: map[string]string{"go.work": "use (\n", "app/go.mod": needs}},
		{name: "a longer module is replaced with a folder", files: map[string]string{"app/go.mod": needs + "require example.test/dup/sub v1.0.0\nreplace example.test/dup/sub => ../sub\n"}},
		{name: "a longer module that nothing requires is replaced with a folder", files: map[string]string{"app/go.mod": needs + "replace example.test/dup/sub => ../sub\n"}, want: "@test_example_dup//sub"},
		{name: "go.work replaces a longer module that nothing requires", files: map[string]string{"go.work": "go 1.26\n\nuse ./app\n\nreplace example.test/dup/sub => ./sub\n", "app/go.mod": needs}, want: "@test_example_dup//sub"},
		{name: "another module of go.work replaces the module with a folder", files: map[string]string{"go.work": "go 1.26\n\nuse (\n\t./app\n\t./svc\n)\n", "app/go.mod": needs, "svc/go.mod": "module example.test/svc\n\nreplace example.test/dup => ../dup\n"}},
		{name: "another module of go.work replaces a longer module that it requires", files: map[string]string{"go.work": "go 1.26\n\nuse (\n\t./app\n\t./svc\n)\n", "app/go.mod": needs, "svc/go.mod": "module example.test/svc\n\nrequire example.test/dup/sub v1.0.0\n\nreplace example.test/dup/sub => ../sub\n"}},
		{name: "another module of go.work replaces a longer module that nothing requires", files: map[string]string{"go.work": "go 1.26\n\nuse (\n\t./app\n\t./svc\n)\n", "app/go.mod": needs, "svc/go.mod": "module example.test/svc\n\nreplace example.test/dup/sub => ../sub\n"}, want: "@test_example_dup//sub"},
		{name: "a longer module is required indirectly", files: map[string]string{"app/go.mod": needs + "require example.test/dup/sub v1.0.0 // indirect\n"}},
		{name: "the module itself is longer", files: map[string]string{"app/go.mod": strings.Replace(needs, "example.test/m", "example.test/dup/sub", 1)}},
		{name: "a shorter module is replaced with a folder", files: map[string]string{"app/go.mod": needs + "require example.test v1.0.0\nreplace example.test => ../all\n"}, want: "@test_example_dup//sub"},
		{name: "the target has one already", files: map[string]string{"app/go.mod": needs}, deps: []string{"//lib/one:dup"}, want: "//lib/one:dup"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			l := newLang()
			index := resolverIndex(l,
				indexEntry{"lib/one", "dup", "example.test/dup/sub"},
				indexEntry{"lib/two", "dup", "example.test/dup/sub"},
			)
			cfg := fixture.ResolverConfig(t, nil)
			cfg.RepoRoot = t.TempDir()
			fixture.WriteAll(t, cfg.RepoRoot, tc.files)
			for _, rel := range []string{"", "app"} {
				if errs := common.ConfigureExternal(cfg, rel, nil); len(errs) > 0 {
					t.Fatal(errs)
				}
			}
			app := rule.NewRule(LibraryKind, "app")
			if len(tc.deps) > 0 {
				app.SetAttr("deps", tc.deps)
			}
			l.Resolve(cfg, index, nil, app, common.WrapImportSet([]string{"example.test/dup/sub"}), label.New("", "app", "app"))
			if got := strings.Join(app.AttrStrings("deps"), ","); got != tc.want {
				t.Errorf("deps = %q, want %q", got, tc.want)
			}
			if failed := len(l.Errors()) > 0; failed != (tc.want == "") {
				t.Errorf("errors = %v", l.Errors())
			}
		})
	}
}

func TestGenerateAssemblyAndObjectSources(t *testing.T) {
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  map[string][]string
	}{
		{
			name: "library with assembly, its header and a syso",
			files: map[string]string{
				"add.go": "package demo\n\nfunc add(a, b int) int\n", "add_amd64.s": "", "add.h": "", "res_windows.syso": "",
				"_off.s": "", ".hidden.s": "", "shim.S": "",
			},
			want: map[string][]string{"demo": {"add.go", "add.h", "add_amd64.s", "res_windows.syso"}},
		},
		{
			name: "binary and its test compile the assembly",
			files: map[string]string{
				"main.go": "package main\n\nfunc main() {}\n", "main_test.go": "package main\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
				"add_arm64.s": "",
			},
			want: map[string][]string{"demo": {"add_arm64.s", "main.go"}, "demo_test": {"add_arm64.s", "main.go", "main_test.go"}},
		},
		{
			name:  "a header without assembly stays out",
			files: map[string]string{"add.go": "package demo\n", "add.h": ""},
			want:  map[string][]string{"demo": {"add.go"}},
		},
		{
			name:  "assembly without Go sources is not claimed",
			files: map[string]string{"add.s": "", "res.syso": ""},
			want:  map[string][]string{},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			tree := map[string]string{"go.mod": "module example.com/demo\n"}
			for name, content := range tc.files {
				tree["pkg/demo/"+name] = content
			}
			got := map[string][]string{}
			for _, r := range fixture.Generate(t, NewLanguage(), tree, slices.Sorted(maps.Keys(tc.files))).Gen {
				got[r.Name()] = slices.Sorted(slices.Values(r.AttrStrings("srcs")))
			}
			if !maps.EqualFunc(got, tc.want, slices.Equal) {
				t.Errorf("srcs = %v, want %v", got, tc.want)
			}
		})
	}
}

func writtenTestData(dir string) string {
	return "glob(\n    [\"" + dir + "/**\"],\n    allow_empty = True,\n)"
}

func TestTestDataFollowsTheFolder(t *testing.T) {
	const header = "go_test(\n    name = \"demo_test\",\n    srcs = [\"demo_test.go\"],\n"
	for _, tc := range []struct {
		name, file, data, want string
	}{
		{"a folder that appeared", "testdata/a.txt", "", writtenTestData("testdata")},
		{"a folder that is gone", "notes/a.txt", `glob(["testdata/**"])`, ""},
		{"data written by hand", "notes/a.txt", `["//other:file"]`, `["//other:file"]`},
		{"data written by hand beside a folder", "testdata/a.txt", `["//other:file"]`, `["//other:file"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "pkg/demo", map[string]string{
				"go.mod":                "module example.com/demo\n",
				"pkg/demo/demo_test.go": "package demo\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
				"pkg/demo/" + tc.file:   "x\n",
			}, []string{"demo_test.go"})
			existing := header + ")\n"
			if tc.data != "" {
				existing = header + "    data = " + tc.data + ",\n)\n"
			}
			file, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(existing))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			l := NewLanguage()
			result := l.GenerateRules(args)
			merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, l.Kinds(), nil)
			file.Sync()
			if len(file.Rules) != 1 {
				t.Fatalf("file:\n%s", file.Format())
			}
			got := ""
			if data := file.Rules[0].Attr("data"); data != nil {
				got = build.FormatString(data)
			}
			if got != tc.want {
				t.Errorf("data = %s, want %s", got, tc.want)
			}
		})
	}
}
