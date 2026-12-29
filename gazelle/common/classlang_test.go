package common

import (
	"context"
	"errors"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	clsLanguage = "cls"
	clsKind     = "cls_library"
)

func clsParsePackage(content []byte) string {
	for line := range strings.SplitSeq(string(content), "\n") {
		if pkg, ok := strings.CutPrefix(line, "package "); ok {
			return strings.TrimSpace(pkg)
		}
	}
	return ""
}

func clsParseImports(content []byte) []string {
	var out []string
	for line := range strings.SplitSeq(string(content), "\n") {
		if imp, ok := strings.CutPrefix(line, "import "); ok {
			out = append(out, strings.TrimSpace(imp))
		}
	}
	return out
}

func clsParse(content []byte) ParsedSource {
	return ParsedSource{Package: clsParsePackage(content), Main: strings.Contains(string(content), "main()"), Imports: clsParseImports(content)}
}

func clsSpec() ClassLangSpec {
	return ClassLangSpec{
		LanguageName:   clsLanguage,
		LibraryKind:    clsKind,
		MainRule:       "cls_binary",
		DefsPackage:    "cls:defs.bzl",
		UnresolvedHint: "add a local cls_library",
		Exts:           []string{".cls"},
		TestNames:      TestNames{Suffixes: []string{"Test"}},
		ClassIDs:       true,
		PackageIDs:     true,
		Parse:          clsParse,
		IsStdLib:       func(name string) bool { return strings.HasPrefix(name, "std.") },
	}
}

func clsGenerate(t *testing.T, lang *SingleLang, files map[string]string) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	var regular []string
	for name, content := range files {
		dotFile(t, root, "src/test/java/pkg/demo/"+name, content)
		regular = append(regular, name)
	}
	slices.Sort(regular)
	return lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "src", "test", "java", "pkg", "demo"),
		Rel:          "src/test/java/pkg/demo",
		RegularFiles: regular,
	})
}

func clsImports(t *testing.T, lang *SingleLang, files map[string]string) []string {
	t.Helper()
	root := t.TempDir()
	r := rule.NewRule(clsKind, "demo")
	var srcs []string
	for name, content := range files {
		dotFile(t, root, "src/test/java/pkg/demo/"+name, content)
		srcs = append(srcs, name)
	}
	slices.Sort(srcs)
	r.SetAttr("srcs", srcs)
	var got []string
	for _, spec := range lang.Imports(config.New(), r, &rule.File{Path: filepath.Join(root, "src", "test", "java", "pkg", "demo", "BUILD.bazel"), Pkg: "src/test/java/pkg/demo"}) {
		if spec.Lang != clsLanguage {
			t.Fatalf("import lang = %q", spec.Lang)
		}
		got = append(got, spec.Imp)
	}
	return got
}

func TestClassLangMetadata(t *testing.T) {
	l := NewClassLang(clsSpec())
	if l.Name() != clsLanguage {
		t.Fatalf("name = %q", l.Name())
	}
	if _, ok := l.Kinds()[clsKind]; !ok {
		t.Fatalf("kinds = %v", l.Kinds())
	}
	loads := l.Loads()
	if len(loads) != 1 || loads[0].Name != "@rules_dx//cls:defs.bzl" || !reflect.DeepEqual(loads[0].Symbols, []string{clsKind}) {
		t.Fatalf("loads = %+v", loads)
	}
}

func TestClassLangGenerateSkipsTestSources(t *testing.T) {
	l := NewClassLang(clsSpec())
	l.Before(context.Background())
	files := map[string]string{
		"Demo.cls":     "package demo\nimport other.Thing\nimport std.io\n",
		"DemoTest.cls": "package demo\nimport test.Only\n",
		"notes.txt":    "",
	}
	result := clsGenerate(t, l, files)
	if l.Failed() || len(result.Gen) != 1 {
		t.Fatalf("failed = %v gen = %d", l.Failed(), len(result.Gen))
	}
	if got := result.Gen[0].AttrStrings("srcs"); !reflect.DeepEqual(got, []string{"Demo.cls"}) {
		t.Fatalf("srcs = %v", got)
	}
	if result.Gen[0].Kind() != clsKind || result.Gen[0].Name() != "demo" {
		t.Fatalf("rule = %s(%s)", result.Gen[0].Kind(), result.Gen[0].Name())
	}
	if got, _ := UnwrapImportSet(result.Imports[0]); !reflect.DeepEqual(got, []string{"other.Thing"}) {
		t.Fatalf("imports = %v", got)
	}
	if got := clsImports(t, l, files); !reflect.DeepEqual(got, []string{"Demo", "demo", "demo.Demo", "DemoTest", "demo.DemoTest"}) {
		t.Fatalf("index = %v", got)
	}
}

func TestClassLangParsesEachSourceOnce(t *testing.T) {
	files := map[string]string{
		"Demo.cls":     "package demo\nimport other.Thing\n",
		"DemoTest.cls": "package demo\nimport test.Only\n",
	}
	parses := make(map[string]int)
	spec := clsSpec()
	spec.Parse = func(content []byte) ParsedSource {
		parses[string(content)]++
		return clsParse(content)
	}
	var made ParsedSource
	spec.Tests = &TestSpec{
		Kind: "cls_test",
		Name: func(src string) (string, error) { return SnakeName(src, spec.Exts) },
		Make: func(name, src string, _ []byte, parsed ParsedSource) (*rule.Rule, error) {
			made = parsed
			r := rule.NewRule("cls_test", name)
			r.SetAttr("srcs", []string{src})
			return r, nil
		},
	}
	l := NewClassLang(spec)
	l.Before(context.Background())
	result := clsGenerate(t, l, files)
	if l.Failed() || len(result.Gen) != 2 {
		t.Fatalf("failed = %v errors = %v gen = %d", l.Failed(), l.Errors(), len(result.Gen))
	}
	for name, content := range files {
		if parses[content] != 1 {
			t.Errorf("%s parsed %d times, want once", name, parses[content])
		}
	}
	if made.Package != "demo" || made.Main || !reflect.DeepEqual(made.Imports, []string{"test.Only"}) {
		t.Errorf("Make got %+v, want the test source's one parse", made)
	}
}

func TestClassLangIndexReusesTheGeneratedParse(t *testing.T) {
	spec := clsSpec()
	parses := map[string]int{}
	spec.Parse = func(content []byte) ParsedSource {
		parses[string(content)]++
		src := clsParse(content)
		src.API.Uses = map[string]map[string]bool{src.Package: {"used": true}}
		return src
	}
	spec.Tests = &TestSpec{Kind: "cls_test", Name: func(src string) (string, error) { return SnakeName(src, spec.Exts) }}
	l := NewClassLang(spec)
	l.Before(context.Background())
	root := t.TempDir()
	dir := filepath.Join(root, "src", "test", "java", "pkg", "demo")
	lib, test := "package demo\n", "package demo.test\n"
	dotFile(t, root, "src/test/java/pkg/demo/Demo.cls", lib)
	dotFile(t, root, "src/test/java/pkg/demo/DemoTest.cls", test)
	result := l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: dir, Rel: "src/test/java/pkg/demo", RegularFiles: []string{"Demo.cls", "DemoTest.cls"}})
	if l.Failed() || len(result.Gen) != 2 {
		t.Fatalf("failed = %v errors = %v gen = %d", l.Failed(), l.Errors(), len(result.Gen))
	}
	f := &rule.File{Path: filepath.Join(dir, "BUILD.bazel"), Pkg: "src/test/java/pkg/demo"}
	want := []string{"Demo", "demo", "demo.Demo"}
	for i, wantParses := range []int{1, 2} {
		var got []string
		for _, imp := range l.Imports(config.New(), result.Gen[0], f) {
			got = append(got, imp.Imp)
		}
		for src, pkg := range map[string]string{"Demo.cls": "demo", "DemoTest.cls": "demo.test"} {
			if uses, err := l.sourceUses(filepath.Join(dir, src)); err != nil || !uses[pkg]["used"] {
				t.Errorf("index %d: the uses of %s are missing: %v, %v", i, src, l.uses, err)
			}
		}
		if !reflect.DeepEqual(got, want) || parses[lib] != wantParses || parses[test] != 1 {
			t.Errorf("index %d = %v after %v parses, want %v after %d of the library and 1 of the test", i, got, parses, want, wantParses)
		}
	}
}

func TestRuleUsesReadsOnlyLocalFiles(t *testing.T) {
	for _, tc := range []struct {
		src  string
		want []string
	}{
		{"Gen.cls", []string{"app/Gen.cls"}},
		{"sub/Gen.cls", []string{"app/sub/Gen.cls"}},
		{":Gen.cls", []string{"app/Gen.cls"}},
		{"//app:Gen.cls", []string{"app/Gen.cls"}},
		{"//other:Gen.cls", nil},
		{"@repo//app:Gen.cls", nil},
		{":gen", nil},
	} {
		t.Run(tc.src, func(t *testing.T) {
			root := t.TempDir()
			var read []string
			l := NewSingleLang(SingleLangSpec{
				ImportAttr:     "srcs",
				IsImportSource: func(name string) bool { return HasExt(name, []string{".cls"}) },
				Source: func(path string) ([]string, SourceAPI, error) {
					rel, err := filepath.Rel(root, path)
					if err != nil {
						t.Fatal(err)
					}
					read = append(read, filepath.ToSlash(rel))
					_, err = ReadOptional(path)
					return nil, SourceAPI{}, err
				},
			})
			r := rule.NewRule(clsKind, "app")
			r.SetAttr("srcs", []string{tc.src})
			l.ruleUses(&config.Config{RepoRoot: root}, r, "app")
			if !slices.Equal(read, tc.want) || l.Failed() {
				t.Errorf("read %q with errors %q, want %q without errors", read, l.Errors(), tc.want)
			}
		})
	}
}

func TestClassLangSourceIDs(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "Foo.cls", "package com.a\n")
	dotFile(t, root, "Bare.cls", "\n")
	dotFile(t, root, "Bad.cls", "package bad\n")
	spec := clsSpec()
	spec.Parse = func(content []byte) ParsedSource {
		src := clsParse(content)
		if src.Package == "bad" {
			src.PackageErr = errors.New("two packages")
		}
		return src
	}
	for name, want := range map[string][]string{"Foo.cls": {"com.a", "com.a.Foo"}, "Bare.cls": nil, "Bad.cls": nil, "Missing.cls": nil} {
		if got, _, err := spec.Spec().Source(filepath.Join(root, name)); err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("Source(%s) ids = %v, %v, want %v", name, got, err, want)
		}
	}
}

func TestClassLangPackageErrors(t *testing.T) {
	spec := clsSpec()
	spec.Parse = func(content []byte) ParsedSource {
		src := clsParse(content)
		if strings.Contains(string(content), "package bad") {
			src.PackageErr = errors.New("two packages")
		}
		return src
	}
	spec.Tests = &TestSpec{Kind: "cls_test", Name: func(src string) (string, error) { return SnakeName(src, spec.Exts) }}
	l := NewClassLang(spec)
	l.Before(context.Background())
	result := clsGenerate(t, l, map[string]string{"Demo.cls": "package demo\n", "DemoTest.cls": "package bad\n"})
	if l.Failed() || len(result.Gen) != 2 {
		t.Fatalf("a test source's package error without Make: failed = %v errors = %v gen = %d", l.Failed(), l.Errors(), len(result.Gen))
	}
	l = NewClassLang(spec)
	l.Before(context.Background())
	result = clsGenerate(t, l, map[string]string{"Demo.cls": "package bad\n"})
	if !l.Failed() || len(result.Gen) != 0 || !strings.Contains(strings.Join(l.Errors(), "\n"), "parse package Demo.cls: two packages") {
		t.Fatalf("library package error: gen = %d errors = %v", len(result.Gen), l.Errors())
	}
}

func TestClassLangIDFlags(t *testing.T) {
	files := map[string]string{"Demo.cls": "package demo\n"}
	for _, tc := range []struct {
		class, pkg bool
		want       []string
	}{
		{true, true, []string{"Demo", "demo", "demo.Demo"}},
		{true, false, []string{"Demo"}},
		{false, true, []string{"demo", "demo.Demo"}},
		{false, false, nil},
	} {
		spec := clsSpec()
		spec.ClassIDs, spec.PackageIDs = tc.class, tc.pkg
		if got := clsImports(t, NewClassLang(spec), files); !reflect.DeepEqual(got, tc.want) {
			t.Errorf("class=%v package=%v: index = %v, want %v", tc.class, tc.pkg, got, tc.want)
		}
	}
}

func TestClassLangSkipsMainOwnedByHandwrittenNonLibraryRule(t *testing.T) {
	l := NewClassLang(clsSpec())
	l.Before(context.Background())
	root := t.TempDir()
	dotFile(t, root, "src/test/java/pkg/demo/Demo.cls", "package demo\n")
	dotFile(t, root, "src/test/java/pkg/demo/Harness.cls", "package demo\nmain()\n")
	f, err := rule.LoadData(filepath.Join(root, "src/test/java/pkg/demo/BUILD.bazel"), "src/test/java/pkg/demo", []byte(`load("@rules_dx//cls:defs.bzl", "cls_fuzz_test")

cls_fuzz_test(name = "harness_fuzz", srcs = ["Harness.cls"])`+"\n"))
	if err != nil {
		t.Fatal(err)
	}
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "src", "test", "java", "pkg", "demo"),
		Rel:          "src/test/java/pkg/demo",
		File:         f,
		RegularFiles: []string{"BUILD.bazel", "Demo.cls", "Harness.cls"},
	})
	if l.Failed() || len(result.Gen) != 1 || !reflect.DeepEqual(result.Gen[0].AttrStrings("srcs"), []string{"Demo.cls"}) {
		t.Fatalf("failed = %v gen = %+v", l.Failed(), result.Gen)
	}
}

func TestClassLangOrderAndMakeRule(t *testing.T) {
	files := map[string]string{"A.cls": "package demo\n", "B.cls": "package demo\n"}
	spec := clsSpec()
	spec.OrderSrcs = func(_ string, sources []string, _ map[string][]byte, _ map[string]ParsedSource) ([]string, error) {
		out := slices.Clone(sources)
		slices.Reverse(out)
		return out, nil
	}
	spec.MakeRule = func(name string, sources []string, _ []string) *rule.Rule {
		r := rule.NewRule(clsKind, name)
		r.SetAttr("srcs", rule.UnsortedStrings(sources))
		r.SetAttr("tags", []string{"custom"})
		return r
	}
	l := NewClassLang(spec)
	l.Before(context.Background())
	result := clsGenerate(t, l, files)
	if len(result.Gen) != 1 || !reflect.DeepEqual(result.Gen[0].AttrStrings("srcs"), []string{"B.cls", "A.cls"}) || result.Gen[0].Attr("tags") == nil {
		t.Fatalf("custom rule = %+v", result.Gen)
	}
	spec.OrderSrcs = func(string, []string, map[string][]byte, map[string]ParsedSource) ([]string, error) {
		return nil, errors.New("no order")
	}
	l = NewClassLang(spec)
	l.Before(context.Background())
	if failed := clsGenerate(t, l, files); len(failed.Gen) != 0 || !l.Failed() {
		t.Fatalf("order error ignored: gen = %d", len(failed.Gen))
	}
	Errors.Reset()
	l = NewClassLang(clsSpec())
	l.Before(context.Background())
	result = clsGenerate(t, l, files)
	if len(result.Gen) != 1 || !reflect.DeepEqual(result.Gen[0].AttrStrings("srcs"), []string{"A.cls", "B.cls"}) || result.Gen[0].Attr("tags") != nil {
		t.Fatalf("default rule = %+v", result.Gen)
	}
}

func TestClassLangOrderSeesEachSourceParsedOnce(t *testing.T) {
	spec := clsSpec()
	parses := map[string]int{}
	spec.Parse = func(content []byte) ParsedSource {
		parses[string(content)]++
		src := clsParse(content)
		src.Facts = string(content)
		return src
	}
	var got map[string]any
	spec.OrderSrcs = func(_ string, sources []string, _ map[string][]byte, parsed map[string]ParsedSource) ([]string, error) {
		got = make(map[string]any, len(sources))
		for _, src := range sources {
			got[src] = parsed[src].Facts
		}
		return sources, nil
	}
	l := NewClassLang(spec)
	l.Before(context.Background())
	clsGenerate(t, l, map[string]string{"A.cls": "package demo\n", "B.cls": "package demo\n\n"})
	if want := map[string]any{"A.cls": "package demo\n", "B.cls": "package demo\n\n"}; !reflect.DeepEqual(got, want) {
		t.Errorf("order saw facts %v, want %v", got, want)
	}
	if want := map[string]int{"package demo\n": 1, "package demo\n\n": 1}; !reflect.DeepEqual(parses, want) {
		t.Errorf("parses = %v, want each source once", parses)
	}
}

func TestClassLangCandidates(t *testing.T) {
	spec := clsSpec()
	spec.Candidates = func(name string) []string {
		if outer, _, ok := strings.CutLast(name, "."); ok {
			return []string{outer}
		}
		return nil
	}
	l := NewClassLang(spec)
	l.Before(context.Background())
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		if r.Kind() == clsKind {
			return l
		}
		return nil
	})
	root := t.TempDir()
	dotFile(t, root, "lib/Thing.cls", "package lib\n")
	lib := rule.NewRule(clsKind, "lib")
	lib.SetAttr("srcs", []string{"Thing.cls"})
	index.AddRule(config.New(), lib, &rule.File{Path: filepath.Join(root, "lib", "BUILD.bazel"), Pkg: "lib"})
	index.Finish()
	cfg := config.New()
	resolver := &resolve.Configurer{}
	resolver.RegisterFlags(nil, "update", cfg)
	if err := resolver.CheckFlags(nil, cfg); err != nil {
		t.Fatal(err)
	}
	r := rule.NewRule(clsKind, "app")
	l.Resolve(cfg, index, nil, r, WrapImportSet([]string{"lib.Missing"}), label.New("", "app", "app"))
	if l.Failed() || !reflect.DeepEqual(r.AttrStrings("deps"), []string{"//lib"}) {
		t.Fatalf("deps = %v failed = %v", r.AttrStrings("deps"), l.Failed())
	}
}

func TestClassLangSpecRoundTrip(t *testing.T) {
	files := map[string]string{"Demo.cls": "package demo\nimport other.Thing\n"}
	direct := NewClassLang(clsSpec())
	viaSpec := NewSingleLang(clsSpec().Spec())
	if !reflect.DeepEqual(clsImports(t, direct, files), clsImports(t, viaSpec, files)) {
		t.Fatal("Spec() index differs from NewClassLang")
	}
	direct.Before(context.Background())
	a := clsGenerate(t, direct, files)
	viaSpec.Before(context.Background())
	b := clsGenerate(t, viaSpec, files)
	if len(a.Gen) != 1 || len(b.Gen) != 1 || !reflect.DeepEqual(a.Gen[0].AttrStrings("srcs"), b.Gen[0].AttrStrings("srcs")) || !reflect.DeepEqual(a.Imports, b.Imports) {
		t.Fatalf("Spec() generation differs: %+v vs %+v", a, b)
	}
}

func clsAndroidGenerate(t *testing.T, files map[string]string) (*SingleLang, language.GenerateResult) {
	t.Helper()
	spec := clsSpec()
	spec.Android = true
	l := NewClassLang(spec)
	l.Before(context.Background())
	root := t.TempDir()
	var regular []string
	for name, content := range files {
		dotFile(t, root, "src/test/java/pkg/demo/"+name, content)
		regular = append(regular, name)
	}
	slices.Sort(regular)
	return l, l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "src", "test", "java", "pkg", "demo"),
		Rel:          "src/test/java/pkg/demo",
		RegularFiles: regular,
	})
}

func TestAndroidImportSetsPlatforms(t *testing.T) {
	l, res := clsAndroidGenerate(t, map[string]string{"A.cls": "package com.x\nimport android.app.Activity\nimport org.json.JSONObject\nimport other.Thing\n"})
	if l.Failed() || len(res.Gen) != 1 {
		t.Fatalf("failed = %v errors = %v", l.Failed(), l.Errors())
	}
	r := res.Gen[0]
	if r.Kind() != clsKind || !reflect.DeepEqual(r.AttrStrings("platforms"), []string{"android"}) {
		t.Fatalf("rule = %s platforms = %v", r.Kind(), r.AttrStrings("platforms"))
	}
	if got, _ := UnwrapImportSet(res.Imports[0]); !reflect.DeepEqual(got, []string{"other.Thing"}) {
		t.Fatalf("imports = %v", got)
	}
}

func TestAndroidHostLibraryHasNoPlatforms(t *testing.T) {
	l, res := clsAndroidGenerate(t, map[string]string{"A.cls": "package com.x\nimport org.json.JSONObject\n"})
	if l.Failed() || res.Gen[0].Attr("platforms") != nil {
		t.Fatalf("platforms = %v errors = %v", res.Gen[0].AttrStrings("platforms"), l.Errors())
	}
	if got, _ := UnwrapImportSet(res.Imports[0]); !reflect.DeepEqual(got, []string{"org.json.JSONObject"}) {
		t.Fatalf("imports = %v", got)
	}
}

func TestAndroidKeepsAndroidxImport(t *testing.T) {
	_, res := clsAndroidGenerate(t, map[string]string{"A.cls": "package com.x\nimport android.os.Bundle\nimport androidx.core.Foo\n"})
	if got, _ := UnwrapImportSet(res.Imports[0]); !reflect.DeepEqual(got, []string{"androidx.core.Foo"}) {
		t.Fatalf("imports = %v", got)
	}
}

func TestAndroidSupportLibHasNoPlatforms(t *testing.T) {
	_, res := clsAndroidGenerate(t, map[string]string{"A.cls": "package com.x\nimport android.support.v4.View\n"})
	if res.Gen[0].Attr("platforms") != nil {
		t.Fatalf("platforms = %v", res.Gen[0].AttrStrings("platforms"))
	}
}

func TestClassLangTestClass(t *testing.T) {
	spec := clsSpec()
	spec.Parse = func(content []byte) ParsedSource {
		src := clsParse(content)
		if strings.Contains(string(content), "package bad") {
			src.PackageErr = errors.New("two packages")
		}
		return src
	}
	spec.Tests = &TestSpec{Kind: "cls_test", Name: func(src string) (string, error) { return SnakeName(src, spec.Exts) }}
	spec.TestClass = true
	for _, tc := range []struct {
		name, content, want string
	}{
		{"packaged", "package demo\n", "demo.DemoTest"},
		{"default package", "import other.Thing\n", "DemoTest"},
		{"package error", "package bad\n", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			l := NewClassLang(spec)
			l.Before(context.Background())
			if !l.Kinds()["cls_test"].MergeableAttrs["test_class"] {
				t.Fatal("cls_test does not merge test_class")
			}
			result := clsGenerate(t, l, map[string]string{"DemoTest.cls": tc.content})
			if tc.want == "" {
				if !l.Failed() || len(result.Gen) != 0 || !strings.Contains(strings.Join(l.Errors(), "\n"), "DemoTest.cls: two packages") {
					t.Fatalf("gen = %d errors = %v, want the package error", len(result.Gen), l.Errors())
				}
				return
			}
			if l.Failed() || len(result.Gen) != 1 {
				t.Fatalf("failed = %v errors = %v gen = %d", l.Failed(), l.Errors(), len(result.Gen))
			}
			r := result.Gen[0]
			if r.Kind() != "cls_test" || r.Name() != "demo_test" || r.AttrString("test_class") != tc.want || r.Attr("size") != nil {
				t.Errorf("test = %s(%s) test_class = %q size = %q, want cls_test(demo_test) %q without a size", r.Kind(), r.Name(), r.AttrString("test_class"), r.AttrString("size"), tc.want)
			}
		})
	}
	spec.TestClass = false
	if NewClassLang(spec).Kinds()["cls_test"].MergeableAttrs["test_class"] {
		t.Error("cls_test merges test_class without TestClass")
	}
}

func TestClassLangImportsReportUnreadableSource(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "pkg/Unreadable.cls/child", "")
	lang := NewClassLang(clsSpec())
	r := rule.NewRule(clsKind, "pkg")
	r.SetAttr("srcs", []string{"Missing.cls", "Unreadable.cls"})
	lang.Imports(config.New(), r, &rule.File{Path: filepath.Join(root, "pkg", "BUILD.bazel"), Pkg: "pkg"})
	if got := lang.Errors(); len(got) != 1 || !strings.Contains(got[0], "read Unreadable.cls: ") {
		t.Errorf("errors = %q, want one for Unreadable.cls", got)
	}
}

func TestClassLangRefusesTestsOutsideTheTestSourceSet(t *testing.T) {
	for _, tc := range []struct {
		rel, want string
	}{
		{"src/test/java/demo", ""},
		{"app/src/integrationTest/java/demo", ""},
		{"app/src/commonTest/kotlin/demo", ""},
		{"app/src/androidTest/java/demo", ""},
		{"app/src/androidTest/kotlin/demo", ""},
		{"app/src/androidTestDebug/java/demo", ""},
		{"app/src/testDebug/java/demo", ""},
		{"app/src/testFooRelease/kotlin/demo", ""},
		{"app/src/main/java/demo", "mkdir -p app/src/test/cls/demo && git mv app/src/main/java/demo/DemoTest.cls app/src/test/cls/demo/DemoTest.cls"},
		{"app/tests", "mkdir -p app/tests/src/test/cls/demo && git mv app/tests/DemoTest.cls app/tests/src/test/cls/demo/DemoTest.cls"},
		{"src/test/demo", "mkdir -p src/test/cls/demo && git mv src/test/demo/DemoTest.cls src/test/cls/demo/DemoTest.cls"},
	} {
		t.Run(tc.rel, func(t *testing.T) {
			spec := clsSpec()
			spec.Tests = &TestSpec{Kind: "cls_test", Name: func(src string) (string, error) { return SnakeName(src, spec.Exts) }}
			l := NewClassLang(spec)
			l.Before(context.Background())
			root := t.TempDir()
			dotFile(t, root, tc.rel+"/DemoTest.cls", "package demo\n")
			result := l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, tc.rel), Rel: tc.rel, RegularFiles: []string{"DemoTest.cls"}})
			if tc.want == "" {
				if l.Failed() || len(result.Gen) != 1 {
					t.Fatalf("errors = %v gen = %d", l.Errors(), len(result.Gen))
				}
				return
			}
			if !strings.Contains(strings.Join(l.Errors(), "\n"), tc.want) {
				t.Fatalf("gen = %d errors = %v, want %q", len(result.Gen), l.Errors(), tc.want)
			}
		})
	}
}

func TestClassLangRequiresSourcesInASourceSet(t *testing.T) {
	const main, test = "package demo\n", "package demo\n"
	for _, tc := range []struct {
		name, rel, file, content string
		play                     bool
		want                     string
	}{
		{name: "main", rel: "src/main/java/demo", file: "Demo.cls", content: main},
		{name: "kotlin under java", rel: "app/src/main/java/demo", file: "Demo.cls", content: main},
		{name: "android variant", rel: "app/src/debug/kotlin/demo", file: "Demo.cls", content: main},
		{name: "test fixtures", rel: "lib/src/testFixtures/java/demo", file: "Demo.cls", content: main},
		{name: "multiplatform", rel: "lib/src/commonMain/kotlin/demo", file: "Demo.cls", content: main},
		{name: "scala version folder", rel: "src/main/scala-2.13/demo", file: "Demo.cls", content: main},
		{name: "java templates", rel: "src/main/java-templates/demo", file: "Demo.cls", content: main},
		{name: "multi-release java folder", rel: "src/main/java11/demo", file: "Demo.cls", content: main},
		{name: "play app", rel: "web/app/demo", file: "Demo.cls", content: main, play: true},
		{name: "play test helper", rel: "web/test/demo", file: "Demo.cls", content: main, play: true},
		{name: "play test", rel: "web/test/demo", file: "DemoTest.cls", content: test, play: true},
		{
			name: "package folder", rel: "tools/demo", file: "Demo.cls", content: main,
			want: "mkdir -p tools/src/main/cls/demo && git mv tools/demo/Demo.cls tools/src/main/cls/demo/Demo.cls",
		},
		{
			name: "folder that is not a package", rel: "lib", file: "Demo.cls", content: main,
			want: "mkdir -p lib/src/main/cls/demo && git mv lib/Demo.cls lib/src/main/cls/demo/Demo.cls",
		},
		{
			name: "source set without language folder", rel: "lib/src/main/demo", file: "Demo.cls", content: main,
			want: "mkdir -p lib/src/main/cls/demo && git mv lib/src/main/demo/Demo.cls lib/src/main/cls/demo/Demo.cls",
		},
		{
			name: "source folder without source set", rel: "lib/src/demo", file: "Demo.cls", content: main,
			want: "mkdir -p lib/src/main/cls/demo && git mv lib/src/demo/Demo.cls lib/src/main/cls/demo/Demo.cls",
		},
		{
			name: "language folder without source set", rel: "lib/java/demo", file: "Demo.cls", content: main,
			want: "mkdir -p lib/src/main/cls/demo && git mv lib/java/demo/Demo.cls lib/src/main/cls/demo/Demo.cls",
		},
		{
			name: "app without conf", rel: "web/app/demo", file: "Demo.cls", content: main,
			want: "git mv web/app/demo/Demo.cls web/app/src/main/cls/demo/Demo.cls",
		},
		{
			name: "test without conf", rel: "web/test/demo", file: "DemoTest.cls", content: test,
			want: "git mv web/test/demo/DemoTest.cls web/test/src/test/cls/demo/DemoTest.cls",
		},
		{
			name: "outside app in play", rel: "web/lib", file: "Demo.cls", content: main, play: true,
			want: "git mv web/lib/Demo.cls web/app/demo/Demo.cls",
		},
		{
			name: "test in play app", rel: "web/app/demo", file: "DemoTest.cls", content: test, play: true,
			want: "git mv web/app/demo/DemoTest.cls web/test/demo/DemoTest.cls",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			spec := clsSpec()
			spec.MavenLayout = true
			spec.Tests = &TestSpec{Kind: "cls_test", Name: func(src string) (string, error) { return SnakeName(src, spec.Exts) }}
			l := NewClassLang(spec)
			l.Before(context.Background())
			root := t.TempDir()
			dotFile(t, root, tc.rel+"/"+tc.file, tc.content)
			if tc.play {
				dotFile(t, root, "web/app/keep", "")
				dotFile(t, root, "web/conf/application.conf", "")
			}
			l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, tc.rel), Rel: tc.rel, RegularFiles: []string{tc.file}})
			got := strings.Join(l.Errors(), "\n")
			if tc.want == "" && l.Failed() || !strings.Contains(got, tc.want) {
				t.Fatalf("errors = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestClassLangExemptsHandwrittenSources(t *testing.T) {
	spec := clsSpec()
	spec.MavenLayout = true
	l := NewClassLang(spec)
	l.Before(context.Background())
	root := t.TempDir()
	dotFile(t, root, "lib/Demo.cls", "package demo\n")
	dotFile(t, root, "lib/Harness.cls", "package demo\nmain()\n")
	f, err := rule.LoadData(filepath.Join(root, "lib/BUILD.bazel"), "lib", []byte("load(\"@rules_dx//cls:defs.bzl\", \"cls_fuzz_test\")\n\ncls_fuzz_test(name = \"harness_fuzz\", srcs = [\"Harness.cls\"])\n"))
	if err != nil {
		t.Fatal(err)
	}
	l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "lib"), Rel: "lib", File: f, RegularFiles: []string{"BUILD.bazel", "Demo.cls", "Harness.cls"}})
	if errs := l.Errors(); len(errs) != 1 || !strings.Contains(errs[0], "lib/Demo.cls is not in a source set") {
		t.Fatalf("errors = %q", errs)
	}
}
