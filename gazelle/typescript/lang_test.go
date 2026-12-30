package typescript

import (
	"context"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/merger"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"
)

const jestManifest = "{\"devDependencies\": {\"jest-cli\": \"29.7.0\", \"jest-junit\": \"16.0.0\"}}\n"

func generateFixture(t *testing.T, files map[string]string, regular []string) language.GenerateResult {
	t.Helper()
	withConfig := map[string]string{"tsconfig.json": "{}\n"}
	maps.Copy(withConfig, files)
	return fixture.Generate(t, NewLanguage(), withConfig, regular)
}

func TestGenerateSourceOnlyPackage(t *testing.T) {
	regular := []string{"demo.ts", "helper.tsx", "helper.test.mts", "notes.txt", "widget.d.ts", "orphan.d.mts"}
	result := generateFixture(t, map[string]string{
		"package.json":             jestManifest,
		"pkg/demo/demo.ts":         "import helper from \"./helper.tsx\";\nimport fs from \"fs\";\n",
		"pkg/demo/helper.tsx":      "export const suffix = (t: string) => t;\n",
		"pkg/demo/helper.test.mts": "import helper from \"./helper.tsx\";\n",
		"pkg/demo/notes.txt":       "not a source\n",
		"pkg/demo/widget.d.ts":     "export declare const x: number;\n",
		"pkg/demo/orphan.d.mts":    "export declare const y: number;\n",
	}, regular)
	if len(result.Gen) != len(result.Imports) {
		t.Fatalf("generated %d rules and %d import sets, want aligned", len(result.Gen), len(result.Imports))
	}
	indexOf := func(kind, name string) int {
		for i, r := range result.Gen {
			if r.Kind() == kind && r.Name() == name {
				return i
			}
		}
		t.Fatalf("missing %s(%s) in %v", kind, name, declNames(result))
		return -1
	}
	for name, wantSrcs := range map[string]string{"orphan": "orphan.d.mts", "widget": "widget.d.ts"} {
		decl := result.Gen[indexOf(libraryKind, name)]
		if len(decl.AttrStrings("srcs")) != 0 {
			t.Errorf("declaration rule %s has srcs %v", name, decl.AttrStrings("srcs"))
		}
		if got := strings.Join(decl.AttrStrings("declaration_srcs"), ","); got != wantSrcs {
			t.Errorf("%s declaration_srcs = %q, want %q", name, got, wantSrcs)
		}
	}
	demoIdx, helperIdx, testIdx := indexOf(libraryKind, "demo"), indexOf(libraryKind, "helper"), indexOf(testKind, "helper_test")
	demo := result.Gen[demoIdx]
	if got := strings.Join(demo.AttrStrings("srcs"), ","); got != "demo.ts" {
		t.Errorf("demo srcs = %q", got)
	}
	test := result.Gen[testIdx]
	if got := strings.Join(test.AttrStrings("srcs"), ","); got != "helper.test.mts" {
		t.Errorf("test srcs = %q", got)
	}
	for _, attr := range []string{"node_modules", "package_json"} {
		if test.Attr(attr) != nil {
			t.Errorf("test writes the default %s = %q", attr, test.AttrString(attr))
		}
	}
	testImports := common.RefRoots(importRefs(result.Imports[testIdx]))
	if strings.Join(testImports, ",") != "pkg/demo/helper" {
		t.Errorf("test imports = %+v, want [pkg/demo/helper]", testImports)
	}
	demoImports := common.RefRoots(importRefs(result.Imports[demoIdx]))
	if strings.Join(demoImports, ",") != "pkg/demo/helper" {
		t.Errorf("demo imports = %+v", demoImports)
	}
	helperImports := importRefs(result.Imports[helperIdx])
	if len(helperImports) != 0 {
		t.Errorf("helper imports = %+v, want empty", helperImports)
	}
}

func TestGenerateLeavesSourcesThatDenoRuns(t *testing.T) {
	cases := []struct {
		name   string
		files  map[string]string
		target int
	}{
		{"beside", map[string]string{"pkg/demo/deno.json": "{}\n"}, 0},
		{"above", map[string]string{"package.json": "{}\n", "pkg/deno.jsonc": "{}\n"}, 0},
		{"with a manifest beside", map[string]string{"pkg/demo/deno.json": "{}\n", "pkg/demo/package.json": "{}\n"}, 1},
		{"with a nearer manifest", map[string]string{"deno.json": "{}\n", "pkg/package.json": "{}\n"}, 1},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			tc.files["pkg/demo/app.ts"] = "export const total = 1;\n"
			result := generateFixture(t, tc.files, []string{"app.ts"})
			libraries := 0
			for _, r := range result.Gen {
				if r.Kind() == libraryKind {
					libraries++
				}
			}
			if libraries != tc.target {
				t.Fatalf("libraries = %d in %v, want %d", libraries, declNames(result), tc.target)
			}
		})
	}
}

func TestGenerateRelativeStdlibCollision(t *testing.T) {
	result := generateFixture(t, map[string]string{
		"pkg/demo/util.ts": "export const add = (a: number, b: number) => a + b;\n",
		"pkg/demo/app.ts":  "import { add } from \"./util.js\";\nimport fs from \"fs\";\nexport const total = add(1, 2);\n",
	}, []string{"app.ts", "util.ts"})
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	appImports := result.Imports[0]
	appRefs := importRefs(appImports)
	if strings.Join(common.RefRoots(appRefs), ",") != "pkg/demo/util" {
		t.Fatalf("app imports = %+v, want [util]", appRefs)
	}
	if !appRefs[0].Relative {
		t.Fatalf("app imports = %+v, want util marked relative", appRefs)
	}
	l := newLang()
	index := resolverIndex(l,
		struct {
			pkg, name string
			ext       string
		}{"pkg/demo", "util", ".ts"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	r := rule.NewRule(libraryKind, "app")
	l.Resolve(cfg, index, nil, r, appImports, label.New("", "pkg/demo", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != ":util" {
		t.Errorf("resolved deps = %q, want %q", got, ":util")
	}
	if len(l.Errors()) != 0 {
		t.Errorf("resolve errors = %v, want none", l.Errors())
	}
}

func TestGenerateFailures(t *testing.T) {
	cases := []struct {
		name    string
		files   map[string]string
		regular []string
		want    string
	}{
		{"readError", map[string]string{}, []string{"missing.ts"}, "read missing.ts"},
		{"emptyName", map[string]string{"pkg/demo/---.ts": "export const x = 1;\n"}, []string{"---.ts"}, "empty target name"},
		{"collision", map[string]string{
			"pkg/demo/a-b.ts": "export const x = 1;\n",
			"pkg/demo/a_b.ts": "export const y = 2;\n",
		}, []string{"a-b.ts", "a_b.ts"}, "claimed by a-b.ts, a_b.ts"},
	}
	for _, tc := range cases {
		root := t.TempDir()
		fixture.Write(t, root, "tsconfig.json", "{}\n")
		for name, content := range tc.files {
			fixture.Write(t, root, name, content)
		}
		l := newLang()
		result := l.GenerateRules(language.GenerateArgs{
			Config:       &config.Config{RepoRoot: root},
			Dir:          filepath.Join(root, "pkg", "demo"),
			Rel:          "pkg/demo",
			RegularFiles: tc.regular,
		})
		if len(result.Gen) != 0 {
			t.Errorf("%s: generated %d rules, want none", tc.name, len(result.Gen))
		}
		if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], tc.want) {
			t.Errorf("%s: errors = %v, want %q", tc.name, l.Errors(), tc.want)
		}
	}
}

func TestGenerateEntryBinary(t *testing.T) {
	result := generateFixture(t, map[string]string{
		"package.json":            jestManifest,
		"pkg/demo/main.ts":        "import helper from \"./helper\";\nconsole.log(helper(\"x\"));\n",
		"pkg/demo/helper.ts":      "export function helper(name: string): string { return name; }\n",
		"pkg/demo/helper.test.ts": "import helper from \"./helper\";\n",
	}, []string{"main.ts", "helper.ts", "helper.test.ts"})
	if len(result.Gen) != len(result.Imports) {
		t.Fatalf("generated %d rules and %d import sets, want aligned", len(result.Gen), len(result.Imports))
	}
	byRule := make(map[string]int, len(result.Gen))
	for i, r := range result.Gen {
		byRule[r.Kind()+"\x00"+r.Name()] = i
	}
	if _, ok := byRule[libraryKind+"\x00main"]; ok {
		t.Errorf("unimported entry must not get a library: %v", result.Gen)
	}
	binIdx, ok := byRule[binaryKind+"\x00main_bin"]
	if !ok {
		t.Fatalf("missing typescript_binary(main_bin) in %v", result.Gen)
	}
	bin := result.Gen[binIdx]
	if got := strings.Join(bin.AttrStrings("srcs"), ","); got != "main.ts" {
		t.Errorf("binary srcs = %q, want main.ts", got)
	}
	if got := bin.AttrString("main"); got != "main.ts" {
		t.Errorf("binary main = %q, want main.ts", got)
	}
	if bin.Attr("tsconfig") != nil {
		t.Errorf("binary writes the default tsconfig = %q", bin.AttrString("tsconfig"))
	}
	if raw := importRefs(result.Imports[binIdx]); strings.Join(common.RefRoots(raw), ",") != "pkg/demo/helper" {
		t.Errorf("binary imports = %+v, want [pkg/demo/helper]", raw)
	}
}

func TestGenerateImportedEntryKeepsLibrary(t *testing.T) {
	result := generateFixture(t, map[string]string{
		"pkg/demo/main.ts":   "export const x = 1;\n",
		"pkg/demo/helper.ts": "import { x } from \"./main\";\nexport const y = x;\n",
	}, []string{"main.ts", "helper.ts"})
	kinds := map[string]bool{}
	for _, r := range result.Gen {
		kinds[r.Kind()+"\x00"+r.Name()] = true
	}
	for _, want := range []string{libraryKind + "\x00main", binaryKind + "\x00main_bin", libraryKind + "\x00helper"} {
		if !kinds[want] {
			t.Errorf("missing %q in %v", want, result.Gen)
		}
	}
}

func TestGenerateEntryCompiledExtensions(t *testing.T) {
	result := generateFixture(t, map[string]string{
		"pkg/demo/main.mts": "console.log(1);\n",
	}, []string{"main.mts"})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	if got := result.Gen[0].AttrString("main"); got != "main.mts" {
		t.Errorf("binary main = %q, want main.mts", got)
	}
}

func TestGenerateExportingEntryKeepsLibrary(t *testing.T) {
	result := generateFixture(t, map[string]string{
		"pkg/demo/main.ts": "export function show() {}\nshow();\n",
	}, []string{"main.ts"})
	var got []string
	for _, r := range result.Gen {
		got = append(got, r.Kind()+" "+r.Name()+" "+r.AttrString("library"))
	}
	if want := []string{binaryKind + " main_bin :main", libraryKind + " main "}; !slices.Equal(got, want) {
		t.Errorf("generated %q, want %q", got, want)
	}
}

func TestGenerateEntryCollision(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	for name, content := range map[string]string{
		"pkg/demo/main.ts":     "export const x = 1;\n",
		"pkg/demo/main_bin.ts": "export const y = 2;\n",
	} {
		fixture.Write(t, root, name, content)
	}
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"main.ts", "main_bin.ts"},
	})
	var got []string
	for _, r := range result.Gen {
		got = append(got, r.Kind()+" "+r.Name())
	}
	if want := []string{libraryKind + " main", libraryKind + " main_bin"}; !slices.Equal(got, want) || len(l.Errors()) != 0 {
		t.Errorf("generated %q (errors %v), want %q", got, l.Errors(), want)
	}
}

func regenerate(t *testing.T, files map[string]string, written string) *rule.File {
	t.Helper()
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	dir := filepath.Join(root, "pkg", "demo")
	regular := treetest.Write(t, dir, files)
	file, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(written))
	if err != nil {
		t.Fatal(err)
	}
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          dir,
		Rel:          "pkg/demo",
		RegularFiles: regular,
		File:         file,
	})
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %v", l.Errors())
	}
	if len(result.Gen) != len(result.Imports) {
		t.Fatalf("generated %d rules and %d import sets", len(result.Gen), len(result.Imports))
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, typescriptKinds, nil)
	return file
}

func binaries(file *rule.File) map[string]*rule.Rule {
	found := map[string]*rule.Rule{}
	for _, r := range file.Rules {
		if r.Kind() == binaryKind {
			found[r.Name()] = r
		}
	}
	return found
}

func TestUpdatesABinaryThatNamesItsLibraryByTheFullLabel(t *testing.T) {
	for _, main := range []string{"tool.ts", ":tool.ts", "//pkg/demo:tool.ts"} {
		found := binaries(regenerate(t, map[string]string{"tool.ts": "#!/usr/bin/env node\nconsole.log(1);\n"}, `typescript_library(
    name = "tool",
    srcs = ["tool.ts"],
)

typescript_binary(
    name = "tool_bin",
    library = "//pkg/demo:tool",
    main = "`+main+`",
)
`))
		if len(found) != 1 || found["tool_bin"] == nil {
			t.Fatalf("main %q: binaries = %v, want only tool_bin", main, found)
		}
		if got := found["tool_bin"].AttrString("main"); got != "tool.ts" {
			t.Errorf("main %q: tool_bin main = %q, want tool.ts", main, got)
		}
	}
}

func TestMergeStaleCleansBinary(t *testing.T) {
	sources := map[string]string{"greet.ts": "export const x = 1;\n", "main.ts": "import { x } from \"./greet\";\n"}
	readme := binaries(regenerate(t, sources, `typescript_binary(
    name = "hello",
    srcs = ["main.ts"],
    deps = [":greet"],
    main = "main.ts",
)
`))
	if readme["hello"] == nil || len(readme) != 1 {
		t.Fatalf("binaries = %v, want only hello", readme)
	}
	if got := strings.Join(readme["hello"].AttrStrings("deps"), ","); got != ":greet" {
		t.Errorf("hello deps = %q, want :greet", got)
	}

	kept := binaries(regenerate(t, sources, `typescript_binary(name = "main_bin", srcs = ["main.ts"], main = "main.ts")
`))
	if kept["main_bin"] == nil || len(kept) != 1 {
		t.Fatalf("binaries = %v, want only main_bin", kept)
	}
	if got := strings.Join(kept["main_bin"].AttrStrings("srcs"), ","); got != "main.ts" {
		t.Errorf("main_bin srcs = %q, want main.ts", got)
	}

	stale := binaries(regenerate(t, map[string]string{"greet.ts": "export const x = 1;\n"}, `typescript_binary(name = "main_bin", srcs = ["main.ts"], main = "main.ts")
`))
	if len(stale) != 0 {
		t.Errorf("binaries = %v, want stale main_bin removed", stale)
	}
}

func TestGenerateJoinsFilesThatImportEachOther(t *testing.T) {
	const a, b = "import { b } from \"./b\";\n", "import { a } from \"./a\";\n"
	perFile := `typescript_library(
    name = "a",
    srcs = ["a.ts"],
)

typescript_library(
    name = "b",
    srcs = ["b.ts"],
)
`
	grouped := `typescript_library(
    name = "b",
    srcs = [
        "a.ts",
        "b.ts",
    ],
)
`
	for _, tc := range []struct {
		name    string
		files   map[string]string
		written string
		want    string
	}{
		{"pair", map[string]string{"a.ts": a, "b.ts": b}, "", "a=a.ts,b.ts"},
		{"through a third file", map[string]string{"a.ts": a, "b.ts": "import \"./c\";\n", "c.ts": b, "d.ts": b}, "", "a=a.ts,b.ts,c.ts d=d.ts"},
		{"separate libraries", map[string]string{"a.ts": a, "b.ts": b}, perFile, "a=a.ts,b.ts"},
		{"keeps the name of the group", map[string]string{"a.ts": a, "b.ts": "import \"./c\";\n", "c.ts": b}, grouped, "b=a.ts,b.ts,c.ts"},
		{"test files stay apart", map[string]string{"a.ts": "import \"./a.test\";\n", "a.test.ts": b}, "", "a=a.ts"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var got []string
			for _, r := range regenerate(t, tc.files, tc.written).Rules {
				if r.Kind() == libraryKind {
					got = append(got, r.Name()+"="+strings.Join(r.AttrStrings("srcs"), ","))
				}
			}
			slices.Sort(got)
			if joined := strings.Join(got, " "); joined != tc.want {
				t.Errorf("libraries = %q, want %q", joined, tc.want)
			}
		})
	}
}

func TestImportsIndexesNonTestOnly(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(libraryKind, "demo")
	lib.SetAttr("srcs", []string{"demo.ts", "notes.txt"})
	imports := lang.Imports(&config.Config{}, lib, nil)
	if len(imports) != 2 || imports[0].Lang != languageName || imports[0].Imp != "demo" || imports[1].Imp != "notes.txt" {
		t.Errorf("imports = %+v", imports)
	}
	testRule := rule.NewRule(libraryKind, "demo_test")
	testRule.SetAttr("srcs", []string{"demo.test.ts"})
	if got := lang.Imports(&config.Config{}, testRule, nil); got != nil {
		t.Errorf("test imports = %+v, want nil", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(testKind, "demo_test"), nil); got != nil {
		t.Errorf("test-kind imports = %+v, want nil", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(libraryKind, "empty"), nil); got != nil {
		t.Errorf("srcless imports = %+v, want nil", got)
	}
}

func resolverIndex(lang *typescriptLang, entries ...struct {
	pkg  string
	name string
	ext  string
},
) *resolve.RuleIndex {
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		if _, ok := typescriptKinds[r.Kind()]; ok {
			return lang
		}
		return nil
	})
	for _, entry := range entries {
		ext := entry.ext
		if ext == "" {
			ext = ".ts"
		}
		r := rule.NewRule(libraryKind, entry.name)
		r.SetAttr("srcs", []string{entry.name + ext})
		if IsTestFile(entry.name + ext) {
			continue
		}
		index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(entry.pkg, "BUILD.bazel"), entry.pkg))
	}
	index.Finish()
	return index
}

func TestResolveBranches(t *testing.T) {
	l := newLang()
	index := resolverIndex(l,
		struct {
			pkg, name string
			ext       string
		}{"lib/b", "b", ".ts"},
		struct {
			pkg, name string
			ext       string
		}{"lib/a", "a", ".tsx"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	r := rule.NewRule(libraryKind, "app")
	l.Resolve(cfg, index, nil, r, refs("lib/b/b", "lib/a/a"), label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib/a,//lib/b" {
		t.Errorf("resolved deps = %q", got)
	}

	self := rule.NewRule(libraryKind, "a")
	self.SetAttr("srcs", []string{"a.ts"})
	l.Resolve(cfg, index, nil, self, refs("lib/a/a", "lib/a/a"), label.New("", "lib/a", "a"))
	if self.Attr("deps") != nil {
		t.Errorf("self dependency was emitted: %v", self.AttrStrings("deps"))
	}

	std := rule.NewRule(libraryKind, "uses_std")
	l.Resolve(cfg, index, nil, std, refs("fs"), label.New("", "app", "uses_std"))
	if std.Attr("deps") != nil || len(l.Errors()) != 0 {
		t.Errorf("stdlib resolution = %v, errors = %v", std.AttrStrings("deps"), l.Errors())
	}

	hand := rule.NewRule(libraryKind, "hand")
	hand.SetAttr("deps", []string{":kept"})
	l.Resolve(cfg, index, nil, hand, refs("lib/a/a"), label.New("", "app", "hand"))
	if got := strings.Join(hand.AttrStrings("deps"), ","); got != "//lib/a,:kept" {
		t.Errorf("merged deps = %q", got)
	}

	l.Resolve(cfg, index, nil, rule.NewRule(libraryKind, "unknown"), refs("unknown"), label.New("", "app", "unknown"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "unresolved import") || !strings.Contains(l.Errors()[0], `or add "# gazelle:dx_ignore_import typescript unknown" to app/BUILD.bazel`) {
		t.Errorf("unresolved errors = %v", l.Errors())
	}
}

func TestResolveAmbiguous(t *testing.T) {
	l := newLang()
	cfg := fixture.ResolverConfig(t, nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
	for _, entry := range [][2]string{{"x", "same.ts"}, {"y", "same.ts"}} {
		r := rule.NewRule(libraryKind, entry[0])
		r.SetAttr("srcs", []string{entry[1]})
		index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join("one", "BUILD.bazel"), "one"))
	}
	index.Finish()
	l.Resolve(cfg, index, nil, rule.NewRule(libraryKind, "app"), refs("one/same"), label.New("", "app", "app"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "ambiguous") {
		t.Errorf("ambiguity = %v", l.Errors())
	}
	if len(l.Errors()) == 1 && !strings.Contains(l.Errors()[0], `; add "# gazelle:resolve typescript one/same <label>" to app/BUILD.bazel`) {
		t.Errorf("ambiguous error = %q, want the resolve remedy", l.Errors()[0])
	}
}

func TestApparentLoadsDefault(t *testing.T) {
	l := newLang()
	got := l.ApparentLoads(func(string) string { return "" })
	found := false
	for _, load := range got {
		if load.Name == "@rules_dx//typescript:defs.bzl" && slices.Contains(load.Symbols, "typescript_binary") {
			found = true
		}
	}
	if !found {
		t.Errorf("default apparent loads = %+v, want typescript_binary from @rules_dx//typescript:defs.bzl", got)
	}
}

func TestImportsNonProjectKind(t *testing.T) {
	lang := NewLanguage()
	if got := lang.Imports(&config.Config{}, rule.NewRule("filegroup", "x"), nil); got != nil {
		t.Errorf("non-project imports = %+v, want nil", got)
	}
}

func TestGeneratePlainTestKeepsHandwrittenRunner(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	fixture.Write(t, root, "pkg/demo/plain.test.ts", "import { test } from \"node:test\";\ntest(\"ok\", () => {});\n")
	file := rule.EmptyFile("BUILD.bazel", "pkg/demo")
	file.Rules = append(file.Rules, nodeRunnerTest("plain_test"))
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"plain.test.ts"},
		File:         file,
	})
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %v, want none", l.Errors())
	}
	for _, r := range result.Gen {
		if r.Kind() == testKind && r.Name() == "plain_test" {
			t.Fatalf("emitted %s(%s) beside hand-written %s", r.Kind(), r.Name(), testKind)
		}
	}
	if len(result.Gen) != len(result.Imports) {
		t.Fatalf("generated %d rules and %d import sets, want aligned", len(result.Gen), len(result.Imports))
	}
}

func TestRepeatedBasenamesKeepSourceIdentity(t *testing.T) {
	result := generateFixture(t, map[string]string{
		"pkg/demo/main.ts": "import { a } from \"../a/util\";\nimport { b } from \"../b/util.ts\";\n",
	}, []string{"main.ts"})
	imports := result.Imports[0]
	if got := strings.Join(common.RefRoots(importRefs(imports)), ","); got != "pkg/a/util,pkg/b/util" {
		t.Fatalf("imports = %q, want pkg/a/util,pkg/b/util", got)
	}
	l := newLang()
	index := resolverIndex(l,
		struct {
			pkg, name string
			ext       string
		}{"pkg/a", "util", ".ts"},
		struct {
			pkg, name string
			ext       string
		}{"pkg/b", "util", ".ts"},
	)
	r := rule.NewRule(libraryKind, "main")
	l.Resolve(fixture.ResolverConfig(t, nil), index, nil, r, imports, label.New("", "pkg/demo", "main"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//pkg/a:util,//pkg/b:util" {
		t.Errorf("deps = %q, want //pkg/a:util,//pkg/b:util", got)
	}
	if len(l.Errors()) != 0 {
		t.Errorf("errors = %v, want none", l.Errors())
	}

	cfg := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "typescript typescript pkg/a/util //mapped:a"}})
	r = rule.NewRule(libraryKind, "main")
	l.Resolve(cfg, index, nil, r, imports, label.New("", "pkg/demo", "main"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//mapped:a,//pkg/b:util" {
		t.Errorf("override deps = %q, want //mapped:a,//pkg/b:util", got)
	}
}

func TestResolveParentDirImport(t *testing.T) {
	files := map[string]string{
		"pkg/demo/a.ts": "import x from \"..\";\n",
	}
	result := generateFixture(t, files, []string{"a.ts"})
	if len(result.Imports) == 0 {
		t.Fatal("no imports generated")
	}
	l := newLang()
	index := resolverIndex(l, struct{ pkg, name, ext string }{"pkg", "index", ""})
	cfg := fixture.ResolverConfig(t, nil)
	r := rule.NewRule(libraryKind, "a")
	l.Resolve(cfg, index, nil, r, result.Imports[0], label.New("", "pkg/demo", "a"))
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %v", l.Errors())
	}
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//pkg:index" {
		t.Errorf("deps = %q", got)
	}

	escape := generateFixture(t, map[string]string{
		"pkg/demo/a.ts": "import x from \"../../..\";\n",
	}, []string{"a.ts"})
	l = newLang()
	r = rule.NewRule(libraryKind, "a")
	l.Resolve(cfg, resolverIndex(l), nil, r, escape.Imports[0], label.New("", "pkg/demo", "a"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "unresolved import") {
		t.Errorf("errors = %v, want one unresolved import", l.Errors())
	}
}

func TestResolveIndexDottedAndAssets(t *testing.T) {
	files := map[string]string{
		"pkg/demo/app.ts": "import c from \"./components\";\nimport p from \"./config.prod\";\nimport s from \"./styles.module.css\";\nimport x from \"./x\";\n",
	}
	result := generateFixture(t, files, []string{"app.ts"})
	if len(result.Imports) == 0 {
		t.Fatal("no imports generated")
	}
	imports := result.Imports[0]
	l := newLang()
	index := resolverIndex(l,
		struct{ pkg, name, ext string }{"pkg/demo/components", "index", ""},
		struct{ pkg, name, ext string }{"pkg/demo", "config.prod", ""},
		struct{ pkg, name, ext string }{"pkg/demo", "config", ""},
		struct{ pkg, name, ext string }{"pkg/demo", "x", ""},
		struct{ pkg, name, ext string }{"pkg/demo/x", "index", ""},
	)
	cfg := fixture.ResolverConfig(t, nil)
	r := rule.NewRule(libraryKind, "app")
	l.Resolve(cfg, index, nil, r, imports, label.New("", "pkg/demo", "app"))
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %v", l.Errors())
	}
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//pkg/demo/components:index,:config.prod,:x" {
		t.Errorf("deps = %q", got)
	}

	owned := rule.NewRule(libraryKind, "data")
	owned.SetAttr("srcs", []string{"data.json", "data.d.ts"})
	specs := slices.DeleteFunc(l.Imports(cfg, owned, rule.EmptyFile("pkg/demo/BUILD.bazel", "pkg/demo")), func(spec resolve.ImportSpec) bool { return spec.Lang != languageName })
	if len(specs) != 1 || specs[0].Imp != "pkg/demo/data.json" {
		t.Fatalf("asset imports = %v", specs)
	}
	handIndex := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
	handIndex.AddRule(config.New(), owned, rule.EmptyFile("pkg/demo/BUILD.bazel", "pkg/demo"))
	handIndex.Finish()
	r = rule.NewRule(libraryKind, "app")
	l.Resolve(cfg, handIndex, nil, r, common.WrapRefImportSet([]common.ImportRef{{Root: "pkg/demo/data.json", Relative: true, Ext: ".json"}}), label.New("", "pkg/demo", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != ":data" {
		t.Errorf("owned asset deps = %q", got)
	}

	missing := rule.NewRule(libraryKind, "missing")
	l.Resolve(cfg, index, nil, missing, common.WrapRefImportSet([]common.ImportRef{{Root: "pkg/demo/nope", Relative: true}}), label.New("", "pkg/demo", "missing"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "unresolved import") {
		t.Errorf("missing errors = %v", l.Errors())
	}
}

func declNames(result language.GenerateResult) string {
	var out []string
	for _, r := range result.Gen {
		out = append(out, r.Kind()+":"+r.Name())
	}
	sort.Strings(out)
	return strings.Join(out, ",")
}

func generateWithFile(t *testing.T, files map[string]string, regular []string, f *rule.File) (language.GenerateResult, *typescriptLang) {
	t.Helper()
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	for name, content := range files {
		fixture.Write(t, root, name, content)
	}
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: regular,
		File:         f,
	})
	return result, l
}

func TestGenerateDeclarations(t *testing.T) {
	const decl = "export declare const x: number;\n"
	const src = "export const y = 1;\n"
	t.Run("mts and cts", func(t *testing.T) {
		result, _ := generateWithFile(t, map[string]string{
			"pkg/demo/a.ts": src, "pkg/demo/b.d.mts": decl, "pkg/demo/c.d.cts": decl,
		}, []string{"a.ts", "b.d.mts", "c.d.cts"}, nil)
		if got := declNames(result); got != "typescript_library:a,typescript_library:b,typescript_library:c" {
			t.Fatalf("rules = %s", got)
		}
		if got := ruleOf(result, libraryKind, "c").AttrStrings("declaration_srcs"); strings.Join(got, ",") != "c.d.cts" {
			t.Errorf("c declaration_srcs = %v", got)
		}
	})
	t.Run("source with same stem owns it", func(t *testing.T) {
		result, _ := generateWithFile(t, map[string]string{
			"pkg/demo/foo.ts": src, "pkg/demo/foo.d.ts": decl,
		}, []string{"foo.ts", "foo.d.ts"}, nil)
		if got := declNames(result); got != "typescript_library:foo" {
			t.Fatalf("rules = %s", got)
		}
		if len(result.Gen[0].AttrStrings("declaration_srcs")) != 0 {
			t.Errorf("source rule gained declaration_srcs")
		}
	})
	t.Run("two declarations with one stem", func(t *testing.T) {
		result, l := generateWithFile(t, map[string]string{
			"pkg/demo/a.ts": src, "pkg/demo/foo.d.ts": decl, "pkg/demo/foo.d.mts": decl,
		}, []string{"a.ts", "foo.d.ts", "foo.d.mts"}, nil)
		if got := declNames(result); got != "typescript_library:a,typescript_library:foo,typescript_library:foo_d_mts" || len(l.Errors()) != 0 {
			t.Fatalf("rules = %s, errors = %v", got, l.Errors())
		}
	})
	t.Run("hand rule owns it", func(t *testing.T) {
		f := rule.EmptyFile("BUILD.bazel", "pkg/demo")
		types := rule.NewRule(libraryKind, "types")
		types.SetAttr("declaration_srcs", []string{"widget.d.ts"})
		f.Rules = append(f.Rules, types)
		result, _ := generateWithFile(t, map[string]string{
			"pkg/demo/a.ts": src, "pkg/demo/widget.d.ts": decl,
		}, []string{"a.ts", "widget.d.ts"}, f)
		if got := declNames(result); got != "typescript_library:a" {
			t.Fatalf("rules = %s", got)
		}
	})
	t.Run("own earlier output is regenerated", func(t *testing.T) {
		f := rule.EmptyFile("BUILD.bazel", "pkg/demo")
		w := rule.NewRule(libraryKind, "widget")
		w.SetAttr("declaration_srcs", []string{"widget.d.ts"})
		f.Rules = append(f.Rules, w)
		result, _ := generateWithFile(t, map[string]string{
			"pkg/demo/a.ts": src, "pkg/demo/widget.d.ts": decl,
		}, []string{"a.ts", "widget.d.ts"}, f)
		if got := declNames(result); got != "typescript_library:a,typescript_library:widget" || len(result.Empty) != 0 {
			t.Fatalf("rules = %s, empty = %v", got, result.Empty)
		}
	})
	t.Run("main declaration gets no binary", func(t *testing.T) {
		result, _ := generateWithFile(t, map[string]string{
			"pkg/demo/a.ts": src, "pkg/demo/main.d.ts": decl,
		}, []string{"a.ts", "main.d.ts"}, nil)
		if got := declNames(result); got != "typescript_library:a,typescript_library:main" {
			t.Fatalf("rules = %s", got)
		}
	})
	t.Run("source rule keeps declaration_srcs", func(t *testing.T) {
		f := rule.EmptyFile("BUILD.bazel", "pkg/demo")
		a := rule.NewRule(libraryKind, "a")
		a.SetAttr("srcs", []string{"a.ts"})
		a.SetAttr("declaration_srcs", []string{"shared.d.ts"})
		f.Rules = append(f.Rules, a)
		result, _ := generateWithFile(t, map[string]string{
			"pkg/demo/a.ts": src, "pkg/demo/shared.d.ts": decl,
		}, []string{"a.ts", "shared.d.ts"}, f)
		if got := declNames(result); got != "typescript_library:a" {
			t.Fatalf("rules = %s", got)
		}
		if got := strings.Join(result.Gen[0].AttrStrings("declaration_srcs"), ","); got != "shared.d.ts" {
			t.Errorf("declaration_srcs = %q", got)
		}
	})
}

func TestImportsIndexesDeclarations(t *testing.T) {
	lang := NewLanguage()
	r := rule.NewRule(libraryKind, "types")
	r.SetAttr("srcs", []string{"widget.ts"})
	r.SetAttr("declaration_srcs", []string{"widget.d.ts", ":bindings", "sub/x.d.ts", "other.d.mts"})
	f := rule.EmptyFile("pkg/BUILD.bazel", "pkg")
	var got []string
	for _, spec := range lang.Imports(&config.Config{}, r, f) {
		if spec.Lang == languageName {
			got = append(got, spec.Imp)
		}
	}
	if strings.Join(got, ",") != "pkg/widget,pkg/other" {
		t.Errorf("imports = %v", got)
	}
}

func TestGenerateTestPackageJSONFollowsRootManifest(t *testing.T) {
	result := generateFixture(t, map[string]string{
		"package.json":            "{\"type\": \"module\", \"devDependencies\": {\"jest-cli\": \"1\", \"jest-junit\": \"1\"}}\n",
		"pkg/demo/helper.ts":      "export const helper = 1;\n",
		"pkg/demo/helper.test.ts": "import { helper } from \"./helper\";\n",
	}, []string{"helper.ts", "helper.test.ts"})
	var test *rule.Rule
	for _, r := range result.Gen {
		if r.Kind() == testKind {
			test = r
		}
	}
	if test == nil {
		t.Fatalf("missing %s in %v", testKind, result.Gen)
	}
	for _, attr := range []string{"node_modules", "package_json"} {
		if test.Attr(attr) != nil {
			t.Errorf("test writes the default %s = %q", attr, test.AttrString(attr))
		}
	}
}

func TestMergeKeepsHandSetNpmInputs(t *testing.T) {
	hand := rule.NewRule(testKind, "helper_test")
	want := map[string]string{"node_modules": "//pkg:node_modules", "package_json": "//pkg:package_json"}
	for attr, value := range want {
		hand.SetAttr(attr, value)
	}
	rule.MergeRules(rule.NewRule(testKind, "helper_test"), hand, typescriptKinds[testKind].MergeableAttrs, "BUILD.bazel")
	for attr, value := range want {
		if got := hand.AttrString(attr); got != value {
			t.Errorf("merged %s = %q, want the hand-set %s", attr, got, value)
		}
	}
}

func TestResolveTSConfigPaths(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	for name, content := range map[string]string{
		"CONFIG":     `{"extends": "./CONFIGBASE", "compilerOptions": {"baseUrl": "."}}`,
		"CONFIGBASE": `{"compilerOptions": {"paths": {"@/*": ["./*"], "~utils": ["./lib/util.ts"], "fs": ["./lib/util.ts"]}}}`,
		"bad/CONFIG": `{`,
	} {
		name = strings.NewReplacer("CONFIGBASE", "tsconfig.base.json", "CONFIG", "tsconfig.json").Replace(name)
		p := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(strings.ReplaceAll(content, "CONFIGBASE", "tsconfig.base.json")), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	l := newLang()
	cfg := fixture.ResolverConfig(t, nil)
	cfg.RepoRoot = root
	l.Configure(cfg, "", nil)
	app := cfg.Clone()
	l.Configure(app, "app", nil)
	if len(l.Errors()) != 0 {
		t.Fatalf("configure errors = %v", l.Errors())
	}
	type entry = struct {
		pkg, name string
		ext       string
	}
	index := resolverIndex(l, entry{"lib", "util", ""}, entry{"lib/components", "index", ""})
	for _, tc := range []struct{ name, want string }{
		{"@/lib/util", "//lib:util"},
		{"~utils", "//lib:util"},
		{"lib/util", "//lib:util"},
		{"@/components", ""},
		{"@/lib/components", "//lib/components:index"},
		{"fs", ""},
	} {
		r := rule.NewRule(libraryKind, "main")
		l.Resolve(app, index, nil, r, refs(tc.name), label.New("", "app", "main"))
		if got := strings.Join(r.AttrStrings("deps"), ","); got != tc.want {
			t.Errorf("%q deps = %q, want %q", tc.name, got, tc.want)
		}
	}
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], `unresolved import "@/components"`) {
		t.Errorf("errors = %v", l.Errors())
	}
	l.Before(context.Background())
	l.Resolve(app, index, nil, rule.NewRule(libraryKind, "main"), refs("react"), label.New("", "app", "main"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "tsconfig/jsconfig paths alias") {
		t.Errorf("react errors = %v", l.Errors())
	}
	l.Before(context.Background())
	l.Configure(app.Clone(), "bad", nil)
	if len(l.Errors()) != 1 || !strings.HasPrefix(l.Errors()[0], "tsconfig: //bad/tsconfig.json: ") {
		t.Errorf("malformed errors = %v", l.Errors())
	}
}

func refs(roots ...string) any {
	out := make([]common.ImportRef, 0, len(roots))
	for _, root := range roots {
		out = append(out, common.ImportRef{Root: root})
	}
	return common.WrapRefImportSet(out)
}

func importRefs(raw any) []common.ImportRef {
	out, _ := common.UnwrapRefImportSet(raw)
	return out
}

func TestResolveUnownedJSONImportIsReported(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "catalog/prices.json", "{}\n")
	cfg := fixture.ResolverConfig(t, nil)
	cfg.RepoRoot = root
	l := newLang()
	r := rule.NewRule(libraryKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, common.WrapRefImportSet([]common.ImportRef{{Root: "catalog/prices.json", Relative: true, Ext: ".json"}}), label.New("", "pkg/app", "app"))
	want := "add prices.json to the srcs of a javascript_library in //catalog"
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], want) || r.Attr("deps") != nil {
		t.Errorf("errors = %v, deps = %v, want %q", l.Errors(), r.AttrStrings("deps"), want)
	}
}

func TestResolveAmbiguousIncludingSelfIsSkipped(t *testing.T) {
	l := newLang()
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
	for _, entry := range [][2]string{{"x", "same.ts"}, {"y", "same.tsx"}} {
		r := rule.NewRule(libraryKind, entry[0])
		r.SetAttr("srcs", []string{entry[1]})
		index.AddRule(config.New(), r, rule.EmptyFile("one/BUILD.bazel", "one"))
	}
	index.Finish()
	r := rule.NewRule(libraryKind, "x")
	l.Resolve(fixture.ResolverConfig(t, nil), index, nil, r, refs("one/same"), label.New("", "one", "x"))
	if len(l.Errors()) != 0 || r.Attr("deps") != nil {
		t.Errorf("self-including ambiguity: errors = %v, deps = %v, want silent skip", l.Errors(), r.AttrStrings("deps"))
	}
}

func nodeRunnerTest(name string) *rule.Rule {
	r := rule.NewRule(testKind, name)
	r.SetAttr("runner", "node")
	return r
}

func TestGenerateKeepsNodeRunnerTestWithoutSource(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	fixture.Write(t, root, "pkg/demo/other.test.ts", "export {};\n")
	file := rule.EmptyFile("BUILD.bazel", "pkg/demo")
	file.Rules = append(file.Rules, nodeRunnerTest("gone_test"))
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"other.test.ts"},
		File:         file,
	})
	for _, r := range result.Empty {
		if r.Name() == "gone_test" {
			t.Fatalf("empty = %v, want gone_test kept", result.Empty)
		}
	}
}

func generateAt(t *testing.T, root, rel string, regular ...string) (language.GenerateResult, *typescriptLang) {
	t.Helper()
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root, ValidBuildFileNames: []string{"BUILD.bazel"}},
		Dir:          filepath.Join(root, filepath.FromSlash(rel)),
		Rel:          rel,
		RegularFiles: regular,
	})
	return result, l
}

func ruleOf(result language.GenerateResult, kind, name string) *rule.Rule {
	for _, r := range result.Gen {
		if r.Kind() == kind && r.Name() == name {
			return r
		}
	}
	return nil
}

func TestGenerateTSConfigTargetExtendsParent(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	fixture.Write(t, root, "libs/greet/tsconfig.json", "{\n  // JSONC\n  \"extends\": \"../../tsconfig.json\",\n}\n")
	fixture.Write(t, root, "libs/greet/index.ts", "export const x = 1;\n")
	result, l := generateAt(t, root, "libs/greet", "index.ts", "tsconfig.json")
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %q", l.Errors())
	}
	cfg := ruleOf(result, configKind, configName)
	if cfg == nil || cfg.AttrString("src") != "tsconfig.json" || strings.Join(cfg.AttrStrings("deps"), ",") != "//:tsconfig" {
		t.Fatalf("typescript_config = %v", cfg)
	}
	lib := ruleOf(result, libraryKind, "index")
	if lib == nil || lib.AttrString("tsconfig") != ":tsconfig" {
		t.Fatalf("project = %v, want tsconfig :tsconfig", lib)
	}
	root2, _ := generateAt(t, root, "")
	if rootCfg := ruleOf(root2, configKind, configName); rootCfg == nil || rootCfg.Attr("deps") != nil {
		t.Errorf("root typescript_config = %v, want one without deps", rootCfg)
	}
}

func TestGenerateTSConfigTargetExtendsParentDir(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "libs/tsconfig.json", "{}\n")
	fixture.Write(t, root, "libs/greet/tsconfig.json", `{"extends": ".."}`)
	result, l := generateAt(t, root, "libs/greet", "tsconfig.json")
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %q", l.Errors())
	}
	cfg := ruleOf(result, configKind, configName)
	if cfg == nil || strings.Join(cfg.AttrStrings("deps"), ",") != "//libs:tsconfig" {
		t.Fatalf("typescript_config = %v, want deps //libs:tsconfig", cfg)
	}
}

func TestGenerateNearestAncestorTSConfig(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	fixture.Write(t, root, "package.json", jestManifest)
	fixture.Write(t, root, "a/b/lib.ts", "export const x = 1;\n")
	fixture.Write(t, root, "a/b/lib.test.ts", "import { x } from \"./lib\";\n")
	result, _ := generateAt(t, root, "a/b", "lib.ts", "lib.test.ts")
	for _, r := range result.Gen {
		if r.Attr("tsconfig") != nil || r.Attr("declaration") != nil {
			t.Errorf("%s writes the defaults tsconfig %v declaration %v", r.Name(), r.Attr("tsconfig"), r.Attr("declaration"))
		}
	}
	fixture.Write(t, root, "main.ts", "export {};\n")
	atRoot, _ := generateAt(t, root, "", "main.ts")
	if bin := ruleOf(atRoot, binaryKind, "main_bin"); bin == nil || bin.Attr("tsconfig") != nil {
		t.Errorf("binary of the root package = %v, want one without tsconfig", bin)
	}
	fixture.Write(t, root, "a/tsconfig.json", "{}\n")
	nested, _ := generateAt(t, root, "a/b", "lib.ts", "lib.test.ts")
	if len(nested.Gen) != 2 {
		t.Errorf("generated %v, want a library and a test", nested.Gen)
	}
	for _, r := range nested.Gen {
		if got := r.AttrString("tsconfig"); got != "//a:tsconfig" {
			t.Errorf("%s tsconfig = %q, want //a:tsconfig", r.Name(), got)
		}
	}
	if test := ruleOf(result, testKind, "lib_test"); test == nil || test.Attr("node_options") != nil {
		t.Errorf("test %v sets node_options outside an ESM package", test)
	}
}

func TestGenerateSkipsLooseFileOutsideATypeScriptProject(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "extra/spec.ts", "export const spec = 1;\n")
	common.TakeSkippedFiles()
	result, l := generateAt(t, root, "extra", "spec.ts")
	fixture.WantErrors(t, l.Errors())
	if len(result.Gen) != 0 {
		t.Errorf("generated %v without a tsconfig", result.Gen)
	}
	notices := common.TakeSkippedFiles()
	if len(notices) != 1 || notices[0].Path != "extra/spec.ts" {
		t.Errorf("notices = %v, want one for extra/spec.ts", notices)
	}
}

func TestGenerateWithoutTSConfigFails(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "package.json", "{}\n")
	fixture.Write(t, root, "a/lib.ts", "export const x = 1;\n")
	result, l := generateAt(t, root, "a", "lib.ts")
	if len(result.Gen) != 0 {
		t.Errorf("generated %v without a tsconfig", result.Gen)
	}
	if errs := l.Errors(); len(errs) != 1 || !strings.Contains(errs[0], "add tsconfig.json at the repo root") {
		t.Errorf("errors = %q", errs)
	}
	for attr, value := range map[string]string{"tsconfig": "tsconfig.json", "extends": "//cfg:base"} {
		hand := rule.EmptyFile("BUILD.bazel", "a")
		kept := rule.NewRule(libraryKind, "lib")
		kept.SetAttr(attr, value)
		kept.Insert(hand)
		hand.Sync()
		l = newLang()
		l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "a"), Rel: "a", RegularFiles: []string{"lib.ts"}, File: hand})
		if len(l.Errors()) != 0 {
			t.Errorf("hand-set %s still failed: %q", attr, l.Errors())
		}
	}
	deleted, err := rule.LoadData("BUILD.bazel", "a", []byte(`typescript_config(name = "tsconfig", src = "tsconfig.json", visibility = ["//visibility:public"])

typescript_library(name = "lib", srcs = ["lib.ts"], tsconfig = ":tsconfig")
`))
	if err != nil {
		t.Fatal(err)
	}
	l = newLang()
	l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "a"), Rel: "a", RegularFiles: []string{"lib.ts"}, File: deleted})
	fixture.WantErrors(t, l.Errors(), "add tsconfig.json at the repo root")
}

func TestGenerateWithoutTSConfigForFilesOfOtherTargets(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "a/lib.ts", "export const x = 1;\n")
	file, err := rule.LoadData("BUILD.bazel", "a", []byte(`filegroup(name = "samples", srcs = ["lib.ts"], tags = ["no-format", "no-lint", "no-typecheck"])
`))
	if err != nil {
		t.Fatal(err)
	}
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "a"), Rel: "a", RegularFiles: []string{"lib.ts"}, File: file})
	fixture.WantErrors(t, l.Errors())
	if len(result.Gen) != 0 {
		t.Errorf("generated %v for a file that the filegroup owns", result.Gen)
	}
}

func TestGenerateWithRootConfigTarget(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.base.json", "{}\n")
	fixture.Write(t, root, "BUILD.bazel", "typescript_config(name = \"tsconfig\", src = \"tsconfig.base.json\")\n")
	fixture.Write(t, root, "a/lib.ts", "export const x = 1;\n")
	result, l := generateAt(t, root, "a", "lib.ts")
	fixture.WantErrors(t, l.Errors())
	if lib := ruleOf(result, libraryKind, "lib"); lib == nil || lib.Attr("tsconfig") != nil {
		t.Errorf("library = %v, want one without tsconfig", lib)
	}
	fixture.Write(t, root, "BUILD.bazel", "typescript_config(name = \"tsconfig\", src = \"tsconfig.json\", visibility = [\"//visibility:public\"])\n")
	_, l = generateAt(t, root, "a", "lib.ts")
	fixture.WantErrors(t, l.Errors(), "add tsconfig.json at the repo root")
}

func TestGenerateKeepsExtendsWithoutTSConfig(t *testing.T) {
	const build = `typescript_library(name = "lib", srcs = ["lib.ts"], extends = "//cfg:base")
`
	for _, files := range []map[string]string{
		{"lib.ts": "export const x = 1;\n"},
		{"lib.ts": "export const x = 1;\n", "tsconfig.json": "{}\n"},
	} {
		file := regenerate(t, files, build)
		lib := common.ExistingRule(file, libraryKind, "lib")
		if lib == nil || lib.Attr("tsconfig") != nil || lib.AttrString("extends") != "//cfg:base" {
			t.Errorf("with %d files: library = %v, want extends and no tsconfig", len(files), lib)
		}
	}
}

func TestGenerateSkipsQtTranslations(t *testing.T) {
	const translation = "<?xml version=\"1.0\"?>\n<!DOCTYPE TS>\n<TS></TS>\n"
	root := t.TempDir()
	fixture.Write(t, root, "translations/de.ts", translation)
	if result, l := generateAt(t, root, "translations", "de.ts"); len(result.Gen) != 0 || len(l.Errors()) != 0 {
		t.Errorf("without a tsconfig: generated %v, errors %q", result.Gen, l.Errors())
	}

	file := regenerate(t, map[string]string{"app.ts": "export {};\n", "app.d.ts": translation, "de.ts": translation}, `typescript_library(name = "de", srcs = ["de.ts"], declaration = True, tsconfig = "//:tsconfig")
`)
	if len(file.Rules) != 1 || file.Rules[0].Name() != "app" {
		t.Errorf("rules = %v, want only app", file.Rules)
	}

	fixture.Write(t, root, "unreadable/de.ts/child", "")
	result, l := generateAt(t, root, "unreadable", "de.ts")
	fixture.WantErrors(t, l.Errors(), "read de.ts: ")
	if len(result.Gen) != 0 {
		t.Errorf("generated %v from an unreadable file", result.Gen)
	}
}

func TestGenerateWritesWhatTheConfigNeeds(t *testing.T) {
	const (
		isolated = `{"compilerOptions": {"isolatedDeclarations": true}}`
		shared   = `{"extends": "./base.json"}`
		bundler  = `{"extends": "astro/tsconfigs/strict", "compilerOptions": {"jsx": "preserve"}}`
	)
	for _, tc := range []struct {
		name, src, config, build, checked, jsx string
	}{
		{"nothing set", "lib.ts", `{}`, "", "False", ""},
		{"isolated", "lib.ts", isolated, "", "", ""},
		{"isolated through extends", "lib.ts", shared, "", "", ""},
		{"turned off again", "lib.ts", `{"extends": "./base.json", "compilerOptions": {"isolatedDeclarations": false}}`, "", "False", ""},
		{"a package and jsx", "view.tsx", bundler, "", "False", "True"},
		{"jsx without tsx", "lib.ts", bundler, "", "False", ""},
		{"other jsx", "view.tsx", `{"compilerOptions": {"jsx": "react-jsx"}}`, "", "False", ""},
		{"existing target", "lib.ts", `{}`, `typescript_library(name = "lib", srcs = ["lib.ts"])`, "False", ""},
		{"value by hand", "lib.ts", `{}`, `typescript_library(name = "lib", srcs = ["lib.ts"], isolated_typecheck = True)`, "True", ""},
		{"own config", "lib.ts", `{}`, `typescript_library(name = "lib", srcs = ["lib.ts"], tsconfig = "other.json")`, "", ""},
		{"own extends", "lib.ts", `{}`, `typescript_library(name = "lib", srcs = ["lib.ts"], extends = "//cfg:base")`, "", ""},
		{"program", "main.ts", `{}`, "", "False", ""},
		{"test", "lib.test.ts", `{}`, "", "False", ""},
		{"test with jsx", "view.test.tsx", bundler, "", "False", "True"},
	} {
		file := regenerate(t, map[string]string{tc.src: "import \"node:test\";\n", "tsconfig.json": tc.config, "base.json": isolated}, tc.build+"\n")
		found := false
		for _, r := range file.Rules {
			if r.Kind() == configKind {
				continue
			}
			found = true
			for attr, want := range map[string]string{"isolated_typecheck": tc.checked, "preserve_jsx": tc.jsx} {
				got := ""
				if value := r.Attr(attr); value != nil {
					got = build.FormatString(value)
				}
				if got != want {
					t.Errorf("%s: %s %s = %q, want %q", tc.name, r.Name(), attr, got, want)
				}
			}
		}
		if !found {
			t.Errorf("%s: no target", tc.name)
		}
	}
}

func TestMergeKeepsHandSetTSConfig(t *testing.T) {
	info := libraryKindInfo()
	gen := rule.NewRule(libraryKind, "lib")
	gen.SetAttr("tsconfig", "//a:tsconfig")
	hand := rule.NewRule(libraryKind, "lib")
	hand.SetAttr("tsconfig", "tsconfig.app.json")
	rule.MergeRules(gen, hand, info.MergeableAttrs, "BUILD.bazel")
	if got := hand.AttrString("tsconfig"); got != "tsconfig.app.json" {
		t.Errorf("merged tsconfig = %q, want the hand-set one", got)
	}
}

func TestGenerateSkipsFoldersNoLockInstalls(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	fixture.Write(t, root, "package.json", `{"devDependencies":{"typescript":"1"}}`)
	fixture.Write(t, root, "pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
	fixture.Write(t, root, "template/package.json", `{"devDependencies":{"cypress":"1"}}`)
	fixture.Write(t, root, "template/e2e/support.ts", "export {};\n")
	common.TakeSkippedFiles()
	result, l := generateAt(t, root, "template/e2e", "support.ts")
	fixture.WantErrors(t, l.Errors())
	if ruleOf(result, libraryKind, "support") != nil {
		t.Errorf("generated %v, want no library", result.Gen)
	}
	notices := common.TakeSkippedFiles()
	if len(notices) != 1 || notices[0].Path != "template/e2e/support.ts" || !strings.Contains(notices[0].Message, `template/package.json declares "cypress", which no lock installs`) {
		t.Errorf("notices = %v, want the missing dependency", notices)
	}
}

func TestGenerateESMJestOptionAndPreflight(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	fixture.Write(t, root, "package.json", jestManifest)
	fixture.Write(t, root, "libs/greet/package.json", "{\"type\": \"module\"}\n")
	fixture.Write(t, root, "libs/greet/greet.test.ts", "export {};\n")
	result, _ := generateAt(t, root, "libs/greet", "greet.test.ts")
	test := ruleOf(result, testKind, "greet_test")
	if test == nil || strings.Join(test.AttrStrings("node_options"), ",") != "--experimental-vm-modules" {
		t.Fatalf("test = %v, want ESM node_options", test)
	}
	if test.Attr("config") != nil {
		t.Errorf("config = %q without a jest config", test.AttrString("config"))
	}
	fixture.Write(t, root, "libs/greet/jest.config.cjs", "module.exports = {};\n")
	result, _ = generateAt(t, root, "libs/greet", "greet.test.ts", "jest.config.cjs")
	if test = ruleOf(result, testKind, "greet_test"); test == nil || test.AttrString("config") != "jest.config.cjs" {
		t.Fatalf("test = %v, want config jest.config.cjs", test)
	}
	fixture.Write(t, root, "package.json", "{}\n")
	fixture.Write(t, root, "libs/greet/greet.ts", "export {};\n")
	common.TakeSkippedFiles()
	result, l := generateAt(t, root, "libs/greet", "greet.ts", "greet.test.ts")
	fixture.WantErrors(t, l.Errors())
	if ruleOf(result, testKind, "greet_test") != nil || ruleOf(result, libraryKind, "greet") == nil {
		t.Errorf("generated %v, want the library and no test", result.Gen)
	}
	notices := common.TakeSkippedFiles()
	if len(notices) != 1 || notices[0].Path != "libs/greet/greet.test.ts" || !strings.Contains(notices[0].Message, `add "jest-cli" and "jest-junit" to devDependencies in package.json`) {
		t.Errorf("notices = %v, want the jest remedy", notices)
	}
}

func TestGenerateWorkspacePackageListsLibraries(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	fixture.Write(t, root, "package.json", jestManifest)
	fixture.Write(t, root, "pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
	fixture.Write(t, root, "pnpm-workspace.yaml", "packages:\n  - 'libs/*'\n")
	fixture.Write(t, root, "libs/greet/package.json", "{}\n")
	fixture.Write(t, root, "libs/greet/index.ts", "export const x = 1;\n")
	fixture.Write(t, root, "libs/greet/util.ts", "export const y = 1;\n")
	fixture.Write(t, root, "libs/greet/index.test.ts", "export {};\n")
	result, _ := generateAt(t, root, "libs/greet", "index.test.ts", "index.ts", "util.ts")
	pkg := ruleOf(result, packageKind, packageName)
	if pkg == nil || strings.Join(pkg.AttrStrings("srcs"), ",") != "package.json,:index,:util" {
		t.Fatalf("npm_package = %v", pkg)
	}
	again, _ := generateAt(t, root, "libs/greet", "index.test.ts", "index.ts", "util.ts")
	if got := strings.Join(ruleOf(again, packageKind, packageName).AttrStrings("srcs"), ","); got != "package.json,:index,:util" {
		t.Errorf("second run srcs = %q", got)
	}
}

func TestGenerateLeavesTheWorkspacePackageOfAJavaScriptFolderWithGlobalTypesToJavaScript(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	fixture.Write(t, root, "package.json", jestManifest)
	fixture.Write(t, root, "pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
	fixture.Write(t, root, "pnpm-workspace.yaml", "packages:\n  - 'libs/*'\n")
	fixture.Write(t, root, "libs/greet/package.json", "{}\n")
	fixture.Write(t, root, "libs/greet/index.js", "export const x = 1;\n")
	fixture.Write(t, root, "libs/greet/env.d.ts", "declare const X: number;\n")
	result, _ := generateAt(t, root, "libs/greet", "env.d.ts", "index.js")
	if got := strings.Join(ruleOf(result, libraryKind, "env").AttrStrings("declaration_srcs"), ","); got != "env.d.ts" {
		t.Errorf("env declaration_srcs = %q", got)
	}
	if pkg := ruleOf(result, packageKind, packageName); pkg != nil {
		t.Errorf("npm_package = %v, want the one that JavaScript writes", pkg)
	}
}

func TestMissingPackageHintNamesOwningManifest(t *testing.T) {
	spec := newLang().ResolveSpecFor(&config.Config{RepoRoot: t.TempDir()}, rule.NewRule(libraryKind, "x"), label.New("", "pkg", "x"))
	if spec.MissingExternalHint == nil {
		t.Fatal("typescript must name the package.json to add an undeclared import to")
	}
}

func TestGenerateReportsBrokenNpmManifests(t *testing.T) {
	member := map[string]string{"pnpm-lock.yaml": "", "pkg/demo/package.json": "{}"}
	jest := map[string]string{"package.json": jestManifest}
	for _, tc := range []struct {
		name  string
		base  map[string]string
		files map[string]string
		src   string
		want  []string
	}{
		{"missing workspace files", member, nil, "app.ts", nil},
		{"unreadable pnpm-workspace.yaml", member, map[string]string{"pnpm-workspace.yaml/child": ""}, "app.ts", []string{"(pnpm-workspace.yaml)"}},
		{"malformed workspace package.json", member, map[string]string{"package.json": "{"}, "app.ts", []string{"(package.json)"}},
		{"unsupported workspaces", member, map[string]string{"package.json": `{"workspaces": 3}`}, "app.ts", []string{`"workspaces" is neither`}},
		{"valid jest setup", jest, nil, "app.test.ts", nil},
		{"malformed jest package.json", jest, map[string]string{"package.json": "{"}, "app.test.ts", []string{"cannot read the manifest: "}},
		{"malformed owning package.json", jest, map[string]string{"pkg/demo/package.json": "{"}, "app.test.ts", []string{"(pkg/demo/package.json)"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "tsconfig.json", "{}\n")
			fixture.Write(t, root, "pkg/demo/"+tc.src, "export const x = 1;\n")
			fixture.WriteAll(t, root, tc.base)
			fixture.WriteAll(t, root, tc.files)
			l := newLang()
			result := l.GenerateRules(language.GenerateArgs{
				Config:       &config.Config{RepoRoot: root},
				Dir:          filepath.Join(root, "pkg", "demo"),
				Rel:          "pkg/demo",
				RegularFiles: []string{tc.src},
			})
			fixture.WantErrors(t, l.Errors(), tc.want...)
			if generated := len(result.Gen) > 0; generated != (len(tc.want) == 0) {
				t.Errorf("generated %v with errors %q", result.Gen, l.Errors())
			}
		})
	}
}

func TestGenerateModulePackageSourcesDependOnTheirManifest(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tsconfig.json", "{}\n")
	fixture.Write(t, root, "package.json", jestManifest)
	fixture.Write(t, root, "libs/greet/package.json", "{\"type\": \"module\"}\n")
	fixture.Write(t, root, "libs/greet/src/greet.ts", "export const greeting = 1;\n")
	fixture.Write(t, root, "libs/plain/package.json", "{}\n")
	fixture.Write(t, root, "libs/plain/src/plain.ts", "export const greeting = 1;\n")
	specs := func(rel, src string) string {
		result, l := generateAt(t, root, rel, src)
		if len(l.Errors()) != 0 || len(result.Imports) != 1 {
			t.Fatalf("errors = %q, imports = %v", l.Errors(), result.Imports)
		}
		var specs []string
		for _, ref := range importRefs(result.Imports[0]) {
			specs = append(specs, ref.Spec)
		}
		return strings.Join(specs, ",")
	}
	if got := specs("libs/greet/src", "greet.ts"); got != "./../package.json" {
		t.Errorf("imports of a source in an ES module package = %q", got)
	}
	if got := specs("libs/plain/src", "plain.ts"); got != "" {
		t.Errorf("imports of a source in a CommonJS package = %q", got)
	}
}

func TestGenerateAsksToMoveTheCompiledCopyOfAMisnamedTest(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/app.spec.ts", "export const x = 1;\n")
	fixture.Write(t, root, "pkg/demo/app.spec.js", "export const x = 1;\n")
	l := newLang()
	l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"app.spec.js", "app.spec.ts"},
	})
	fixture.WantErrors(t, l.Errors(), "git mv pkg/demo/app.spec.ts pkg/demo/app.test.ts", "git mv pkg/demo/app.spec.js pkg/demo/app.test.js")
}

func TestGenerateSpecTestsOnlyWhereTheProjectSaysSo(t *testing.T) {
	const manifest = "{\"devDependencies\": {\"vitest\": \"5.1.2\"}}\n"
	const solution = "{\"files\": [], \"references\": [{\"path\": \"./tsconfig.app.json\"}, {\"path\": \"./tsconfig.spec.json\"}]}\n"
	const globals = "{\"compilerOptions\": {\"types\": [\"vitest/globals\"]}, \"include\": [\"**/*.spec.ts\"]}\n"
	workspace := func(builder string) string {
		return "{\"projects\": {\"app\": {\"root\": \"\", \"architect\": {\"test\": {\"builder\": \"" + builder + "\"}}}}}\n"
	}
	cases := []struct {
		name             string
		files            map[string]string
		angular, globals bool
		tsconfig, want   string
	}{
		{name: "angular unit test builder", files: map[string]string{"angular.json": workspace("@angular/build:unit-test")}, angular: true},
		{name: "vitest globals in the spec tsconfig", files: map[string]string{"tsconfig.json": solution, "tsconfig.app.json": "{}\n", "tsconfig.spec.json": globals}, globals: true, tsconfig: "//:tsconfig_spec"},
		{name: "karma builder", files: map[string]string{"angular.json": workspace("@angular/build:karma")}, want: "git mv pkg/demo/app.spec.ts pkg/demo/app.test.ts"},
		{name: "plain project", want: "git mv pkg/demo/app.spec.ts pkg/demo/app.test.ts"},
	}
	for _, tc := range cases {
		files := map[string]string{"package.json": manifest, "tsconfig.json": "{}\n", "pkg/demo/app.spec.ts": "export const x = 1;\n"}
		maps.Copy(files, tc.files)
		args := fixture.Args(t, "pkg/demo", files, []string{"app.spec.ts"})
		l := newLang()
		result := l.GenerateRules(args)
		if tc.want != "" {
			fixture.WantErrors(t, l.Errors(), tc.want)
			continue
		}
		if len(l.Errors()) != 0 || len(result.Gen) != 1 {
			t.Errorf("%s: errors = %v, rules = %v", tc.name, l.Errors(), declNames(result))
			continue
		}
		r := result.Gen[0]
		if r.Kind() != testKind || (r.Attr("angular") != nil) != tc.angular || (r.Attr("globals") != nil) != tc.globals || r.AttrString("tsconfig") != tc.tsconfig && tc.tsconfig != "" {
			t.Errorf("%s: %s angular = %v, globals = %v, tsconfig = %q", tc.name, r.Kind(), r.Attr("angular") != nil, r.Attr("globals") != nil, r.AttrString("tsconfig"))
		}
	}
}

func TestGenerateDropsTheSpecConfigWithItsSource(t *testing.T) {
	args := fixture.Args(t, "pkg/demo", map[string]string{
		"package.json":         "{\"devDependencies\": {\"vitest\": \"5.1.2\"}}\n",
		"tsconfig.json":        "{}\n",
		"pkg/demo/app.test.ts": "export const x = 1;\n",
	}, []string{"app.test.ts"})
	file, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(`typescript_config(name = "tsconfig_spec", src = "tsconfig.spec.json", visibility = ["//visibility:public"])

typescript_test(name = "app_test", srcs = ["app.test.ts"], globals = True, runner = "vitest", tsconfig = ":tsconfig_spec")
`))
	if err != nil {
		t.Fatal(err)
	}
	args.File = file
	l := newLang()
	result := l.GenerateRules(args)
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %v", l.Errors())
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, typescriptKinds, nil)
	for _, r := range file.Rules {
		if r.Name() == "tsconfig_spec" || r.Attr("globals") != nil || r.AttrString("tsconfig") == ":tsconfig_spec" {
			t.Errorf("%s %s kept the gone spec config: globals = %v, tsconfig = %q", r.Kind(), r.Name(), r.Attr("globals") != nil, r.AttrString("tsconfig"))
		}
	}
}
