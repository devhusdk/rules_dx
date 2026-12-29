package elixir

import (
	"context"
	"fmt"
	"maps"
	"path/filepath"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/linktest"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

func generate(t *testing.T, lang language.Language, rel string, file *rule.File, files map[string]string) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, filepath.FromSlash(rel))
	regular := treetest.Write(t, dir, files)
	return lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames},
		Dir:          dir,
		Rel:          rel,
		File:         file,
		RegularFiles: regular,
	})
}

func buildFile(t *testing.T, content string) *rule.File {
	t.Helper()
	f, err := rule.LoadData("apps/app/BUILD.bazel", "apps/app", []byte(content))
	if err != nil {
		t.Fatal(err)
	}
	return f
}

func errorsText(lang language.Language) string {
	common.MustAs[*elixirLang](lang).AfterResolvingDeps(context.Background())
	return strings.Join(common.Messages(common.Errors.Take()), "\n")
}

var appTree = map[string]string{
	"mix.exs":               "defmodule App.MixProject do\n  def project, do: [app: :app, version: \"1.0.0\"]\nend\n",
	"lib/app.ex":            "defmodule App do\n  def f, do: Shared.g() && App.Inner.h()\n  defmodule Inner do\n    def h, do: true\n  end\nend\n",
	"test/app_test.exs":     "defmodule AppTest do\n  use ExUnit.Case\n  test \"f\", do: assert App.f()\nend\n",
	"test/test_helper.exs":  "ExUnit.start()\n",
	"test/support/case.exs": "defmodule Support do\nend\n",
}

func summary(result language.GenerateResult) string {
	var out []string
	for _, r := range result.Gen {
		out = append(out, r.Kind()+":"+r.Name()+":"+strings.Join(r.AttrStrings("srcs"), "+"))
	}
	return strings.Join(out, ",")
}

func TestGenerateAppAndTest(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, "apps/app", nil, appTree)
	if common.MustAs[*elixirLang](lang).Failed() {
		t.Fatal(errorsText(lang))
	}
	want := "elixir_app:app:lib/app.ex,elixir_test:app_test:test/app_test.exs+test/test_helper.exs"
	if got := summary(result); got != want {
		t.Fatalf("rules = %s, want %s", got, want)
	}
	if got := common.MustAs[common.RefImportSet](result.Imports[0]).Roots(); strings.Join(got, ",") != "Shared" {
		t.Errorf("app imports = %v, want own modules dropped", got)
	}
	if got := common.MustAs[common.RefImportSet](result.Imports[1]).Roots(); strings.Join(got, ",") != "App,ExUnit,ExUnit.Case,app:app" {
		t.Errorf("test imports = %v", got)
	}
	if app := result.Gen[0]; app.Attr("app_name") != nil || app.AttrString("app_version") != "1.0.0" || app.Attr("app_module") != nil {
		t.Errorf("app attrs = %s %s", app.AttrString("app_name"), app.AttrString("app_version"))
	}
}

func TestGenerateLeavesNestedPackagesOut(t *testing.T) {
	tree := map[string]string{
		"lib/gen/BUILD.bazel":         "",
		"lib/gen/schema.ex":           "defmodule Schema do\nend\n",
		"lib/gen/deep/table.ex":       "defmodule Table do\nend\n",
		"lib/util/util.ex":            "defmodule Util do\nend\n",
		"lib/util/BUILD/notes.txt":    "",
		"test/fixtures/BUILD":         "",
		"test/fixtures/fake_test.exs": "defmodule FakeTest do\nend\n",
	}
	maps.Copy(tree, appTree)
	lang := NewLanguage()
	result := generate(t, lang, "apps/app", nil, tree)
	if common.MustAs[*elixirLang](lang).Failed() {
		t.Fatal(errorsText(lang))
	}
	want := "elixir_app:app:lib/app.ex+lib/util/util.ex,elixir_test:app_test:test/app_test.exs+test/test_helper.exs"
	if got := summary(result); got != want {
		t.Errorf("rules = %s, want %s without the sources of the nested packages", got, want)
	}
}

func TestGenerateWithoutMixLeavesRulesAlone(t *testing.T) {
	file := buildFile(t, `elixir_app(name = "app", srcs = ["lib/app.ex"])
`)
	tree := map[string]string{"lib/app.ex": "defmodule App do\nend\n"}
	result := generate(t, NewLanguage(), "apps/app", file, tree)
	if got := summary(result); got != "elixir_app:app:lib/app.ex" || len(result.Empty) != 0 {
		t.Fatalf("rules = %s (empty %d), want the app as written", got, len(result.Empty))
	}
}

func TestGenerateLeavesTheSourcesOfErlangRules(t *testing.T) {
	file := buildFile(t, `load("@rules_dx//erlang:defs.bzl", "erlang_app")

erlang_app(name = "hello", srcs = ["src/hello.erl"])
`)
	tree := map[string]string{
		"mix.exs":       "defmodule Hello.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :hello, version: \"1.0.0\"]\n  end\nend\n",
		"src/hello.erl": "-module(hello).\n",
	}
	if got := summary(generate(t, NewLanguage(), "apps/hello", file, tree)); got != "" {
		t.Fatalf("rules = %s, want none beside the erlang_app", got)
	}
}

func TestGenerateSkipsMixDepsAndBuild(t *testing.T) {
	for _, rel := range []string{"deps/jason", "_build/dev/lib/jason", "apps/app/deps/jason"} {
		root := t.TempDir()
		for _, parent := range []string{"", "apps/app"} {
			treetest.Write(t, filepath.Join(root, filepath.FromSlash(parent)), map[string]string{"mix.exs": "defmodule P.MixProject do\nend\n"})
		}
		dir := filepath.Join(root, filepath.FromSlash(rel))
		regular := treetest.Write(t, dir, map[string]string{
			"mix.exs":      "defmodule Jason.MixProject do\n  def project, do: [app: :jason]\nend\n",
			"lib/jason.ex": "defmodule Jason do\n  def f, do: Decimal.new(1)\nend\n",
		})
		lang := NewLanguage()
		result := lang.GenerateRules(language.GenerateArgs{
			Config:       &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames},
			Dir:          dir,
			Rel:          rel,
			RegularFiles: regular,
		})
		if len(result.Gen) != 0 || common.MustAs[*elixirLang](lang).Failed() {
			t.Errorf("%s: gen = %s, want nothing", rel, summary(result))
		}
	}
	if common.InMixOutput(&config.Config{RepoRoot: t.TempDir()}, "deps/jason") {
		t.Error("deps/ without a sibling mix.exs must still generate")
	}
}

func TestGenerateReusesNamedApp(t *testing.T) {
	file := buildFile(t, `elixir_app(name = "core", app_name = "app", app_env = "[]")

elixir_test(name = "app_test_old", srcs = ["test/app_test.exs"])
`)
	lang := NewLanguage()
	result := generate(t, lang, "apps/app", file, appTree)
	if common.MustAs[*elixirLang](lang).Failed() {
		t.Fatal(errorsText(lang))
	}
	want := "elixir_app:core:lib/app.ex,elixir_test:app_test_old:test/app_test.exs+test/test_helper.exs"
	if got := summary(result); got != want || len(result.Empty) != 0 {
		t.Fatalf("rules = %s (empty %d), want %s", got, len(result.Empty), want)
	}
}

func TestGenerateRemovesOnlyOwnedRules(t *testing.T) {
	file := buildFile(t, `elixir_app(name = "old", srcs = ["lib/old.ex"])

elixir_app(name = "gen", srcs = [":gen_src"])

elixir_test(name = "a_test", srcs = ["test/a_test.exs"])

elixir_test(name = "b_test", srcs = ["test/b_test.exs", "test/support/x.ex"])
`)
	lang := NewLanguage()
	result := generate(t, lang, "apps/app", file, appTree)
	var empty []string
	for _, r := range result.Empty {
		empty = append(empty, r.Kind()+":"+r.Name())
	}
	if got := strings.Join(empty, ","); got != "elixir_app:old,elixir_test:a_test" {
		t.Errorf("removed = %s", got)
	}
}

func TestGenerateFollowsSymlinkedLibAndTest(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, filepath.Join(root, "shared"), map[string]string{
		"lib/app.ex":           "defmodule App do\nend\n",
		"test/app_test.exs":    "defmodule AppTest do\n  use ExUnit.Case\nend\n",
		"test/test_helper.exs": "ExUnit.start()\n",
	})
	dir := filepath.Join(root, "packages", "web")
	regular := treetest.Write(t, dir, map[string]string{"mix.exs": "defmodule Web.MixProject do\n  def project, do: [app: :web]\nend\n"})
	treetest.Write(t, filepath.Join(root, "nested"), map[string]string{"router.ex": "defmodule Web.Router do\nend\n"})
	for _, name := range []string{"lib", "test"} {
		linktest.Link(t, filepath.Join("..", "..", "shared", name), filepath.Join(dir, name))
	}
	linktest.Link(t, filepath.Join("..", "..", "nested"), filepath.Join(root, "shared", "lib", "web"))
	linktest.Link(t, ".", filepath.Join(root, "shared", "lib", "loop"))
	file := buildFile(t, `elixir_app(name = "web")
`)
	lang := NewLanguage()
	result := lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames},
		Dir:          dir,
		Rel:          "packages/web",
		File:         file,
		RegularFiles: regular,
	})
	if common.MustAs[*elixirLang](lang).Failed() {
		t.Fatal(errorsText(lang))
	}
	want := "elixir_app:web:lib/app.ex+lib/web/router.ex,elixir_test:web_test:test/app_test.exs+test/test_helper.exs"
	if got := summary(result); got != want || len(result.Empty) != 0 {
		t.Fatalf("rules = %s (empty %d), want %s", got, len(result.Empty), want)
	}
}

func TestGenerateFailsOnUnnamedApp(t *testing.T) {
	file := buildFile(t, "elixir_app(app_name = \"app\")\n")
	lang := NewLanguage()
	result := generate(t, lang, "apps/app", file, appTree)
	if len(result.Gen) != 0 {
		t.Fatalf("generated %s, want none", summary(result))
	}
	if msg := errorsText(lang); !strings.Contains(msg, "unnamed elixir_app") || !strings.Contains(msg, unnamedHint) {
		t.Errorf("errors = %q", msg)
	}
}

func TestGenerateUmbrellaRootIsEmpty(t *testing.T) {
	tree := map[string]string{
		"mix.exs":         "defmodule U.MixProject do\n  def project, do: [apps_path: \"apps\"]\nend\n",
		"apps/a/mix.exs":  "defmodule A.MixProject do\n  def project, do: [app: :a]\nend\n",
		"apps/a/lib/a.ex": "defmodule A do\nend\n",
	}
	if result := generate(t, NewLanguage(), "", nil, tree); len(result.Gen) != 0 {
		t.Fatalf("generated %s, want none", summary(result))
	}
}

func TestGenerateRequiresLiteralApp(t *testing.T) {
	tree := map[string]string{
		"mix.exs":  "defmodule A.MixProject do\n  def project, do: [app: @app]\nend\n",
		"lib/a.ex": "defmodule A do\nend\n",
	}
	lang := NewLanguage()
	generate(t, lang, "a", nil, tree)
	if msg := errorsText(lang); !strings.Contains(msg, "no literal app: atom") {
		t.Errorf("errors = %q", msg)
	}
}

func TestImports(t *testing.T) {
	dir := t.TempDir()
	treetest.Write(t, dir, map[string]string{
		"lib/a.ex": "defmodule A do\n  defmodule B do\n  end\nend\n",
		"lib/c.ex": "defmodule A do\nend\ndefmodule C do\nend\n",
	})
	f := rule.EmptyFile(filepath.Join(dir, "BUILD.bazel"), "pkg")
	app := rule.NewRule(AppKind, "pkg")
	app.SetAttr("srcs", []string{"lib/a.ex", "lib/c.ex", ":gen"})
	var got []string
	for _, spec := range NewLanguage().Imports(nil, app, f) {
		got = append(got, spec.Imp)
	}
	if strings.Join(got, ",") != "A,A.B,C,app:pkg" {
		t.Errorf("imports = %v", got)
	}
	unnamed := rule.NewRule(AppKind, "")
	unnamed.SetAttr("srcs", []string{"lib/a.ex"})
	if specs := NewLanguage().Imports(nil, unnamed, f); len(specs) != 0 {
		t.Errorf("unnamed imports = %v, want none", specs)
	}
}

func TestResolvePrefixAndStdlib(t *testing.T) {
	lang := common.MustAs[*elixirLang](NewLanguage())
	f := fixture.DirectivesFile(t, "# gazelle:resolve elixir Jason @hex//jason\n")
	cfg := fixture.ResolverConfig(t, f.Directives)
	lang.Configure(cfg, "", f)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	index.Finish()
	app := rule.NewRule(AppKind, "app")
	lang.Resolve(cfg, index, nil, app, common.WrapImportSet([]string{"GenServer", "Jason.Encoder", "String.Chars"}), label.New("", "app", "app"))
	if got := strings.Join(app.AttrStrings("deps"), ","); got != "@hex//jason" || lang.Failed() {
		t.Fatalf("deps = %s (failed=%v)", got, lang.Failed())
	}
	lang.Resolve(cfg, index, nil, rule.NewRule(AppKind, "app"), common.WrapImportSet([]string{"String.Utils"}), label.New("", "app", "app"))
	if msg := errorsText(lang); !strings.Contains(msg, `unresolved import "String.Utils"`) || !strings.Contains(msg, UnresolvedHint) || !strings.Contains(msg, `add "# gazelle:dx_ignore_import elixir String.Utils" to app/BUILD.bazel`) {
		t.Errorf("errors = %q", msg)
	}
}

func TestOnlyCalledModulesMustResolve(t *testing.T) {
	const value, call = "value", "call"
	for name, tc := range map[string]struct{ kind, src string }{
		"argument":              {value, "def f, do: plug(%s)"},
		"tuple":                 {value, "def f, do: {%s, []}"},
		"module attribute":      {value, "@default %s"},
		"keyword value":         {value, "def f, do: [to: %s]"},
		"rescued exception":     {value, "def f do\n  g()\nrescue\n  %s -> nil\nend"},
		"aliased value":         {value, "alias %s, as: Short\ndef f, do: Short"},
		"implementation target": {value, "defimpl Local, for: %s do\nend"},
		"one of many targets":   {value, "defimpl Local, for: [Any, %s] do\nend"},
		"call":                  {call, "def f, do: %s.run()"},
		"capture":               {call, "def f, do: &%s.run/1"},
		"struct":                {call, "def f, do: %%%s{}"},
		"import":                {call, "import %s"},
		"require":               {call, "require %s"},
		"use":                   {call, "use %s"},
		"behaviour":             {call, "@behaviour %s"},
		"derived protocol":      {call, "@derive [Inspect, {%s, only: [:id]}]\ndefstruct [:id]"},
		"raised exception":      {call, "def f, do: raise(%s, message: \"no\")"},
		"delegate":              {call, "defdelegate run(x), to: %s"},
		"implemented protocol":  {call, "defimpl %s, for: Any do\nend"},
		"value and call":        {call, "def f, do: {%[1]s, %[1]s.run()}"},
	} {
		t.Run(name, func(t *testing.T) {
			for module, want := range map[string]struct{ deps, failure string }{
				"Known.Mod": {deps: "@hex//known"},
				"Typo.Mod":  {failure: `unresolved import "Typo.Mod"`},
				"Twice.Mod": {failure: `ambiguous import "Twice.Mod" resolves to [//p, //q]`},
			} {
				if tc.kind == value && module == "Typo.Mod" {
					want.failure = ""
				}
				lang := common.MustAs[*elixirLang](NewLanguage())
				f := fixture.DirectivesFile(t, "# gazelle:resolve elixir Known @hex//known\n")
				cfg := fixture.ResolverConfig(t, f.Directives)
				lang.Configure(cfg, "", f)
				cfg.RepoRoot = t.TempDir()
				index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
				for _, pkg := range []string{"p", "q"} {
					fixture.Write(t, cfg.RepoRoot, pkg+"/lib/twice.ex", "defmodule Twice.Mod do\nend\n")
					provider := rule.NewRule(AppKind, pkg)
					provider.SetAttr("srcs", []string{"lib/twice.ex"})
					index.AddRule(cfg, provider, rule.EmptyFile(filepath.Join(cfg.RepoRoot, pkg, "BUILD.bazel"), pkg))
				}
				index.Finish()
				result := generate(t, lang, "app", nil, map[string]string{
					"mix.exs":    "defmodule App.MixProject do\n  def project, do: [app: :app]\nend\n",
					"lib/app.ex": "defprotocol Local do\nend\ndefmodule App do\n" + fmt.Sprintf(tc.src, module) + "\nend\n",
				})
				if len(result.Gen) != 1 {
					t.Fatalf("%s: rules = %s", module, summary(result))
				}
				app := result.Gen[0]
				lang.Resolve(cfg, index, nil, app, result.Imports[0], label.New("", "app", "app"))
				if got := strings.Join(app.AttrStrings("deps"), ","); got != want.deps {
					t.Errorf("%s: deps = %q, want %q", module, got, want.deps)
				}
				if got := errorsText(lang); (got == "") != (want.failure == "") || !strings.Contains(got, want.failure) {
					t.Errorf("%s: errors = %q, want %q", module, got, want.failure)
				}
			}
		})
	}
}

func TestImportsReportUnreadableSource(t *testing.T) {
	fixture.CheckUnreadableSource(t, NewLanguage, AppKind, "srcs", "lib/a.ex")
}

func escriptTree(manifest string) map[string]string {
	return map[string]string{"mix.exs": manifest, "lib/tally/cli.ex": "defmodule Tally.CLI do\n  def main(_), do: :ok\nend\n"}
}

func TestGenerateEscript(t *testing.T) {
	for name, manifest := range map[string]string{
		"inline":   "defmodule T do\n  def project, do: [app: :tally, escript: [main_module: Tally.CLI]]\nend\n",
		"function": "defmodule T do\n  def project, do: [app: :tally, escript: escript()]\n  defp escript, do: [main_module: Elixir.Tally.CLI]\nend\n",
	} {
		t.Run(name, func(t *testing.T) {
			lang := NewLanguage()
			result := generate(t, lang, "tally", nil, escriptTree(manifest))
			if common.MustAs[*elixirLang](lang).Failed() {
				t.Fatal(errorsText(lang))
			}
			if got, want := summary(result), "elixir_app:tally:lib/tally/cli.ex,elixir_escript_archive:tally_cli:"; got != want {
				t.Fatalf("rules = %s, want %s", got, want)
			}
			if app, main := result.Gen[1].AttrString("app"), result.Gen[1].AttrString("main_module"); app != ":tally" || main != "Tally.CLI" {
				t.Errorf("app = %q, main_module = %q", app, main)
			}
		})
	}
}

func TestGenerateKeepsHandwrittenEscript(t *testing.T) {
	manifest := "defmodule T do\n  def project, do: [app: :tally, escript: [main_module: Tally.CLI]]\nend\n"
	file := buildFile(t, `elixir_escript_archive(name = "run", app = ":tally", main_module = "Tally.CLI")`)
	result := generate(t, NewLanguage(), "tally", file, escriptTree(manifest))
	if got, want := summary(result), "elixir_app:tally:lib/tally/cli.ex"; got != want || len(result.Empty) != 0 {
		t.Fatalf("rules = %s, empty = %d, want only the app", got, len(result.Empty))
	}
}

func TestEscriptLeavesWithItsApp(t *testing.T) {
	manifest := "defmodule T do\n  def project, do: [app: :tally]\nend\n"
	file := buildFile(t, `elixir_app(name = "tally", srcs = ["lib/tally/cli.ex"])

elixir_escript_archive(name = "tally_cli", app = ":tally", main_module = "Tally.CLI")
`)
	kept := generate(t, NewLanguage(), "tally", file, escriptTree(manifest))
	if len(kept.Empty) != 0 {
		t.Errorf("empty = %d while the app stays, want none", len(kept.Empty))
	}
	gone := generate(t, NewLanguage(), "tally", file, map[string]string{"mix.exs": manifest})
	var removed []string
	for _, r := range gone.Empty {
		removed = append(removed, r.Name())
	}
	if strings.Join(removed, ",") != "tally,tally_cli" {
		t.Errorf("removed = %v, want the app and its escript", removed)
	}
}

func TestGenerateServer(t *testing.T) {
	const (
		manifest = "defmodule T do\n  def project, do: [app: :shop]\n  def application, do: [mod: {Shop.Application, []}]\nend\n"
		endpoint = "defmodule Shop.Endpoint do\n  use Phoenix.Endpoint, otp_app: :shop\nend\n"
		app      = "elixir_app(name = \"shop\", srcs = [\"lib/shop.ex\"])\n\n"
	)
	for name, tc := range map[string]struct {
		build string
		files map[string]string
		want  string
	}{
		"plain app":                 {want: `server app=":shop"`},
		"no application module":     {files: map[string]string{"mix.exs": "defmodule T do\n  def project, do: [app: :shop]\nend\n"}},
		"runtime configuration":     {files: map[string]string{"config/runtime.exs": "import Config\n"}, want: `server app=":shop" runtime_config="config/runtime.exs"`},
		"phoenix endpoint":          {files: map[string]string{"lib/endpoint.ex": endpoint}, want: `server app=":shop" env={"PHX_SERVER":"true"}`},
		"the file server.js exists": {files: map[string]string{"server.js": ""}, want: `shop_server app=":shop"`},
		"another rule has the name": {build: app + `filegroup(name = "server")`, want: `shop_server app=":shop"`},
		"another program starts it": {build: app + `elixir_binary(name = "run", app = ":shop")`},
		"written environment":       {build: app + `elixir_binary(name = "server", app = ":shop", env = {"PORT": "1"})`, files: map[string]string{"lib/endpoint.ex": endpoint}, want: `server app=":shop"`},
		"written configuration": {
			build: app + `elixir_binary(name = "server", app = ":shop", runtime_config = "//config:prod.exs")`,
			files: map[string]string{"config/runtime.exs": "import Config\n"}, want: `server app=":shop" runtime_config="//config:prod.exs"`,
		},
	} {
		t.Run(name, func(t *testing.T) {
			files := map[string]string{"mix.exs": manifest, "lib/shop.ex": "defmodule Shop do\nend\n"}
			maps.Copy(files, tc.files)
			lang := NewLanguage()
			result := generate(t, lang, "shop", buildFile(t, tc.build), files)
			if common.MustAs[*elixirLang](lang).Failed() {
				t.Fatal(errorsText(lang))
			}
			got := ""
			for _, r := range result.Gen {
				if r.Kind() != BinaryKind {
					continue
				}
				got = r.Name()
				for _, key := range r.AttrKeys() {
					if key != "name" {
						got += " " + key + "=" + strings.Join(strings.Fields(build.FormatString(r.Attr(key))), "")
					}
				}
			}
			if got = strings.ReplaceAll(got, ",}", "}"); got != tc.want {
				t.Errorf("server = %s, want %s", got, tc.want)
			}
		})
	}
}

func TestServerLeavesWithItsApp(t *testing.T) {
	manifest := "defmodule T do\n  def project, do: [app: :shop]\n  def application, do: [mod: {Shop, []}]\nend\n"
	file := buildFile(t, `elixir_app(name = "shop", srcs = ["lib/shop.ex"])

elixir_binary(name = "server", app = ":shop", env = {"PHX_SERVER": "true"}, runtime_config = "config/runtime.exs")
`)
	var removed []string
	for _, r := range generate(t, NewLanguage(), "shop", file, map[string]string{"mix.exs": manifest}).Empty {
		removed = append(removed, r.Name())
	}
	if strings.Join(removed, ",") != "shop,server" {
		t.Errorf("removed = %v, want the app and its server", removed)
	}
}

func TestDeletedTestFixtureLeavesNoStaleData(t *testing.T) {
	fixture.RerunAt(t, NewLanguage, "apps/app", "",
		fixture.Step{Write: map[string]string{
			"mix.exs":                 "defmodule App.MixProject do\n  use Mix.Project\n\n  def project, do: [app: :app, version: \"0.1.0\"]\nend\n",
			"lib/app.ex":              "defmodule App do\nend\n",
			"test/app_test.exs":       "defmodule AppTest do\n  use ExUnit.Case\nend\n",
			"test/test_helper.exs":    "ExUnit.start()\n",
			"test/fixtures/hello.txt": "hello\n",
		}, Want: map[string]string{"app_test.data": `["test/fixtures/hello.txt"]`}},
		fixture.Step{Remove: []string{"test/fixtures/hello.txt"}, Want: map[string]string{"app_test": TestKind, "app_test.data": ""}},
	)
}
