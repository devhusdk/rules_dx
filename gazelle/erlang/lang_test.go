package erlang

import (
	"os"
	"path/filepath"
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/linktest"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestParseAppSrc(t *testing.T) {
	got := ParseAppSrc([]byte(`%% {vsn, "0.0.0"}
{application, kv_store, [
    {description, "Key-value store."},
    {vsn, "1.2.3"},
    {mod, {kv_store_app, []}}
]}.
`))
	want := AppSrc{Name: "kv_store", Version: "1.2.3", Description: "Key-value store.", Module: "kv_store_app"}
	if got != want {
		t.Fatalf("ParseAppSrc = %+v, want %+v", got, want)
	}
}

func TestParseAppSrcPercentInLiterals(t *testing.T) {
	got := ParseAppSrc([]byte("{application, demo, [\n    {description, \"100% Erlang\"}, % note\n    {vsn, \"1.0\"}\n]}.\n"))
	want := AppSrc{Name: "demo", Version: "1.0", Description: "100% Erlang"}
	if got != want {
		t.Fatalf("ParseAppSrc = %+v, want %+v", got, want)
	}
}

func TestRootAppWithoutRepoName(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "checkout")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(filepath.Join(dir, "src"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "src", "demo.erl"), []byte("-module(demo).\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, RebarConfig), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: dir},
		Dir:          dir,
		RegularFiles: []string{RebarConfig},
	})
	if len(result.Gen) != 1 || result.Gen[0].AttrString("app_name") != "lib" {
		t.Fatalf("GenerateRules gave %v, want one app named lib", result.Gen)
	}
}

func TestStdLib(t *testing.T) {
	for mod, app := range map[string]string{"lists": "stdlib", "gen_server": "stdlib", "crypto": "crypto", "ssl": "ssl"} {
		if got, ok := OTPApp(mod); !ok || got != app {
			t.Errorf("OTPApp(%q) = %q, %v, want %q", mod, got, ok, app)
		}
	}
	if IsStdLib("thoas") {
		t.Error("thoas is not an OTP module")
	}
	if !IsOTPApp("ssl") || IsOTPApp("thoas") {
		t.Error("IsOTPApp mismatch")
	}
}

func TestOwns(t *testing.T) {
	mk := func(kind, name string, srcs ...string) *rule.Rule {
		r := rule.NewRule(kind, name)
		r.SetAttr("srcs", srcs)
		return r
	}
	if !Owns(mk(AppKind, "erlang_app", "src/a.erl", "src/a.hrl"), "demo") {
		t.Error("generated app should be owned")
	}
	if Owns(mk(AppKind, "erlang_app", "src/a.erl", "other.erl"), "demo") {
		t.Error("foreign source should not be owned")
	}
	if Owns(mk(AppKind, "", "src/a.erl"), "demo") {
		t.Error("unnamed rule should not be owned")
	}
	if !Owns(mk(NifKind, "n", "c_src/a.c"), "demo") {
		t.Error("generated nif should be owned")
	}
	for _, c := range []struct {
		kind, name string
		want       bool
	}{
		{TestAppKind, TestAppTarget, true},
		{TestAppKind, "mine", false},
		{OptsKind, TestOptsTarget, true},
		{OptsKind, "erlang_erlc_opts", false},
		{EunitKind, "demo_test", true},
		{EunitKind, "eunit", false},
		{EunitKind, "integration_test", false},
	} {
		if got := Owns(rule.NewRule(c.kind, c.name), "demo"); got != c.want {
			t.Errorf("Owns(%s %q) = %v, want %v", c.kind, c.name, got, c.want)
		}
	}
}

func TestImportsPublishAppName(t *testing.T) {
	app := rule.NewRule(AppKind, AppTarget)
	app.SetAttr("srcs", []string{"src/kv_base.erl", "src/kv_base.hrl"})
	app.SetAttr("app_name", "kv_base")
	var got []string
	for _, spec := range NewLanguage().(*erlangLang).Imports(nil, app, nil) {
		got = append(got, spec.Imp)
	}
	if want := []string{"kv_base", "app:kv_base"}; !slices.Equal(got, want) {
		t.Errorf("Imports = %v, want %v", got, want)
	}
}

func TestSymlinkedSrcKeepsErlangApp(t *testing.T) {
	root := t.TempDir()
	shared := filepath.Join(root, "shared", "src")
	pkg := filepath.Join(root, "pkg", "demo")
	for _, dir := range []string{shared, pkg} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(filepath.Join(shared, "demo.app.src"), []byte(`{application, demo, [{vsn, "1.0.0"}]}.`), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(shared, "demo.erl"), []byte("-module(demo).\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	nested := filepath.Join(root, "nested")
	if err := os.MkdirAll(nested, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(nested, "util.erl"), []byte("-module(util).\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	linktest.Link(t, filepath.Join("..", "..", "shared", "src"), filepath.Join(pkg, SrcDir))
	linktest.Link(t, filepath.Join("..", "..", "nested"), filepath.Join(shared, "util"))
	linktest.Link(t, ".", filepath.Join(shared, "loop"))
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root},
		Dir:    pkg,
		Rel:    "pkg/demo",
	})
	if len(result.Gen) != 1 || result.Gen[0].Kind() != AppKind {
		t.Fatalf("generated %d rules, want one %s", len(result.Gen), AppKind)
	}
	if got, want := result.Gen[0].AttrStrings("srcs"), []string{"src/demo.erl", "src/util/util.erl"}; !slices.Equal(got, want) {
		t.Fatalf("srcs = %v, want %v", got, want)
	}
}

func TestGenerateLeavesNestedPackagesOut(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "demo")
	for name, content := range map[string]string{
		"src/demo.app.src":        "{application, demo, []}.\n",
		"src/demo.erl":            "-module(demo).\n",
		"src/util/util.erl":       "-module(util).\n",
		"src/util/BUILD/note.txt": "",
		"src/bazel/BUILD.bazel":   "",
		"src/bazel/bazel.erl":     "-module(bazel).\n",
		"src/rebar/rebar.config":  "",
		"src/rebar/rebar.erl":     "-module(rebar).\n",
	} {
		p := filepath.Join(dir, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames},
		Dir:    dir,
		Rel:    "demo",
	})
	if len(result.Gen) != 1 || result.Gen[0].Kind() != AppKind {
		t.Fatalf("GenerateRules gave %d rules, want one %s", len(result.Gen), AppKind)
	}
	if got, want := result.Gen[0].AttrStrings("srcs"), []string{"src/demo.erl", "src/util/util.erl"}; !slices.Equal(got, want) {
		t.Errorf("srcs = %v, want %v", got, want)
	}
}

func TestGenerateAppInGlobCharDir(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "app[1]", "demo")
	for name, content := range map[string]string{
		"src/demo.app.src": "{application, demo, []}.\n",
		"src/demo.erl":     "-module(demo).\n",
	} {
		p := filepath.Join(dir, name)
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config: &config.Config{RepoRoot: filepath.Join(root, "app[1]")},
		Dir:    dir,
		Rel:    "demo",
	})
	if len(result.Gen) != 1 || result.Gen[0].Kind() != AppKind {
		t.Fatalf("GenerateRules gave %d rules, want one %s", len(result.Gen), AppKind)
	}
}

func TestResolveLockedModulesAndApps(t *testing.T) {
	fixture.CheckLockedImports(t, NewLanguage(), fixture.LockedImports{
		Kind:    AppKind,
		Lock:    common.LockName("hex"),
		Content: `{"ecosystem": "hex", "packages": [{"name": "cowboy"}, {"name": "cowlib"}]}`,
		Imports: common.WrapRefImportSet([]common.ImportRef{
			{Spec: "cowboy_req", Root: "cowboy_req"},
			{Spec: appImport("cowlib"), Root: appImport("cowlib"), Optional: true},
			{Spec: appImport("absent"), Root: appImport("absent"), Optional: true},
		}),
		Deps: "@hex//cowboy,@hex//cowlib",
	})
}
