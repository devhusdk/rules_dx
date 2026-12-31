package d

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func generate(t *testing.T, lang language.Language, rel string, files map[string]string, build string) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, filepath.FromSlash(rel))
	regular := treetest.Write(t, dir, files)
	args := language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          dir,
		Rel:          rel,
		RegularFiles: regular,
	}
	if build != "" {
		f, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), rel, []byte(build))
		if err != nil {
			t.Fatal(err)
		}
		args.File = f
	}
	return lang.GenerateRules(args)
}

func failed(lang language.Language) bool { return common.MustAs[*dLang](lang).Failed() }

func errorsOf(lang language.Language) string {
	return strings.Join(common.MustAs[*dLang](lang).Errors(), "\n")
}

func TestGenerateSetsImportsRootAndSkipsStdlib(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, "src/app/cli", map[string]string{
		"cli.d": "module app.cli.cli;\nimport std.stdio;\nimport app.core.text;\n",
	}, "")
	if failed(lang) || len(result.Gen) != 1 {
		t.Fatalf("generated %d rules: %s", len(result.Gen), errorsOf(lang))
	}
	lib := result.Gen[0]
	if lib.Kind() != LibraryKind || lib.Name() != "cli" {
		t.Fatalf("library = %s(%s)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("imports"), ","); got != "../.." {
		t.Errorf("imports = %q, want ../..", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]).Names; strings.Join(got, ",") != "app.core.text" {
		t.Errorf("imports = %v", got)
	}
}

func TestGenerateOmitsImportsAtPackageRoot(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, "tools/x", map[string]string{"util.d": "import std.stdio;\n"}, "")
	if failed(lang) || len(result.Gen) != 1 {
		t.Fatalf("errors: %s", errorsOf(lang))
	}
	if result.Gen[0].Attr("imports") != nil {
		t.Errorf("imports = %v, want none", result.Gen[0].AttrStrings("imports"))
	}
}

func TestGenerateSkipsForeignDFiles(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, "native", map[string]string{
		"probes.d": "provider app {\n  probe start(int);\n};\n",
		"deps.d":   "build/foo.o: foo.c foo.h\n",
		"foo.c":    "int x;\n",
	}, "")
	if failed(lang) || len(result.Gen) != 0 {
		t.Fatalf("generated %d rules, errors: %s", len(result.Gen), errorsOf(lang))
	}
}

func TestGenerateFailsOnSyntaxError(t *testing.T) {
	lang := NewLanguage()
	generate(t, lang, "pkg", map[string]string{"a.d": "module a;\nstring x = \"open;\n"}, "")
	if !failed(lang) || !strings.Contains(errorsOf(lang), "a.d: syntax error at line 2") || !strings.Contains(errorsOf(lang), "# gazelle:exclude a.d") {
		t.Fatalf("errors = %q, want a syntax error with an exclude hint", errorsOf(lang))
	}
}

func TestGenerateFailsOnPathMismatch(t *testing.T) {
	lang := NewLanguage()
	generate(t, lang, "src/app", map[string]string{"a.d": "module other.a;\n"}, "")
	if !failed(lang) || !strings.Contains(errorsOf(lang), "module other.a in src/app/a.d does not match its path") {
		t.Fatalf("errors = %q", errorsOf(lang))
	}
}

func TestGenerateBinaryFromMain(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, "pkg", map[string]string{
		"util.d": "module util;\n",
		"run.d":  "module run;\nimport util;\nvoid main() {}\n",
	}, "")
	if failed(lang) || len(result.Gen) != 2 {
		t.Fatalf("gen = %v, errors: %s", result.Gen, errorsOf(lang))
	}
	lib, bin := result.Gen[0], result.Gen[1]
	if got := strings.Join(lib.AttrStrings("srcs"), ","); lib.Kind() != LibraryKind || got != "util.d" {
		t.Errorf("library = %s %q", lib.Kind(), got)
	}
	if bin.Kind() != BinaryKind || bin.Name() != "run" || strings.Join(bin.AttrStrings("deps"), ",") != ":pkg" {
		t.Errorf("binary = %s %s %v", bin.Kind(), bin.Name(), bin.AttrStrings("deps"))
	}
}

func TestGenerateBinaryWithAModuleNameUnlikeItsPath(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, "app", map[string]string{"main.d": "module greeter;\nvoid main() {}\n"}, "")
	if failed(lang) || len(result.Gen) != 1 {
		t.Fatalf("gen = %v, errors: %s", result.Gen, errorsOf(lang))
	}
	if bin := result.Gen[0]; bin.Kind() != BinaryKind || bin.Name() != "main" || bin.Attr("imports") != nil {
		t.Errorf("binary = %s %s imports %v", bin.Kind(), bin.Name(), bin.AttrStrings("imports"))
	}
}

func TestGenerateTestFromUnittest(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, "pkg", map[string]string{
		"a.d": "module a;\nimport b;\nimport c;\nunittest {}\n",
		"b.d": "module b;\n",
		"c.d": "module c;\n",
	}, "")
	if failed(lang) || len(result.Gen) != 2 {
		t.Fatalf("gen = %v, errors: %s", result.Gen, errorsOf(lang))
	}
	test := result.Gen[1]
	if test.Kind() != TestKind || test.Name() != "pkg_test" || strings.Join(test.AttrStrings("srcs"), ",") != "a.d,b.d,c.d" {
		t.Errorf("test = %s %s %v", test.Kind(), test.Name(), test.AttrStrings("srcs"))
	}
	if got := common.MustAs[common.ImportSet](result.Imports[1]).Names; len(got) != 0 {
		t.Errorf("test imports = %v, want none", got)
	}
}

func TestStringImports(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, "pkg", map[string]string{
		"a.d":      "enum t = import(\"data.txt\");\n",
		"data.txt": "x\n",
	}, "")
	if failed(lang) || len(result.Gen) != 1 {
		t.Fatalf("errors: %s", errorsOf(lang))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("string_srcs"), ","); got != "data.txt" {
		t.Errorf("string_srcs = %q", got)
	}
	for name, tc := range map[string]struct {
		src  string
		want string
	}{
		"outside": {"enum t = import(\"../x.txt\");\n", "outside this directory"},
		"missing": {"enum t = import(\"nope.txt\");\n", "missing from this directory"},
		"dynamic": {"enum t = import(name);\n", "not a string literal"},
		"binary":  {"enum t = import(\"nope.txt\");\nvoid main() {}\n", "missing from this directory"},
	} {
		fresh := NewLanguage()
		generate(t, fresh, "pkg", map[string]string{"a.d": tc.src}, "")
		if !failed(fresh) || !strings.Contains(errorsOf(fresh), tc.want) {
			t.Errorf("%s: errors = %q, want %q", name, errorsOf(fresh), tc.want)
		}
	}
}

func TestStringImportsFromListedTargets(t *testing.T) {
	const selected = `select({"//os:windows": ["//x:win.txt"], "//conditions:default": []})`
	for name, value := range map[string]string{
		"label":                       `["//x:banner.txt"]`,
		"label marked keep":           "[\n        \"//x:banner.txt\",  # keep\n    ]",
		"rule of another package":     `["//banner"]`,
		"rule here":                   `[":texts"]`,
		"bare name of a rule here":    `["texts"]`,
		"computed list":               selected,
		"label beside a computed one": `["//x:banner.txt"] + ` + selected,
		"rule beside a computed list": `["texts"] + ` + selected,
	} {
		t.Run(name, func(t *testing.T) {
			args := fixture.Args(t, "pkg", map[string]string{"pkg/main.d": "enum t = import(\"banner.txt\");\nvoid main() {}\n"}, []string{"main.d"})
			build := "filegroup(\n    name = \"texts\",\n    srcs = [\"//x:texts\"],\n)\n\nd_binary(\n    name = \"main\",\n    srcs = [\"main.d\"],\n    string_srcs = " + value + ",\n)\n"
			want, err := rule.LoadData("BUILD.bazel", "pkg", []byte(build))
			if err != nil {
				t.Fatal(err)
			}
			if got, want := string(fixture.Merge(t, NewLanguage, args, build).Format()), string(want.Format()); got != want {
				t.Errorf("merged\n%s\nwant\n%s", got, want)
			}
		})
	}
}

func TestImportsIndexExactModules(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "src", "app")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	for name, content := range map[string]string{"package.d": "module app;\n", "util.d": "module app.util;\n", "plain.d": "void f() {}\n"} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	f, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), "src/app", []byte("d_library(name = \"app\", srcs = [\"package.d\", \"util.d\", \"plain.d\"])\n"))
	if err != nil {
		t.Fatal(err)
	}
	specs := common.MustAs[*dLang](NewLanguage()).Imports(nil, f.Rules[0], f)
	var got []string
	for _, s := range specs {
		got = append(got, s.Imp)
	}
	if strings.Join(got, ",") != "app,app.util,plain" {
		t.Errorf("indexed %v, want app, app.util, plain", got)
	}
}

func TestImportsReuseModulesDeclaredDuringGenerationOnce(t *testing.T) {
	lang := NewLanguage()
	root := t.TempDir()
	dir := filepath.Join(root, "src", "app")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	file := filepath.Join(dir, "util.d")
	write := func(module string) {
		t.Helper()
		if err := os.WriteFile(file, []byte("module "+module+";\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	gen := func() {
		t.Helper()
		result := lang.GenerateRules(language.GenerateArgs{
			Config:       &config.Config{RepoRoot: root},
			Dir:          dir,
			Rel:          "src/app",
			RegularFiles: []string{"util.d"},
		})
		if failed(lang) || len(result.Gen) != 1 {
			t.Fatalf("generated %d rules: %s", len(result.Gen), errorsOf(lang))
		}
	}
	f, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), "src/app", []byte("d_library(name = \"app\", srcs = [\"util.d\"])\n"))
	if err != nil {
		t.Fatal(err)
	}
	indexed := func(want string) {
		t.Helper()
		specs := common.MustAs[*dLang](lang).Imports(nil, f.Rules[0], f)
		if len(specs) != 1 || specs[0].Imp != want {
			t.Errorf("indexed %v, want %s", specs, want)
		}
	}
	write("app.util")
	gen()
	write("app.changed")
	indexed("app.util")
	indexed("app.changed")
	write("app.util")
	gen()
	write("app.next")
	common.MustAs[*dLang](lang).Before(context.Background())
	indexed("app.next")
}

func dubGenerate(t *testing.T, dubJSON, rel string, files map[string]string) (language.Language, language.GenerateResult) {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, filepath.FromSlash(rel))
	treetest.Write(t, root, map[string]string{"dub.json": dubJSON})
	regular := treetest.Write(t, dir, files)
	c := config.New()
	c.RepoRoot = root
	lang := NewLanguage()
	lang.Configure(c, "", nil)
	return lang, lang.GenerateRules(language.GenerateArgs{
		Config:       c,
		Dir:          dir,
		Rel:          rel,
		RegularFiles: regular,
	})
}

func TestDubExecutableMainPackageIsBinary(t *testing.T) {
	lang, result := dubGenerate(t, `{"name": "app", "targetType": "executable"}`, "source", map[string]string{
		"app.d": "module app;\nvoid main() {}\n",
	})
	if failed(lang) || len(result.Gen) != 1 || result.Gen[0].Kind() != BinaryKind {
		t.Fatalf("gen = %v, errors: %s", result.Gen, errorsOf(lang))
	}
}

func TestDubLibraryMainIsBinary(t *testing.T) {
	lang, result := dubGenerate(t, `{"name": "app", "targetType": "library"}`, "source", map[string]string{
		"app.d": "module app;\nvoid main() {}\n",
	})
	if failed(lang) || len(result.Gen) != 1 || result.Gen[0].Kind() != BinaryKind {
		t.Fatalf("gen = %v, errors: %s", result.Gen, errorsOf(lang))
	}
}

func TestDubRootMismatchFails(t *testing.T) {
	lang, _ := dubGenerate(t, `{"name": "app", "importPaths": ["lib"]}`, "lib/app", map[string]string{
		"util.d": "module util;\n",
	})
	if !failed(lang) || !strings.Contains(errorsOf(lang), "the dub manifest puts the import root at lib") {
		t.Fatalf("errors: %s", errorsOf(lang))
	}
}

func TestAStringImportFromADubStringImportPathIsGenerated(t *testing.T) {
	for _, tc := range []struct {
		name, manifest, found, rel, srcs, imports string
	}{
		{"default views", `{"name": "app"}`, "views/index.html", "source", "//views:string_imports", "../views"},
		{"named folder", `{"name": "app", "stringImportPaths": ["templates"]}`, "templates/index.html", "source", "//templates:string_imports", "../templates"},
		{"inside the package", `{"name": "app", "stringImportPaths": ["source/templates"]}`, "source/templates/index.html", "source", "templates/index.html", "templates"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			treetest.Write(t, root, map[string]string{"dub.json": tc.manifest, tc.found: "x\n"})
			dir := filepath.Join(root, tc.rel)
			regular := treetest.Write(t, dir, map[string]string{"app.d": "module app;\nenum page = import(\"index.html\");\n"})
			c := config.New()
			c.RepoRoot = root
			lang := NewLanguage()
			lang.Configure(c, "", nil)
			result := lang.GenerateRules(language.GenerateArgs{Config: c, Dir: dir, Rel: tc.rel, RegularFiles: regular})
			if failed(lang) || len(result.Gen) == 0 {
				t.Fatalf("gen = %v, errors: %s", result.Gen, errorsOf(lang))
			}
			file := rule.EmptyFile("BUILD.bazel", tc.rel)
			result.Gen[0].Insert(file)
			written := string(file.Format())
			if !strings.Contains(written, `string_imports = ["`+tc.imports+`"]`) || !strings.Contains(written, `string_srcs = ["`+tc.srcs+`"]`) {
				t.Errorf("BUILD = %s", written)
			}
		})
	}
}

func TestADubStringImportPathOutsideTheSourcesGetsAFileGroup(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, root, map[string]string{"dub.json": `{"name": "app"}`})
	dir := filepath.Join(root, "views")
	regular := treetest.Write(t, dir, map[string]string{"index.html": "x\n"})
	c := config.New()
	c.RepoRoot = root
	lang := NewLanguage()
	lang.Configure(c, "", nil)
	result := lang.GenerateRules(language.GenerateArgs{Config: c, Dir: dir, Rel: "views", RegularFiles: regular})
	if failed(lang) || len(result.Gen) != 1 || result.Gen[0].Kind() != "filegroup" || result.Gen[0].Name() != "string_imports" {
		t.Fatalf("gen = %v, errors: %s", result.Gen, errorsOf(lang))
	}
}

func TestDubUnreadableManifest(t *testing.T) {
	for _, tc := range []struct {
		name    string
		files   map[string]string
		wantErr bool
	}{
		{"D sources need it", map[string]string{"util.d": "module app.util;\n"}, true},
		{"other files do not", map[string]string{"notes.txt": ""}, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang, result := dubGenerate(t, `{"name": "app",`, "source/app", tc.files)
			if len(result.Gen) != 0 || strings.Contains(errorsOf(lang), "dub.json") != tc.wantErr || failed(lang) != tc.wantErr {
				t.Fatalf("gen = %v, errors: %s", result.Gen, errorsOf(lang))
			}
		})
	}
}

func TestADubProjectMayHaveTrailingCommas(t *testing.T) {
	files := map[string]string{"app.d": "module app;\n\nvoid main() {}\n"}
	for content, wantErr := range map[string]bool{
		`{"name": "app", "dependencies": {"silly": "1.1.1",}}`:                                false,
		"{\"name\": \"app\", \"importPaths\": [\"source\",\n], \"description\": \",}\",\n}\n": false,
		"\ufeff{\"name\": \"app\",}":                                                          false,
		"{\"name\": \"app\", \"authors\": [\"Andr\xe9\",],}":                                  false,
		`{"name": "app",, "dependencies": {}}`:                                                true,
		`{"name": "app", "dependencies": {,}}`:                                                true,
	} {
		t.Run(content, func(t *testing.T) {
			lang, result := dubGenerate(t, content, "source", files)
			if failed(lang) != wantErr || (len(result.Gen) == 0) != wantErr {
				t.Fatalf("gen = %v, errors: %s, want an error: %v", result.Gen, errorsOf(lang), wantErr)
			}
		})
	}
}

func TestDirSourcesReadAndAnalyzeEachFileOnce(t *testing.T) {
	dir := t.TempDir()
	file := filepath.Join(dir, "a.d")
	if err := os.WriteFile(file, []byte("module a;\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	srcs := newDirSources(dir)
	first, err := srcs.read("a.d")
	if err != nil {
		t.Fatal(err)
	}
	if writeErr := os.WriteFile(file, []byte("module b;\n"), 0o644); writeErr != nil {
		t.Fatal(writeErr)
	}
	if again, readErr := srcs.read("a.d"); readErr != nil || string(again) != string(first) {
		t.Errorf("second read = %q, %v; want the first read %q", again, readErr, first)
	}
	srcs.analyses[string(first)] = analysis{info: Info{Module: "seen"}}
	if info, analyzeErr := srcs.analyze([]byte("module a;\n")); analyzeErr != nil || info.Module != "seen" {
		t.Errorf("analyze = %+v, %v; want the analysis already stored for that content", info, analyzeErr)
	}
	if _, readErr := srcs.read("missing.d"); readErr == nil {
		t.Error("read of a missing file succeeded")
	}
}

func TestImportsReportUnreadableSource(t *testing.T) {
	fixture.CheckUnreadableSource(t, NewLanguage, LibraryKind, "srcs", "util.d")
}
