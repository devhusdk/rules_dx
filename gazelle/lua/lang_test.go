package lua

import (
	"context"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

func generate(t *testing.T, rel, build string, files map[string]string, regular []string) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	for name, content := range files {
		file := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(file, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	var f *rule.File
	if build != "" {
		var err error
		if f, err = rule.LoadData(filepath.Join(root, rel, "BUILD.bazel"), rel, []byte(build)); err != nil {
			t.Fatal(err)
		}
	}
	c := &config.Config{RepoRoot: root}
	common.SetFixtureTestonly(c, true)
	return NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       c,
		Dir:          filepath.Join(root, filepath.FromSlash(rel)),
		Rel:          rel,
		File:         f,
		RegularFiles: regular,
	})
}

func TestGenerateLibraryAndTests(t *testing.T) {
	result := generate(t, "pkg/demo", "", map[string]string{
		"pkg/demo/init.lua":     "require(\"demo.sub\")\n",
		"pkg/demo/sub.lua":      "local s = require(\"string\")\nrequire(\"inspect\")\n",
		"pkg/demo/a.b.lua":      "return {}\n",
		"pkg/demo/sub_test.lua": "require(\"demo.sub\")\n",
	}, []string{"init.lua", "sub.lua", "a.b.lua", "sub_test.lua", "notes.txt"})
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	lib, test := result.Gen[0], result.Gen[1]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Errorf("library = %s(%s)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "init.lua,sub.lua" {
		t.Errorf("library srcs = %q, want the dotted stem and the test left out", got)
	}
	if test.Kind() != TestKind || test.Name() != "sub_test" || test.AttrString("main") != "sub_test.lua" {
		t.Errorf("test = %s(%s) main %q", test.Kind(), test.Name(), test.AttrString("main"))
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]).Names; !reflect.DeepEqual(got, []string{"demo.sub", "inspect", "string"}) {
		t.Errorf("library imports = %v", got)
	}
	if lib.AttrString("strip_import_prefix") != "" {
		t.Error("a module named by its path needs no strip_import_prefix")
	}
}

func TestGenerateLeavesBinarySourcesOut(t *testing.T) {
	build := `load("@rules_dx//lua:defs.bzl", "lua_binary")

lua_binary(
    name = "app_bin",
    srcs = ["main.lua", "extra.lua"],
    main = "main.lua",
)
`
	result := generate(t, "app", build, map[string]string{
		"app/hello.lua": "return {}\n",
		"app/main.lua":  "require(\"hello\")\n",
		"app/extra.lua": "return {}\n",
	}, []string{"hello.lua", "main.lua", "extra.lua"})
	if len(result.Gen) != 1 || strings.Join(result.Gen[0].AttrStrings("srcs"), ",") != "hello.lua" {
		t.Fatalf("generated %v, want one library over hello.lua", result.Gen)
	}
	if len(result.Empty) != 0 {
		t.Errorf("empty = %v, want the binary kept", result.Empty)
	}
}

func TestGenerateLeavesDefaultMainOut(t *testing.T) {
	for _, kind := range []string{BinaryKind, benchKind, fuzzKind} {
		result := generate(t, "app", `load("@rules_dx//lua:defs.bzl", "`+kind+`")`+"\n"+``+kind+`(name = "tool", srcs = ["extra.lua"])`, map[string]string{
			"app/hello.lua": "return {}\n",
			"app/tool.lua":  "return {}\n",
			"app/extra.lua": "return {}\n",
		}, []string{"hello.lua", "tool.lua", "extra.lua"})
		if len(result.Gen) != 1 || strings.Join(result.Gen[0].AttrStrings("srcs"), ",") != "hello.lua" {
			t.Errorf("%s: generated %v, want one library over hello.lua", kind, result.Gen)
		}
	}
}

func TestGenerateFixtureIsTestonly(t *testing.T) {
	result := generate(t, "x/testdata/f", "", map[string]string{"x/testdata/f/a.lua": "return 1\n"}, []string{"a.lua"})
	if len(result.Gen) != 1 || result.Gen[0].AttrBool("testonly") != true {
		t.Errorf("fixture library not testonly: %v", result.Gen)
	}
}

func TestImportsHonourPrefixes(t *testing.T) {
	lib := rule.NewRule(LibraryKind, "demo")
	lib.SetAttr("srcs", []string{"src/x/init.lua", "src/y.lua", "src/a.b.lua", "other.txt"})
	f := &rule.File{Pkg: "pkg"}
	names := func(r *rule.Rule) []string {
		var got []string
		for _, spec := range NewLanguage().Imports(&config.Config{}, r, f) {
			got = append(got, spec.Imp)
		}
		return got
	}
	if got := names(lib); !reflect.DeepEqual(got, []string{"pkg.src.x", "pkg.src.y"}) {
		t.Errorf("unprefixed imports = %v", got)
	}
	lib.SetAttr("strip_import_prefix", "src")
	lib.SetAttr("import_prefix", "vendor")
	if got := names(lib); !reflect.DeepEqual(got, []string{"vendor.x", "vendor.y"}) {
		t.Errorf("prefixed imports = %v", got)
	}
	if specs := NewLanguage().Imports(&config.Config{}, rule.NewRule(TestKind, "x"), f); specs != nil {
		t.Errorf("test imports = %v, want nil", specs)
	}
}

func TestResolveAddsACModuleByItsModuleName(t *testing.T) {
	lang := NewLanguage()
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	module := rule.NewRule("lua_c_module", "fastsum")
	module.SetAttr("module", "native.sum")
	index.AddRule(&config.Config{}, module, &rule.File{Pkg: "native"})
	index.Finish()
	l, r := resolveImports(t, index, []string{"native.sum"})
	if l.Failed() || !reflect.DeepEqual(r.AttrStrings("deps"), []string{"//native:fastsum"}) {
		t.Errorf("C module import: errors %v deps %v", l.Errors(), r.AttrStrings("deps"))
	}
}

func resolveImports(t *testing.T, index *resolve.RuleIndex, names []string) (*luaLang, *rule.Rule) {
	t.Helper()
	lang := common.MustAs[*luaLang](NewLanguage())
	lang.Before(context.Background())
	cfg := fixture.ResolverConfig(t, nil)
	if index == nil {
		index = resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil })
	}
	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet(names), label.New("", "app", "app"))
	return lang, r
}

func TestResolveSkipsStdlib(t *testing.T) {
	lang, r := resolveImports(t, nil, []string{"string", "table", "runfiles"})
	if lang.Failed() || len(r.AttrStrings("deps")) != 0 {
		t.Errorf("stdlib reported or added deps: %v %v", lang.Errors(), r.AttrStrings("deps"))
	}
}

func TestResolveReportsUnknownWithHint(t *testing.T) {
	lang, _ := resolveImports(t, nil, []string{"inspect"})
	errs := lang.Errors()
	if len(errs) != 1 || !strings.Contains(errs[0], "inspect") || !strings.Contains(errs[0], "gazelle:resolve") {
		t.Errorf("errors = %v, want one unresolved inspect with a resolve hint", errs)
	}
}

func TestResolveSelfImportAddsNoDep(t *testing.T) {
	lang := NewLanguage()
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	self := rule.NewRule(LibraryKind, "app")
	self.SetAttr("srcs", []string{"parse.lua"})
	index.AddRule(&config.Config{}, self, &rule.File{Pkg: "app"})
	index.Finish()
	l, r := resolveImports(t, index, []string{"app.parse"})
	if l.Failed() || len(r.AttrStrings("deps")) != 0 {
		t.Errorf("self import: errors %v deps %v", l.Errors(), r.AttrStrings("deps"))
	}
}

func TestGenerateStripsTheFolderTheRockspecLeavesOut(t *testing.T) {
	for _, tc := range []struct{ name, rockspec, pkg, want string }{
		{"listed", `build = { modules = { ["textkit.slug"] = "src/textkit/slug.lua" } }`, "src/textkit", "/src"},
		{"builtin", `build = { type = "builtin" }`, "src/textkit", "/src"},
		{"nested roots", `build = { modules = { x = "src/x.lua", y = "src/textkit/y.lua" } }`, "src/textkit", "/src/textkit"},
		{"named by path", `build = { modules = { ["src.textkit.slug"] = "src/textkit/slug.lua" } }`, "src/textkit", ""},
		{"other folder", `build = { type = "builtin" }`, "app/textkit", ""},
		{"no rockspec", "", "src/textkit", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{tc.pkg + "/slug.lua": "return {}\n"}
			if tc.rockspec != "" {
				files["textkit-0.1.0-1.rockspec"] = tc.rockspec
			}
			result := generate(t, tc.pkg, "", files, []string{"slug.lua"})
			if len(result.Gen) != 1 {
				t.Fatalf("generated %d rules, want the library", len(result.Gen))
			}
			if got := result.Gen[0].AttrString("strip_import_prefix"); got != tc.want {
				t.Errorf("strip_import_prefix = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestMisnamedNamesTheLibraryThatHasTheFile(t *testing.T) {
	l := common.MustAs[*luaLang](NewLanguage())
	l.libraries["code/pk/x.lua"] = "//code/pk:pk"
	want := `//code/pk:pk has code/pk/x.lua; set strip_import_prefix = "/code" on it`
	if got := l.misnamed(nil, "", "pk.x"); got != want {
		t.Errorf("hint = %q, want %q", got, want)
	}
	if got := l.misnamed(nil, "", "other"); got != "" {
		t.Errorf("hint = %q, want none", got)
	}
}
