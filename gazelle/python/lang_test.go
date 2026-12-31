package python

import (
	"log"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/merger"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"
)

func importNames(t *testing.T, raw any) []string {
	t.Helper()
	refs, ok := common.UnwrapRefImportSet(raw)
	if !ok {
		names, namesOK := common.UnwrapImportSet(raw)
		if !namesOK {
			t.Fatalf("import set = %#v, want common.RefImportSet", raw)
		}
		return names
	}
	var names []string
	for _, ref := range refs {
		names = append(names, ref.Spec)
	}
	return names
}

func TestGenerateSourceOnlyPackage(t *testing.T) {
	regular := []string{"demo.py", "demo.pyi", "helper.py", "test_helper.py", "test_helper.pyi", "orphan.pyi"}
	result := fixture.GenerateAt(t, NewLanguage(), "pkg/tests", map[string]string{
		"pkg/tests/demo.py":         "import helper\nfrom helper import suffix\nimport os\n",
		"pkg/tests/demo.pyi":        "def greet(name: str) -> str: ...\n",
		"pkg/tests/helper.py":       "def suffix(tag):\n    return tag\n",
		"pkg/tests/test_helper.py":  "import helper\n",
		"pkg/tests/test_helper.pyi": "import stub_only_dep\ndef test_suffix() -> None: ...\n",
		"pkg/tests/orphan.pyi":      "def unused() -> None: ...\n",
	}, regular)
	if len(result.Gen) != 3 || len(result.Imports) != 3 {
		t.Fatalf("generated %d rules and %d import sets, want 3 each", len(result.Gen), len(result.Imports))
	}
	lib := result.Gen[0]
	if lib.Kind() != libraryKind || lib.Name() != "demo" {
		t.Fatalf("library = %s(%s)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "demo.py,demo.pyi" {
		t.Errorf("library srcs = %q", got)
	}
	if got := strings.Join(lib.AttrStrings("imports"), ","); got != "." {
		t.Errorf("library imports = %q", got)
	}
	helper := result.Gen[1]
	if helper.Kind() != libraryKind || helper.Name() != "helper" {
		t.Fatalf("helper = %s(%s)", helper.Kind(), helper.Name())
	}
	if got := strings.Join(helper.AttrStrings("srcs"), ","); got != "helper.py" {
		t.Errorf("helper srcs = %q", got)
	}
	test := result.Gen[2]
	if test.Kind() != testKind || test.Name() != "test_helper" {
		t.Fatalf("test = %s(%s)", test.Kind(), test.Name())
	}
	if got := strings.Join(test.AttrStrings("srcs"), ","); got != "test_helper.py,test_helper.pyi" {
		t.Errorf("test srcs = %q", got)
	}
	testImports := importNames(t, result.Imports[2])
	if strings.Join(testImports, ",") != "coverage,helper,pytest" {
		t.Errorf("test imports = %+v, want [coverage helper pytest] (stub_only_dep ignored)", testImports)
	}
	libImports := importNames(t, result.Imports[0])
	if strings.Join(libImports, ",") != "helper,helper.suffix" {
		t.Errorf("library imports = %+v", libImports)
	}
	helperImports := importNames(t, result.Imports[1])
	if len(helperImports) != 0 {
		t.Errorf("helper imports = %+v, want empty", helperImports)
	}
}

func TestGenerateFailures(t *testing.T) {
	cases := []struct {
		name    string
		files   map[string]string
		regular []string
		want    string
		builds  bool
	}{
		{"readError", map[string]string{}, []string{"missing.py"}, "read missing.py", false},
		{"syntaxError", map[string]string{"pkg/tests/merge.py": "<<<<<<< ours\nimport os\n=======\nimport sys\n>>>>>>> theirs\n"}, []string{"merge.py"}, "merge.py does not parse", false},
		{"emptyName", map[string]string{"pkg/tests/---.py": "x = 1\n"}, []string{"---.py"}, "empty target name", false},
		{"collision", map[string]string{
			"pkg/tests/a-b.py": "x = 1\n",
			"pkg/tests/a_b.py": "y = 2\n",
		}, []string{"a-b.py", "a_b.py"}, "claimed by a-b.py, a_b.py", false},
		{"testFileName", map[string]string{
			"pkg/tests/core_test.py": "def test_a():\n    pass\n",
		}, []string{"core_test.py"}, "git mv pkg/tests/core_test.py pkg/tests/test_core.py", true},
	}
	for _, tc := range cases {
		root := t.TempDir()
		for name, content := range tc.files {
			fixture.Write(t, root, name, content)
		}
		l := newLang()
		result := l.GenerateRules(language.GenerateArgs{
			Config:       &config.Config{RepoRoot: root, ValidBuildFileNames: []string{"BUILD.bazel"}},
			Dir:          filepath.Join(root, "pkg", "tests"),
			Rel:          "pkg/tests",
			RegularFiles: tc.regular,
		})
		if len(result.Gen) != 0 && !tc.builds {
			t.Errorf("%s: generated %d rules, want none", tc.name, len(result.Gen))
		}
		if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], tc.want) {
			t.Errorf("%s: errors = %v, want %q", tc.name, l.Errors(), tc.want)
		}
	}
}

func TestGenerateFixturePathMarksTestonly(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"pkg/fixtures/tests/demo.py":   "import helper\n",
		"pkg/fixtures/tests/helper.py": "def suffix(tag):\n    return tag\n",
	} {
		fixture.Write(t, root, name, content)
	}
	c := &config.Config{RepoRoot: root}
	common.SetFixtureTestonly(c, true)
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       c,
		Dir:          filepath.Join(root, "pkg", "fixtures", "tests"),
		Rel:          "pkg/fixtures/tests",
		RegularFiles: []string{"demo.py", "helper.py"},
	})
	if len(result.Gen) == 0 {
		t.Fatal("fixture package generated no rules")
	}
	file := rule.EmptyFile("BUILD.bazel", "pkg/fixtures/tests")
	for _, r := range result.Gen {
		r.Insert(file)
	}
	out := string(file.Format())
	if got := strings.Count(out, "testonly = True"); got != len(result.Gen) {
		t.Errorf("testonly marks = %d, want one per generated rule in:\n%s", got, out)
	}
}

func TestGenerateFixturePathSkipsTestonlyOnTests(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/fixtures/tests/test_demo.py", "def test_x():\n    pass\n")
	fixture.Write(t, root, "pkg/fixtures/tests/helper.py", "x = 1\n")
	c := &config.Config{RepoRoot: root}
	common.SetFixtureTestonly(c, true)
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       c,
		Dir:          filepath.Join(root, "pkg", "fixtures", "tests"),
		Rel:          "pkg/fixtures/tests",
		RegularFiles: []string{"test_demo.py", "helper.py"},
	})
	kinds := map[string]bool{}
	for _, r := range result.Gen {
		kinds[r.Kind()] = true
		if marked := r.AttrBool("testonly"); marked == (r.Kind() == testKind) {
			t.Errorf("%s %s: testonly = %v", r.Kind(), r.Name(), marked)
		}
	}
	if !kinds[testKind] || !kinds[libraryKind] {
		t.Fatalf("generated kinds %v, want a test and a library", kinds)
	}
}

func TestMergeStale(t *testing.T) {
	if got := mergeStale(language.GenerateArgs{}, language.GenerateResult{}, nil); len(got.Empty) != 0 {
		t.Errorf("nil file stale = %v", got.Empty)
	}
	oldLib := rule.NewRule(libraryKind, "old")
	oldLib.SetAttr("srcs", []string{"old.py"})
	f := rule.EmptyFile("BUILD.bazel", "pkg")
	oldLib.Insert(f)
	rule.NewRule("filegroup", "keep").Insert(f)
	f.Sync()
	kept := rule.NewRule(libraryKind, "demo")
	result := mergeStale(language.GenerateArgs{Dir: t.TempDir(), Rel: "pkg", File: f}, language.GenerateResult{Gen: []*rule.Rule{kept}}, nil)
	if len(result.Empty) != 1 || result.Empty[0].Name() != "old" {
		t.Fatalf("stale = %v", result.Empty)
	}
}

func TestImportsIndexesLibraries(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(libraryKind, "demo")
	lib.SetAttr("srcs", []string{"demo.py", "demo.pyi", "notes.txt"})
	imports := lang.Imports(&config.Config{}, lib, nil)
	if len(imports) != 1 || imports[0].Lang != languageName || imports[0].Imp != "demo" {
		t.Errorf("imports = %+v", imports)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(testKind, "test_demo"), nil); got != nil {
		t.Errorf("test imports = %+v, want nil", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(libraryKind, "empty"), nil); got != nil {
		t.Errorf("srcless imports = %+v, want nil", got)
	}
}

func resolverIndex(lang resolve.Resolver, entries ...struct {
	pkg  string
	name string
},
) *resolve.RuleIndex {
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		if _, ok := pythonKinds[r.Kind()]; ok {
			return lang
		}
		return nil
	})
	for _, entry := range entries {
		r := rule.NewRule(libraryKind, entry.name)
		r.SetAttr("srcs", []string{entry.name + ".py"})
		r.SetAttr("imports", []string{"."})
		index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(entry.pkg, "BUILD.bazel"), entry.pkg))
	}
	index.Finish()
	return index
}

func TestResolveBranches(t *testing.T) {
	l := newLang()
	index := resolverIndex(l,
		struct{ pkg, name string }{"lib/b", "b"},
		struct{ pkg, name string }{"lib/a", "a"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	r := rule.NewRule(libraryKind, "app")
	l.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"b", "a"}), label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib/a,//lib/b" {
		t.Errorf("resolved deps = %q", got)
	}

	self := rule.NewRule(libraryKind, "a")
	l.Resolve(cfg, index, nil, self, common.WrapImportSet([]string{"a"}), label.New("", "lib/a", "a"))
	if self.Attr("deps") != nil {
		t.Errorf("self dependency was emitted: %v", self.AttrStrings("deps"))
	}

	std := rule.NewRule(libraryKind, "uses_std")
	l.Resolve(cfg, index, nil, std, common.WrapImportSet([]string{"os"}), label.New("", "app", "uses_std"))
	if std.Attr("deps") != nil || len(l.Errors()) != 0 {
		t.Errorf("stdlib resolution = %v, errors = %v", std.AttrStrings("deps"), l.Errors())
	}

	hand := rule.NewRule(libraryKind, "hand")
	hand.SetAttr("deps", []string{":kept"})
	l.Resolve(cfg, index, nil, hand, common.WrapImportSet([]string{"a"}), label.New("", "app", "hand"))
	if got := strings.Join(hand.AttrStrings("deps"), ","); got != "//lib/a,:kept" {
		t.Errorf("merged deps = %q", got)
	}

	l.Resolve(cfg, index, nil, rule.NewRule(libraryKind, "unknown"), common.WrapImportSet([]string{"unknown"}), label.New("", "app", "unknown"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "unresolved import") || !strings.Contains(l.Errors()[0], `or add "# gazelle:dx_ignore_import python unknown" to app/BUILD.bazel`) {
		t.Errorf("unresolved errors = %v", l.Errors())
	}
	l.Resolve(cfg, index, nil, r, nil, label.New("", "app", "app"))
}

func TestResolveAmbiguous(t *testing.T) {
	l := newLang()
	cfg := fixture.ResolverConfig(t, nil)
	index := resolverIndex(l,
		struct{ pkg, name string }{"one", "same"},
		struct{ pkg, name string }{"two", "same"},
	)
	l.Resolve(cfg, index, nil, rule.NewRule(libraryKind, "app"), common.WrapImportSet([]string{"same"}), label.New("", "app", "app"))
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "ambiguous") || !strings.Contains(l.Errors()[0], "//one:same") || !strings.Contains(l.Errors()[0], "//two:same") {
		t.Errorf("ambiguity = %v", l.Errors())
	}
}

func TestResolveAmbiguousPrefersTheOwnFolder(t *testing.T) {
	type target = struct{ pkg, name string }
	for _, tc := range []struct {
		name, want string
		own        []target
	}{
		{name: "one in the folder", own: []target{{"app", "same"}}, want: ":same"},
		{name: "two in the folder", own: []target{{"app", "same"}, {"app", "twin"}}},
		{name: "one below the folder", own: []target{{"app/sub", "same"}}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			l := newLang()
			cfg := fixture.ResolverConfig(t, nil)
			index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
			for _, provider := range append([]target{{"one", "same"}, {"two", "same"}}, tc.own...) {
				r := rule.NewRule(libraryKind, provider.name)
				r.SetAttr("srcs", []string{"same.py"})
				r.SetAttr("imports", []string{"."})
				index.AddRule(cfg, r, rule.EmptyFile("BUILD.bazel", provider.pkg))
			}
			index.Finish()
			app := rule.NewRule(libraryKind, "app")
			l.Resolve(cfg, index, nil, app, common.WrapImportSet([]string{"same"}), label.New("", "app", "app"))
			if got := strings.Join(app.AttrStrings("deps"), ","); got != tc.want {
				t.Errorf("deps = %q, want %q", got, tc.want)
			}
			if failed := len(l.Errors()) > 0; failed != (tc.want == "") {
				t.Errorf("errors = %v", l.Errors())
			}
		})
	}
}

func TestResolveAmbiguousIncludingSelfPasses(t *testing.T) {
	l := newLang()
	cfg := fixture.ResolverConfig(t, nil)
	index := resolverIndex(l,
		struct{ pkg, name string }{"one", "same"},
		struct{ pkg, name string }{"two", "same"},
	)
	self := rule.NewRule(libraryKind, "same")
	l.Resolve(cfg, index, nil, self, common.WrapImportSet([]string{"same"}), label.New("", "one", "same"))
	if len(l.Errors()) != 0 || self.Attr("deps") != nil {
		t.Errorf("ambiguous self match: errors = %v, deps = %v", l.Errors(), self.AttrStrings("deps"))
	}
}

func TestResolveOptionalImport(t *testing.T) {
	l := newLang()
	cfg := fixture.ResolverConfig(t, nil)
	imps := ParseModule([]byte("try:\n    import fast\nexcept ImportError:\n    fast = None\nimport missing\n")).Imports
	refs, err := importRefs(imps, "app")
	if err != nil {
		t.Fatal(err)
	}
	r := rule.NewRule(libraryKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, common.WrapRefImportSet(mergeRefs(refs)), label.New("", "app", "app"))
	if errs := l.Errors(); len(errs) != 1 || !strings.Contains(errs[0], `"missing"`) || strings.Contains(errs[0], "fast") {
		t.Errorf("errors = %v", errs)
	}
}

func TestResolveModuleOfALaterStdLib(t *testing.T) {
	l := newLang()
	cfg := fixture.ResolverConfig(t, nil)
	imps := ParseModule([]byte("import sys\nif sys.version_info >= (3, 14):\n    import annotationlib\n    from compression import zstd\n")).Imports
	refs, err := importRefs(imps, "app")
	if err != nil {
		t.Fatal(err)
	}
	ix := resolverIndex(l, struct {
		pkg  string
		name string
	}{"", "compression"})
	r := rule.NewRule(libraryKind, "app")
	l.Resolve(cfg, ix, nil, r, common.WrapRefImportSet(mergeRefs(refs)), label.New("", "app", "app"))
	if errs, deps := l.Errors(), r.AttrStrings("deps"); len(errs) != 0 || !slices.Equal(deps, []string{"//:compression"}) {
		t.Errorf("errors = %v, deps = %v", errs, deps)
	}
}

func TestUnresolvedImportNamesItsModules(t *testing.T) {
	l := newLang()
	cfg := fixture.ResolverConfig(t, nil)
	refs, err := importRefs(ParseModule([]byte("import plain\nimport google.auth\nfrom google.cloud import storage, log\n")).Imports, "app")
	if err != nil {
		t.Fatal(err)
	}
	common.Errors.Reset()
	l.Resolve(cfg, resolverIndex(l), nil, rule.NewRule(libraryKind, "app"), common.WrapRefImportSet(mergeRefs(refs)), label.New("", "app", "app"))
	l.AfterResolvingDeps(t.Context())
	got := map[string]string{}
	for _, failure := range common.Errors.Take() {
		got[failure.Import] = strings.Join(failure.Modules, " ")
	}
	want := map[string]string{"plain": "", "google": "google.auth google.cloud.log google.cloud.storage"}
	if !maps.Equal(got, want) {
		t.Errorf("modules = %v, want %v", got, want)
	}
}

func TestGenerateEntryThinBinary(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "pkg/tests", map[string]string{
		"pkg/tests/main.py":        "import helper\n\nhelper.suffix(\"demo\")\n",
		"pkg/tests/helper.py":      "def suffix(tag):\n    return tag\n",
		"pkg/tests/test_helper.py": "import helper\n",
	}, []string{"main.py", "helper.py", "test_helper.py"})
	if len(result.Gen) != 4 || len(result.Imports) != 4 {
		t.Fatalf("generated %d rules and %d import sets, want 4 each", len(result.Gen), len(result.Imports))
	}
	byRule := make(map[string]int, len(result.Gen))
	for i, r := range result.Gen {
		byRule[r.Kind()+"\x00"+r.Name()] = i
	}
	libIdx, ok := byRule[libraryKind+"\x00main"]
	if !ok {
		t.Fatalf("missing python_library(main) in %v", result.Gen)
	}
	binIdx, ok := byRule[binaryKind+"\x00main_bin"]
	if !ok {
		t.Fatalf("missing python_binary(main_bin) in %v", result.Gen)
	}
	lib := result.Gen[libIdx]
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "main.py" {
		t.Errorf("library srcs = %q, want main.py", got)
	}
	bin := result.Gen[binIdx]
	if got := bin.AttrString("main"); got != "main.py" {
		t.Errorf("binary main = %q, want main.py", got)
	}
	if got := strings.Join(bin.AttrStrings("deps"), ","); got != ":main" {
		t.Errorf("binary deps = %q, want :main", got)
	}
	if got := strings.Join(bin.AttrStrings("imports"), ","); got != "." {
		t.Errorf("binary imports = %q, want .", got)
	}
	if bin.Attr("srcs") != nil {
		t.Errorf("thin binary must own no srcs, got %v", bin.AttrStrings("srcs"))
	}
	if raw := importNames(t, result.Imports[libIdx]); strings.Join(raw, ",") != "helper" {
		t.Errorf("library imports = %+v, want [helper]", raw)
	}
	if raw := importNames(t, result.Imports[binIdx]); len(raw) != 0 {
		t.Errorf("binary imports = %+v, want empty", raw)
	}
	if _, found := byRule[libraryKind+"\x00helper"]; !found {
		t.Errorf("missing python_library(helper)")
	}
	if _, found := byRule[testKind+"\x00test_helper"]; !found {
		t.Errorf("missing python_test(test_helper)")
	}
}

func TestGenerateEntryCollision(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"pkg/tests/main.py":     "x = 1\n",
		"pkg/tests/main_bin.py": "y = 2\n",
	} {
		fixture.Write(t, root, name, content)
	}
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "tests"),
		Rel:          "pkg/tests",
		RegularFiles: []string{"main.py", "main_bin.py"},
	})
	var got []string
	for _, r := range result.Gen {
		got = append(got, r.Kind()+" "+r.Name())
	}
	if want := []string{libraryKind + " main", libraryKind + " main_bin"}; !slices.Equal(got, want) || len(l.Errors()) != 0 {
		t.Errorf("generated %q (errors %v), want %q", got, l.Errors(), want)
	}
}

func TestGenerateEntryHandwrittenMismatch(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/tests/main.py", "x = 1\n")
	f := rule.EmptyFile("BUILD.bazel", "pkg/tests")
	f.Rules = append(f.Rules, rule.NewRule("filegroup", "main_bin"))
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "tests"),
		Rel:          "pkg/tests",
		RegularFiles: []string{"main.py"},
		File:         f,
	})
	var got []string
	for _, r := range result.Gen {
		got = append(got, r.Kind()+" "+r.Name())
	}
	if want := []string{libraryKind + " main"}; !slices.Equal(got, want) || len(l.Errors()) != 0 {
		t.Errorf("generated %q (errors %v), want %q", got, l.Errors(), want)
	}
}

func TestResolvePreservesBinaryDeps(t *testing.T) {
	l := newLang()
	cfg := fixture.ResolverConfig(t, nil)
	bin := rule.NewRule(binaryKind, "main_bin")
	bin.SetAttr("main", "main.py")
	bin.SetAttr("deps", []string{":main"})
	l.Resolve(cfg, resolverIndex(l), nil, bin, common.WrapImportSet(nil), label.New("", "app", "main_bin"))
	if got := strings.Join(bin.AttrStrings("deps"), ","); got != ":main" {
		t.Errorf("binary deps = %q, want preserved :main", got)
	}
	if len(l.Errors()) != 0 {
		t.Errorf("binary resolve errors = %v", l.Errors())
	}
}

func regenerate(t *testing.T, files map[string]string, build string) *rule.File {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "tests")
	regular := treetest.Write(t, dir, files)
	file, err := rule.LoadData("BUILD.bazel", "pkg/tests", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          dir,
		Rel:          "pkg/tests",
		RegularFiles: regular,
		File:         file,
	})
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %v", l.Errors())
	}
	if len(result.Gen) != len(result.Imports) {
		t.Fatalf("generated %d rules and %d import sets", len(result.Gen), len(result.Imports))
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, pythonKinds, nil)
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

func TestMergeStaleCleansBinary(t *testing.T) {
	sources := map[string]string{"greet.py": "x = 1\n", "main.py": "import greet\n"}
	readme := regenerate(t, sources, `python_binary(
    name = "hello",
    srcs = ["main.py"],
    imports = ["."],
    aspect_hints = [":hint"],
    deps = [":greet"],
)
`)
	bins := binaries(readme)
	hello := bins["hello"]
	if hello == nil || len(bins) != 1 {
		t.Fatalf("binaries = %v, want only hello", bins)
	}
	for attr, want := range map[string]string{"deps": ":greet", "imports": ".", "aspect_hints": ":hint"} {
		if got := strings.Join(hello.AttrStrings(attr), ","); got != want {
			t.Errorf("hello %s = %q, want %q", attr, got, want)
		}
	}

	named := binaries(regenerate(t, sources, `python_binary(name = "hello", main = "main.py", deps = [":greet"])
`))
	if named["hello"] == nil || len(named) != 1 {
		t.Fatalf("binaries = %v, want only hello", named)
	}
	if got := strings.Join(named["hello"].AttrStrings("deps"), ","); got != ":greet" {
		t.Errorf("hello deps = %q, want :greet", got)
	}

	kept := binaries(regenerate(t, sources, `python_binary(name = "main_bin", main = "main.py", deps = [":main"])
`))
	if kept["main_bin"] == nil || len(kept) != 1 {
		t.Fatalf("binaries = %v, want only main_bin", kept)
	}
	if got := strings.Join(kept["main_bin"].AttrStrings("deps"), ","); got != ":main" {
		t.Errorf("main_bin deps = %q, want :main", got)
	}

	stale := binaries(regenerate(t, map[string]string{"greet.py": "x = 1\n"}, `python_binary(name = "main_bin", main = "main.py", deps = [":main"])
`))
	if len(stale) != 0 {
		t.Errorf("binaries = %v, want stale main_bin removed", stale)
	}
}

func generatePlain(t *testing.T, file *rule.File, other []*rule.Rule, regular []string) (*pythonLang, language.GenerateResult) {
	t.Helper()
	root := t.TempDir()
	for _, name := range regular {
		fixture.Write(t, root, "pkg/tests/"+name, "x = 1\n")
	}
	l := newLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "tests"),
		Rel:          "pkg/tests",
		RegularFiles: regular,
		File:         file,
		OtherGen:     other,
	})
	return l, result
}

func TestGeneratePreservesHandwrittenPlainTest(t *testing.T) {
	file := rule.EmptyFile("BUILD.bazel", "pkg/tests")
	plain := rule.NewRule(testKind, "test_smoke")
	plain.SetAttr("runner", "plain")
	plain.SetAttr("main", "test_smoke.py")
	file.Rules = append(file.Rules, plain)
	l, result := generatePlain(t, file, nil, []string{"test_smoke.py", "test_other.py"})
	if len(l.Errors()) != 0 {
		t.Fatalf("errors = %v, want none", l.Errors())
	}
	if len(result.Gen) != 1 || result.Gen[0].Kind() != testKind || result.Gen[0].Name() != "test_other" {
		t.Fatalf("generated = %v, want only python_test(test_other)", result.Gen)
	}
	if len(result.Gen) != len(result.Imports) {
		t.Fatalf("generated %d rules and %d import sets, want aligned", len(result.Gen), len(result.Imports))
	}
	if len(result.Empty) != 0 {
		t.Fatalf("empty = %v, want none", result.Empty)
	}
	l2, again := generatePlain(t, file, nil, []string{"test_smoke.py", "test_other.py"})
	if len(l2.Errors()) != 0 || len(again.Gen) != 1 || len(again.Empty) != 0 {
		t.Fatalf("repeat generation changed: errors=%v gen=%d empty=%d", l2.Errors(), len(again.Gen), len(again.Empty))
	}
	if plain.AttrString("main") != "test_smoke.py" || plain.AttrString("runner") != "plain" {
		t.Fatalf("handwritten rule modified: %s main=%q", plain.Kind(), plain.AttrString("main"))
	}
}

func TestGeneratePlainTestInOtherGen(t *testing.T) {
	plain := rule.NewRule(testKind, "test_smoke")
	plain.SetAttr("runner", "plain")
	other := []*rule.Rule{plain}
	l, result := generatePlain(t, nil, other, []string{"test_smoke.py"})
	if len(l.Errors()) != 0 || len(result.Gen) != 0 {
		t.Fatalf("errors=%v gen=%d, want none", l.Errors(), len(result.Gen))
	}
}

func TestGeneratePlainTestNameCollisionsStillFail(t *testing.T) {
	file := rule.EmptyFile("BUILD.bazel", "pkg/tests")
	plain := rule.NewRule(testKind, "smoke")
	plain.SetAttr("runner", "plain")
	plain.Insert(file)
	file.Sync()
	l, _ := generatePlain(t, file, nil, []string{"smoke.py"})
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "smoke") {
		t.Fatalf("library over python_test: errors = %v, want collision", l.Errors())
	}
	file = rule.EmptyFile("BUILD.bazel", "pkg/tests")
	rule.NewRule("filegroup", "test_smoke").Insert(file)
	file.Sync()
	l, _ = generatePlain(t, file, nil, []string{"test_smoke.py"})
	if len(l.Errors()) != 1 || !strings.Contains(l.Errors()[0], "test_smoke") {
		t.Fatalf("test over filegroup: errors = %v, want collision", l.Errors())
	}
}

func TestGenerateKeepsPlainTestWithoutSource(t *testing.T) {
	file := rule.EmptyFile("BUILD.bazel", "pkg/tests")
	plain := rule.NewRule(testKind, "test_gone")
	plain.SetAttr("runner", "plain")
	file.Rules = append(file.Rules, plain)
	_, result := generatePlain(t, file, nil, []string{"test_other.py"})
	if len(result.Empty) != 0 {
		t.Fatalf("empty = %v, want none", result.Empty)
	}
}

func TestGenerateNamesALibraryApartFromAnotherLanguagesTarget(t *testing.T) {
	for _, tc := range []struct {
		other string
		want  string
	}{
		{other: "add_person", want: "add_person_python"},
		{other: "list_people", want: "add_person"},
	} {
		root := t.TempDir()
		fixture.Write(t, root, "pkg/add_person.py", "x = 1\n")
		result := newLang().GenerateRules(language.GenerateArgs{
			Config:       &config.Config{RepoRoot: root},
			Dir:          filepath.Join(root, "pkg"),
			Rel:          "pkg",
			RegularFiles: []string{"add_person.py"},
			OtherGen:     []*rule.Rule{rule.NewRule("cc_binary", tc.other)},
		})
		if len(result.Gen) != 1 || result.Gen[0].Name() != tc.want {
			t.Errorf("beside cc_binary %s generated %d rules, want one named %s", tc.other, len(result.Gen), tc.want)
		}
	}
}

func TestGeneratePackageLibrary(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "pkg/tests", map[string]string{
		"pkg/__init__.py":        "",
		"pkg/tests/__init__.py":  "from .core import run\n",
		"pkg/tests/core.py":      "from . import util\nfrom ..other import thing\nimport os\n",
		"pkg/tests/util.py":      "",
		"pkg/tests/test_core.py": "import pkg.tests.core\n",
	}, []string{"__init__.py", "core.py", "util.py", "test_core.py"})
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want 2", len(result.Gen))
	}
	lib := result.Gen[0]
	if lib.Name() != "tests" || strings.Join(lib.AttrStrings("srcs"), ",") != "__init__.py,core.py,util.py" {
		t.Errorf("library = %s srcs %v", lib.Name(), lib.AttrStrings("srcs"))
	}
	if got := strings.Join(lib.AttrStrings("imports"), ","); got != "../.." {
		t.Errorf("imports = %q, want ../..", got)
	}
	want := "pkg.other.thing,pkg.tests.core.run,pkg.tests.util"
	if got := strings.Join(importNames(t, result.Imports[0]), ","); got != want {
		t.Errorf("library refs = %q, want %q", got, want)
	}
	if got := strings.Join(importNames(t, result.Imports[1]), ","); got != "coverage,pkg,pkg.tests,pkg.tests.core,pytest" {
		t.Errorf("test refs = %q", got)
	}
}

func TestGenerateRelativeImportOutsidePackageFails(t *testing.T) {
	lang := newLang()
	root := t.TempDir()
	fixture.Write(t, root, "pkg/tests/a.py", "from . import b\n")
	lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "tests"),
		Rel:          "pkg/tests",
		RegularFiles: []string{"a.py"},
	})
	if len(lang.Errors()) != 1 || !strings.Contains(lang.Errors()[0], "beyond the top-level package; add pkg/tests/__init__.py") {
		t.Errorf("errors = %v", lang.Errors())
	}
}

func TestGenerateRelativeImportOfATestHelperKeepsTheImportRoot(t *testing.T) {
	const build = `load("@rules_dx//python:defs.bzl", "python_library", "python_test")

python_library(
    name = "a",
    srcs = ["a.py"],
    imports = ["."],
    visibility = ["//visibility:public"],
    deps = [":b"],
)

python_library(
    name = "b",
    srcs = ["b.py"],
    imports = ["."],
    visibility = ["//visibility:public"],
)

python_test(
    name = "test_check",
    srcs = [
        "helper.py",
        "test_check.py",
    ],
    imports = ["."],
    runner = "plain",
)
`
	fixture.RerunAt(t, NewLanguage, "pkg/tests", build, fixture.Step{
		Write:    map[string]string{"../__init__.py": "", "a.py": "import b\n", "b.py": "B = 1\n", "test_check.py": "import unittest\n\nif __name__ == \"__main__\":\n    unittest.main()\n", "helper.py": "from ..x import y\n"},
		Resolved: build,
	})
}

func TestImportsIndexesDottedModules(t *testing.T) {
	for name, tc := range map[string]struct {
		files   map[string]string
		imports []string
		want    string
	}{
		"package":           {map[string]string{"src/click/__init__.py": ""}, []string{".."}, "click,path:src.click,click.core,path:src.click.core,click.conftest,path:src.click.conftest"},
		"plain directory":   {nil, []string{"."}, "core,path:src.click.core,//src/click:conftest"},
		"no import root":    {nil, nil, "src.click,src.click.core,//src/click:conftest,src.click.conftest"},
		"package on a path": {map[string]string{"src/click/__init__.py": ""}, []string{"."}, "core,path:src.click.core"},
	} {
		t.Run(name, func(t *testing.T) {
			root := t.TempDir()
			fixture.WriteAll(t, root, tc.files)
			lib := rule.NewRule(libraryKind, "click")
			lib.SetAttr("srcs", []string{"__init__.py", "core.py", "conftest.py", "tests/test_x.py"})
			if tc.imports != nil {
				lib.SetAttr("imports", tc.imports)
			}
			var got []string
			for _, spec := range newLang().Imports(&config.Config{RepoRoot: root}, lib, rule.EmptyFile("src/click/BUILD.bazel", "src/click")) {
				got = append(got, spec.Imp)
			}
			if strings.Join(got, ",") != tc.want {
				t.Errorf("imports = %v, want %s", got, tc.want)
			}
		})
	}
}

func TestResolveConftest(t *testing.T) {
	const token, use = "def token():\n    return 1\n", "from conftest import token\n"
	for name, tc := range map[string]struct {
		files     map[string]string
		pkg, name string
		want      string
	}{
		"nested conftest":              {map[string]string{"tests/conftest.py": token, "tests/unit/conftest.py": use}, "tests/unit", "conftest", ""},
		"conftest of a nested package": {map[string]string{"tests/conftest.py": token, "tests/unit/__init__.py": "", "tests/unit/conftest.py": use}, "tests/unit", "conftest", "//tests:conftest"},
		"beside a package's conftest":  {map[string]string{"tests/__init__.py": "", "tests/conftest.py": token, "tests/use.py": use}, "tests", "tests", ""},
		"above a package's conftest":   {map[string]string{"conftest.py": token, "tests/__init__.py": "", "tests/conftest.py": token, "tests/use.py": use}, "tests", "tests", "//:conftest"},
		"dotted":                       {map[string]string{"tests/__init__.py": "", "tests/conftest.py": token, "tests/use.py": "from tests.conftest import token\n"}, "tests", "tests", ":conftest"},
		"relative":                     {map[string]string{"tests/__init__.py": "", "tests/conftest.py": token, "tests/use.py": "from .conftest import token\n"}, "tests", "tests", ":conftest"},
	} {
		t.Run(name, func(t *testing.T) {
			l, importer := resolveGenerated(t, tc.files, tc.pkg, tc.name)
			if got := strings.Join(importer.AttrStrings("deps"), ","); got != tc.want {
				t.Errorf("deps = %q, want %q", got, tc.want)
			}
			errs := l.Errors()
			if tc.want == "" && (len(errs) != 1 || !strings.Contains(errs[0], `unresolved import "conftest"`)) || tc.want != "" && len(errs) != 0 {
				t.Errorf("errors = %v", errs)
			}
			if tc.want != "" && !importer.AttrBool("testonly") {
				t.Error("testonly is not set")
			}
		})
	}
}

func resolveGenerated(t *testing.T, files map[string]string, pkg, name string) (*pythonLang, *rule.Rule) {
	t.Helper()
	root := t.TempDir()
	fixture.WriteAll(t, root, files)
	l := newLang()
	cfg := fixture.ResolverConfig(t, nil)
	cfg.RepoRoot = root
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
	sources := map[string][]string{}
	for file := range files {
		dir := strings.TrimSuffix(path.Dir(file), ".")
		sources[dir] = append(sources[dir], path.Base(file))
	}
	var importer *rule.Rule
	var imports any
	for dir, regular := range sources {
		file := rule.EmptyFile(filepath.Join(root, dir, "BUILD.bazel"), dir)
		result := l.GenerateRules(language.GenerateArgs{Config: cfg, Dir: filepath.Join(root, dir), Rel: dir, File: file, RegularFiles: regular})
		for i, r := range result.Gen {
			index.AddRule(cfg, r, file)
			if dir == pkg && r.Name() == name {
				importer, imports = r, result.Imports[i]
			}
		}
	}
	index.Finish()
	if importer == nil {
		t.Fatalf("no target %s in %s", name, pkg)
	}
	l.Resolve(cfg, index, nil, importer, imports, label.New("", pkg, name))
	return l, importer
}

func TestResolveRepositoryPathImport(t *testing.T) {
	const source = "def shout(value):\n    return value\n"
	for name, tc := range map[string]struct{ use, want string }{
		"module":  {"from py.lib.text import shout\n", "//py/lib"},
		"package": {"from py.lib import text\n", "//py/lib"},
		"root":    {"from lib.text import shout\n", "//py/lib"},
	} {
		t.Run(name, func(t *testing.T) {
			l, importer := resolveGenerated(t, map[string]string{"py/lib/__init__.py": "", "py/lib/text.py": source, "py/app/use.py": tc.use}, "py/app", "use")
			if got := strings.Join(importer.AttrStrings("deps"), ","); got != tc.want {
				t.Errorf("deps = %q, want %q", got, tc.want)
			}
			if errs := l.Errors(); len(errs) != 0 {
				t.Errorf("errors = %v", errs)
			}
		})
	}
}

func TestGenerateNonASCIIModules(t *testing.T) {
	names := []string{"данные.py", "utils.py", "数据_util.py", "工具_util.py"}
	files := map[string]string{}
	for _, n := range names {
		files["pkg/tests/"+n] = "x = 1\n"
	}
	result := fixture.GenerateAt(t, NewLanguage(), "pkg/tests", files, names)
	var got []string
	for _, r := range result.Gen {
		got = append(got, r.Name())
	}
	want := []string{"utils", "данные", "工具_util", "数据_util"}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Fatalf("targets = %v, want %v", got, want)
	}
}

func TestGenerateUnittestFileUsesPlainRunner(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "pkg/tests", map[string]string{
		"pkg/tests/test_a.py": "import unittest\n\n\nclass A(unittest.TestCase):\n    def test_a(self):\n        pass\n\n\nif __name__ == \"__main__\":\n    unittest.main()\n",
		"pkg/tests/test_b.py": "import unittest\nimport pytest\n\n\nclass B(unittest.TestCase):\n    pass\n",
		"pkg/tests/test_c.py": "import unittest\n\n\ndef test_c():\n    pass\n",
		"pkg/tests/test_d.py": "def test_d():\n    pass\n",
		"pkg/tests/test_e.py": "import unittest\n\n\nclass E(unittest.TestCase):\n    def test_e(self):\n        pass\n",
		"pkg/tests/test_f.py": "import sys\nimport unittest\n\n\nclass F(unittest.TestCase):\n    def test_f(self):\n        pass\n\n\nsys.exit(unittest.main())\n",
	}, []string{"test_a.py", "test_b.py", "test_c.py", "test_d.py", "test_e.py", "test_f.py"})
	runners := map[string]string{}
	imports := map[string][]string{}
	for i, r := range result.Gen {
		runners[r.Name()] = r.AttrString("runner")
		imports[r.Name()] = importNames(t, result.Imports[i])
	}
	want := map[string]string{"test_a": "plain", "test_b": "", "test_c": "", "test_d": "", "test_e": "", "test_f": "plain"}
	for name, runner := range want {
		if got, ok := runners[name]; !ok || got != runner {
			t.Errorf("%s runner = %q (present %v), want %q", name, got, ok, runner)
		}
	}
	if slices.Contains(imports["test_a"], "pytest") {
		t.Errorf("test_a imports = %v, want no pytest", imports["test_a"])
	}
	for _, name := range []string{"test_b", "test_c", "test_d", "test_e"} {
		if !slices.Contains(imports[name], "pytest") {
			t.Errorf("%s imports = %v, want pytest", name, imports[name])
		}
	}
}

func TestGenerateKeepsDepsOfIgnoredImport(t *testing.T) {
	const selected = ` + select({
        "//conditions:default": ["//x:other"],
    })`
	for name, tc := range map[string]struct {
		deps, want string
		files      map[string]string
	}{
		"only dep":                     {deps: `[":foo"]`, want: `[":foo"]`},
		"beside a conftest":            {deps: `[":foo"]`, want: "[\n        \":conftest\",\n        \":foo\",\n    ]", files: map[string]string{"conftest.py": ""}},
		"beside a select":              {deps: `[":foo"]` + selected, want: `[":foo"]` + selected},
		"conftest without a colon":     {deps: `["conftest", ":foo"]`, want: "[\n        \"conftest\",\n        \":foo\",\n    ]", files: map[string]string{"conftest.py": ""}},
		"conftest with its package":    {deps: `["//pkg/tests:conftest", ":foo"]`, want: "[\n        \":foo\",\n        \"//pkg/tests:conftest\",\n    ]", files: map[string]string{"conftest.py": ""}},
		"conftest with the module":     {deps: `["@workspace//pkg/tests:conftest", ":foo"]`, want: "[\n        \":foo\",\n        \"@workspace//pkg/tests:conftest\",\n    ]", files: map[string]string{"conftest.py": ""}},
		"conftest of another package":  {deps: `["//pkg:conftest", ":foo"]`, want: "[\n        \":conftest\",\n        \":foo\",\n        \"//pkg:conftest\",\n    ]", files: map[string]string{"conftest.py": ""}},
		"beside a conftest and select": {deps: `[":foo"]` + selected, want: "[\n        \":conftest\",\n        \":foo\",\n    ]" + selected, files: map[string]string{"conftest.py": ""}},
	} {
		t.Run(name, func(t *testing.T) {
			root := t.TempDir()
			dir := filepath.Join(root, "pkg", "tests")
			files := map[string]string{"test_foo.py": "import foo\n"}
			maps.Copy(files, tc.files)
			regular := treetest.Write(t, dir, files)
			file, err := rule.LoadData("BUILD.bazel", "pkg/tests", []byte("# gazelle:dx_ignore_import python foo\npython_test(\n    name = \"test_foo\",\n    srcs = [\"test_foo.py\"],\n    deps = "+tc.deps+",\n)\n"))
			if err != nil {
				t.Fatal(err)
			}
			l := newLang()
			cfg := &config.Config{RepoRoot: root, RepoName: "workspace", Exts: map[string]any{}}
			l.Configure(cfg, "pkg/tests", file)
			result := l.GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir, Rel: "pkg/tests", RegularFiles: regular, File: file})
			merger.MergeFile(file, result.Empty, result.Gen, merger.PostResolve, pythonKinds, nil)
			if got := string(file.Format()); !strings.Contains(got, "\n    deps = "+tc.want+",\n") {
				t.Errorf("merged into\n%s\nwant deps = %s", got, tc.want)
			}
		})
	}
}

func TestGenerateKeepsExistingLibraryName(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/tests/foo.py", "x = 1\n")
	file, err := rule.LoadData(filepath.Join(root, "pkg/tests/BUILD.bazel"), "pkg/tests", []byte(`python_library(name = "bar", srcs = ["foo.py"])`))
	if err != nil {
		t.Fatal(err)
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "tests"),
		Rel:          "pkg/tests",
		File:         file,
		RegularFiles: []string{"foo.py"},
	})
	if len(result.Gen) != 1 || result.Gen[0].Name() != "bar" || len(result.Empty) != 0 {
		t.Fatalf("gen = %v, empty = %v, want only python_library(bar)", result.Gen, result.Empty)
	}
}

func TestGenerateSkipsSourcesOwnedByHandwrittenRules(t *testing.T) {
	const build = `python_binary(name = "tool_bin", srcs = ["tool.py"], main = "tool.py")

python_test(name = "test_tool", srcs = ["tool.py"], main = "tool.py", runner = "plain")

exports_files(["proto.py"])
`
	for _, tc := range []struct {
		name  string
		extra string
		want  []string
	}{
		{name: "exported file", want: []string{"b", "proto", "test_tool", "tool_bin"}},
		{name: "existing library", extra: `python_library(name = "proto", srcs = ["proto.py"])`, want: []string{"b", "proto", "test_tool", "tool_bin"}},
	} {
		root := t.TempDir()
		for _, src := range []string{"tool.py", "proto.py", "b.py"} {
			fixture.Write(t, root, "pkg/tests/"+src, "x = 1\n")
		}
		file, err := rule.LoadData("BUILD.bazel", "pkg/tests", []byte(build+tc.extra))
		if err != nil {
			t.Fatal(err)
		}
		result := NewLanguage().GenerateRules(language.GenerateArgs{
			Config:       &config.Config{RepoRoot: root},
			Dir:          filepath.Join(root, "pkg", "tests"),
			Rel:          "pkg/tests",
			File:         file,
			RegularFiles: []string{"tool.py", "proto.py", "b.py"},
		})
		var got []string
		for _, r := range result.Gen {
			got = append(got, r.Name())
		}
		slices.Sort(got)
		if !slices.Equal(got, tc.want) || len(result.Empty) != 0 {
			t.Errorf("%s: gen = %v, empty = %v, want %v and no empty rules", tc.name, got, result.Empty, tc.want)
		}
	}
}

func TestGenerateSkipsSourcesOwnedByPyUnittest(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/tests/a.py", "x = 1\n")
	fixture.Write(t, root, "pkg/tests/test_a.py", "import unittest\n")
	fixture.Write(t, root, "pkg/tests/b.py", "y = 1\n")
	file, err := rule.LoadData("BUILD.bazel", "pkg/tests", []byte(`load("@rules_py//py:defs.bzl", "py_unittest_test")

py_unittest_test(name = "t", srcs = ["a.py", "test_a.py"])
`))
	if err != nil {
		t.Fatal(err)
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "tests"),
		Rel:          "pkg/tests",
		File:         file,
		RegularFiles: []string{"a.py", "test_a.py", "b.py"},
	})
	if len(result.Gen) != 1 || result.Gen[0].Name() != "b" {
		t.Fatalf("generated %d rules, want only b", len(result.Gen))
	}
}

func generateWithBuild(t *testing.T, files map[string]string, rel, build string, regular []string) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	for name, content := range files {
		fixture.Write(t, root, name, content)
	}
	file, err := rule.LoadData("BUILD.bazel", rel, []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	return NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, filepath.FromSlash(rel)),
		Rel:          rel,
		File:         file,
		RegularFiles: regular,
	})
}

func genByName(result language.GenerateResult) map[string]*rule.Rule {
	out := make(map[string]*rule.Rule)
	for _, r := range result.Gen {
		out[r.Name()] = r
	}
	return out
}

func TestGenerateSkipsSourcesOfOtherPythonKinds(t *testing.T) {
	result := generateWithBuild(t, map[string]string{
		"pkg/tests/parse_fuzz.py":  "import atheris\n",
		"pkg/tests/parse_bench.py": "import pytest\n",
		"pkg/tests/b.py":           "x = 1\n",
	}, "pkg/tests", `load("@rules_dx//python:defs.bzl", "python_bench", "python_fuzz_test")

python_fuzz_test(name = "parse_fuzz", srcs = ["parse_fuzz.py"], main = "parse_fuzz.py")

python_bench(name = "parse_bench", srcs = ["parse_bench.py"])
`, []string{"parse_fuzz.py", "parse_bench.py", "b.py"})
	gen := genByName(result)
	if len(gen) != 2 || gen["b"] == nil || gen["parse_bench"] == nil || gen["parse_bench"].Kind() != benchKind || len(result.Empty) != 0 {
		t.Fatalf("gen = %v, empty = %v, want only b and the written benchmark", gen, result.Empty)
	}
}

func TestGenerateBinaryOfAProgramInTwoLibraries(t *testing.T) {
	const (
		libraries = `python_library(name = "first", srcs = ["tool.py"])

python_library(name = "second", srcs = ["tool.py"])
`
		loop = `
[python_library(name = "loop_" + f, srcs = [f]) for f in ["tool.py"]]
`
		tie = "python: pkg/tests: tool.py is in python_library targets first, second, and none is named tool; keep it in one, or give one that name"
	)
	for _, tc := range []struct {
		name, build string
		want, errs  []string
	}{
		{name: "a new binary cannot choose", build: libraries, want: []string{"first", "second"}, errs: []string{tie}},
		{name: "the binary names one", build: libraries + `
python_binary(name = "run", main = "tool.py", deps = [":second"])
`, want: []string{"first", "run", "second"}},
		{name: "one has the conventional name", build: libraries + `
python_library(name = "tool", srcs = ["tool.py"])
`, want: []string{"first", "second", "tool", "tool_bin"}},
		{name: "the binary names its library in full", build: `python_library(name = "tool", srcs = ["tool.py"])

python_binary(name = "tool_bin", main = "tool.py", deps = ["//pkg/tests:tool"])
`, want: []string{"tool", "tool_bin"}},
		{name: "a loop has it too", build: `python_library(name = "first", srcs = ["tool.py"])
` + loop, want: []string{"first", "first_bin"}},
		{name: "a new binary cannot choose, and a loop has it too", build: libraries + loop, want: []string{"first", "second"}, errs: []string{tie}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang := common.MustAs[*pythonLang](NewLanguage())
			root := t.TempDir()
			fixture.Write(t, root, "pkg/tests/tool.py", "if __name__ == \"__main__\":\n    print(1)\n")
			file, err := rule.LoadData("BUILD.bazel", "pkg/tests", []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			result := lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg", "tests"), Rel: "pkg/tests", File: file, RegularFiles: []string{"tool.py"}})
			if got := slices.Sorted(maps.Keys(genByName(result))); !slices.Equal(got, tc.want) {
				t.Errorf("gen = %q, want %q", got, tc.want)
			}
			if errs := lang.Errors(); !slices.Equal(errs, tc.errs) {
				t.Errorf("errors = %q, want %q", errs, tc.errs)
			}
		})
	}
}

func TestGenerateTestKeepsHandwrittenSources(t *testing.T) {
	result := generateWithBuild(t, map[string]string{
		"pkg/tests/tool.py":      "import tool_util\n",
		"pkg/tests/tool_util.py": "x = 1\n",
		"pkg/tests/test_tool.py": "import unittest\nimport tool_util\n\nunittest.main()\n",
	}, "pkg/tests", `python_binary(name = "tool", srcs = ["tool.py", "tool_util.py"])

python_test(name = "test_tool", srcs = ["test_tool.py", "tool_util.py"], runner = "plain")

exports_files(["test_tool.py"])
`, []string{"tool.py", "tool_util.py", "test_tool.py"})
	gen := genByName(result)
	test := gen["test_tool"]
	if len(gen) != 2 || test == nil || gen["tool"] == nil {
		t.Fatalf("gen = %v, want only tool and test_tool", gen)
	}
	if got := strings.Join(test.AttrStrings("srcs"), ","); got != "test_tool.py,tool_util.py" {
		t.Errorf("srcs = %q", got)
	}
	if got := importNames(t, result.Imports[0]); len(got) != 0 {
		t.Errorf("refs = %v, want none", got)
	}
}

func TestGenerateRepairsPlainRunnerWithoutKeep(t *testing.T) {
	for name, tc := range map[string]struct {
		build string
		want  string
	}{
		"no keep":           {`python_test(name = "test_a", srcs = ["test_a.py"], runner = "plain")`, ""},
		"keep on the rule":  {"# keep\npython_test(name = \"test_a\", srcs = [\"test_a.py\"], runner = \"plain\")", "plain"},
		"keep on attribute": {"python_test(\n    name = \"test_a\",\n    srcs = [\"test_a.py\"],\n    runner = \"plain\",  # keep\n)", "plain"},
	} {
		t.Run(name, func(t *testing.T) {
			file, err := rule.LoadData("BUILD.bazel", "pkg/tests", []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			root := t.TempDir()
			fixture.Write(t, root, "pkg/tests/test_a.py", "def test_a():\n    pass\n")
			NewLanguage().GenerateRules(language.GenerateArgs{
				Config:       &config.Config{RepoRoot: root},
				Dir:          filepath.Join(root, "pkg", "tests"),
				Rel:          "pkg/tests",
				File:         file,
				RegularFiles: []string{"test_a.py"},
			})
			if got := file.Rules[0].AttrString("runner"); got != tc.want {
				t.Errorf("runner = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestGenerateKeepsHandwrittenPackageSplit(t *testing.T) {
	result := generateWithBuild(t, map[string]string{
		"top/ledger/core/__init__.py":       "",
		"top/ledger/core/catalog.py":        "from ledger.core import build_info\n",
		"top/ledger/core/gen_build_info.py": "import json\n",
	}, "top/ledger/core", `python_library(
    name = "core",
    srcs = ["__init__.py", "catalog.py", ":build_info_py"],
    imports = ["../.."],
)

python_library(name = "gen_lib", srcs = ["gen_build_info.py"], imports = ["../.."])
`, []string{"__init__.py", "catalog.py", "gen_build_info.py"})
	gen := genByName(result)
	if len(gen) != 2 || len(result.Empty) != 0 {
		t.Fatalf("gen = %v, empty = %v, want core and gen_lib", gen, result.Empty)
	}
	if got := strings.Join(gen["core"].AttrStrings("srcs"), ","); got != "__init__.py,catalog.py,:build_info_py" {
		t.Errorf("core srcs = %q", got)
	}
	if got := strings.Join(gen["gen_lib"].AttrStrings("srcs"), ","); got != "gen_build_info.py" {
		t.Errorf("gen_lib srcs = %q", got)
	}
	if got := strings.Join(gen["core"].AttrStrings("imports"), ","); got != "../.." {
		t.Errorf("imports = %q, want ../..", got)
	}
}

func TestGenerateFixtureTestonlySkipsExistingRule(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "tests/fixtures/demo/a.py", "x = 1\n")
	fixture.Write(t, root, "tests/fixtures/demo/b.py", "y = 1\n")
	file, err := rule.LoadData("BUILD.bazel", "tests/fixtures/demo", []byte(`python_library(name = "a", srcs = ["a.py"])
`))
	if err != nil {
		t.Fatal(err)
	}
	c := &config.Config{RepoRoot: root}
	common.SetFixtureTestonly(c, true)
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       c,
		Dir:          filepath.Join(root, "tests", "fixtures", "demo"),
		Rel:          "tests/fixtures/demo",
		File:         file,
		RegularFiles: []string{"a.py", "b.py"},
	})
	gen := genByName(result)
	if gen["a"] == nil || gen["a"].Attr("testonly") != nil {
		t.Errorf("existing a gained testonly")
	}
	if gen["b"] == nil || !gen["b"].AttrBool("testonly") {
		t.Errorf("new b lacks testonly")
	}
}

func TestGenerateKeepsConditionalSources(t *testing.T) {
	const build = `python_library(
    name = "demo",
    srcs = select({
        ":on": ["demo.py"],
        "//conditions:default": [],
    }),
)
`
	var logs strings.Builder
	log.SetOutput(&logs)
	defer log.SetOutput(os.Stderr)
	file := regenerate(t, map[string]string{"demo.py": "x = 1\n"}, build)
	if logs.Len() != 0 {
		t.Errorf("merge logged %q", logs.String())
	}
	got := string(file.Format())
	if want := build[:strings.Index(build, "\n)")]; !strings.HasPrefix(got, want) {
		t.Errorf("BUILD = %q, want conditional srcs kept as %q", got, want)
	}
}

func TestResolvedDepsFillInConstants(t *testing.T) {
	const resolve = "# gazelle:resolve python dep //lib/dep\n# gazelle:resolve python win //lib/win\n"
	for _, tc := range []struct{ name, top, deps, want string }{
		{"list", "", `["//lib/win:win"]`, `["//lib/dep", "//lib/win"]`},
		{"constant", "COMMON = [\"//hand:x\"]\n", `COMMON`, `COMMON + ["//lib/dep", "//lib/win"]`},
		{"constant with a dep", "COMMON = [\"@//lib/dep\"]\n", `COMMON + ["//hand:x"]`, `COMMON + ["//hand:x", "//lib/win"]`},
		{"loaded constant", "load(\"//:x.bzl\", \"COMMON\")\n", `COMMON`, `COMMON`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.CheckMergedDeps(t, NewLanguage, map[string]string{"app.py": "import dep\nimport win\n"},
				tc.top+resolve+"\npython_library(\n    name = \"app\",\n    srcs = [\"app.py\"],\n    deps = "+tc.deps+",\n)\n", tc.want)
		})
	}
}

func TestGenerateDropsTestOfExcludedFile(t *testing.T) {
	root := t.TempDir()
	for _, name := range []string{"test_old.py", "tests.py"} {
		fixture.Write(t, root, "pkg/tests/"+name, "def test_a():\n    pass\n")
	}
	file, err := rule.LoadData(filepath.Join(root, "pkg", "tests", "BUILD.bazel"), "pkg/tests", []byte(`python_test(name = "test_old", srcs = ["test_old.py"])
python_test(name = "tests_test", srcs = ["tests.py"])
python_test(name = "renamed_test", srcs = ["test_old.py"])
`))
	if err != nil {
		t.Fatal(err)
	}
	result := newLang().GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg", "tests"), Rel: "pkg/tests", File: file})
	if len(result.Empty) != 1 || result.Empty[0].Name() != "test_old" {
		t.Errorf("removed = %v, want only test_old", result.Empty)
	}
}

func TestImportRefsAddWhatATestClientNeeds(t *testing.T) {
	for source, want := range map[string]bool{
		"from fastapi.testclient import TestClient\n": true,
		"from starlette import testclient\n":          true,
		"import starlette.testclient\n":               true,
		"from fastapi import FastAPI\n":               false,
	} {
		refs, err := importRefs(ParseModule([]byte(source)).Imports, "")
		if err != nil {
			t.Fatalf("%q: %v", source, err)
		}
		got := slices.ContainsFunc(refs, func(ref common.ImportRef) bool { return ref.Spec == "httpx" && ref.Optional })
		if got != want {
			t.Errorf("%q: httpx = %v, want %v", source, got, want)
		}
	}
}

func TestUnreadableParentPackageIsAnError(t *testing.T) {
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{"pkg/__init__.py": "import os\n"})
	fixture.MakeUnreadable(t, filepath.Join(root, "pkg", "__init__.py"))
	common.Errors.Reset()
	if _, found := parentLibrary(&config.Config{RepoRoot: root}, nil, "pkg"); found {
		t.Error("found a parent library in a file that cannot be read")
	}
	fixture.WantErrors(t, common.Messages(common.Errors.Take()), "python: pkg: read __init__.py: ")
}

func TestGenerateDropsDepsOfIgnoredImportWhoseSourcesAreGone(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "tests")
	regular := treetest.Write(t, dir, map[string]string{"test_foo.py": "import foo\n"})
	treetest.Write(t, filepath.Join(root, "pkg"), map[string]string{
		"here.py":     "",
		"BUILD.bazel": "python_library(name = \"here\", srcs = [\"here.py\"])\npython_library(name = \"gone\", srcs = [\"gone.py\"])\n",
	})
	file, err := rule.LoadData("BUILD.bazel", "pkg/tests", []byte("# gazelle:dx_ignore_import python foo\npython_test(\n    name = \"test_foo\",\n    srcs = [\"test_foo.py\"],\n    deps = [\"//pkg:gone\", \"//pkg:here\"],\n)\n"))
	if err != nil {
		t.Fatal(err)
	}
	l := newLang()
	cfg := &config.Config{RepoRoot: root, RepoName: "workspace", ValidBuildFileNames: config.DefaultValidBuildFileNames, Exts: map[string]any{}}
	l.Configure(cfg, "pkg/tests", file)
	result := l.GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir, Rel: "pkg/tests", RegularFiles: regular, File: file})
	merger.MergeFile(file, result.Empty, result.Gen, merger.PostResolve, pythonKinds, nil)
	if got, want := file.Rules[0].AttrStrings("deps"), []string{"//pkg:here"}; !slices.Equal(got, want) {
		t.Errorf("deps = %q, want %q", got, want)
	}
}
