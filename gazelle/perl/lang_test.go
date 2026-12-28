package perl

import (
	"context"
	"io/fs"
	"maps"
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
		"pkg/demo/Demo.pm":                "use Demo::Sub;\n",
		"pkg/demo/lib/Demo/Sub.pm":        "use Text::CSV;\nuse strict;\n",
		"pkg/demo/t/sub.t":                "use Test::More;\nuse Demo::Sub;\n",
		"pkg/demo/lib/Demo/BUILD/a.txt":   "",
		"pkg/demo/lib/Nested/BUILD.bazel": "",
		"pkg/demo/lib/Nested/Own.pm":      "1;\n",
		"pkg/demo/bin/run.pl":             "use Demo;\n",
	}, []string{"Demo.pm", "notes.txt"})
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	lib, test := result.Gen[0], result.Gen[1]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Errorf("library = %s(%s), want perl_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "Demo.pm,lib/Demo/Sub.pm" {
		t.Errorf("library srcs = %q", got)
	}
	if test.Kind() != TestKind || test.Name() != "sub_test" {
		t.Errorf("test = %s(%s), want perl_test(sub_test)", test.Kind(), test.Name())
	}
	libImports := common.MustAs[common.ImportSet](result.Imports[0]).Names
	if !reflect.DeepEqual(libImports, []string{"Demo::Sub", "Text::CSV", "strict"}) {
		t.Errorf("library imports = %v", libImports)
	}
}

func TestGenerateSkipsDirectoriesOwnedByParent(t *testing.T) {
	files := map[string]string{
		"pkg/lib/Acme/Widget.pm": "1;\n",
		"pkg/t/x.t":              "1;\n",
	}
	for _, rel := range []string{"pkg/lib", "pkg/lib/Acme", "pkg/t"} {
		result := fixture.GenerateAt(t, NewLanguage(), rel, files, []string{"Widget.pm"})
		if len(result.Gen) != 0 || len(result.Empty) != 0 {
			t.Errorf("%s generated %d rules, want none", rel, len(result.Gen))
		}
	}
}

func TestGenerateNestedPackageOwnsItsModules(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "pkg/lib/Acme", map[string]string{
		"pkg/lib/Acme/BUILD.bazel": "",
		"pkg/lib/Acme/Widget.pm":   "1;\n",
	}, []string{"BUILD.bazel", "Widget.pm"})
	if len(result.Gen) != 1 || result.Gen[0].Name() != "Acme" {
		t.Fatalf("generated %v, want perl_library(Acme)", result.Gen)
	}
}

func TestRunsAgainAfterProgramsChange(t *testing.T) {
	type files = map[string]string
	const perl, shell = "#!/usr/bin/env perl\nprint 1;\n", "#!/bin/sh\necho 1\n"
	binary := func(name, attrs string) string { return "perl_binary(\n    name = \"" + name + "\",\n" + attrs + ")\n" }
	for _, tc := range []struct {
		name, rel, build string
		steps            []fixture.Step
	}{
		{
			name: "a written binary named after its folder stays beside tests", rel: "demo",
			build: binary("demo", "    srcs = [\"run.pl\"],\n"),
			steps: []fixture.Step{{Write: files{"run.pl": "print 1;\n", "t/x.t": "1;\n"}, Want: files{"demo.srcs": `["run.pl"]`, "run_bin": ""}}},
		},
		{
			name: "a file that turns into a shell script keeps its binary until it goes", rel: "bin",
			steps: []fixture.Step{
				{Write: files{"tool": perl}, Want: files{"tool_bin.srcs": `["tool"]`}},
				{Write: files{"tool": shell}, Want: files{"tool_bin.srcs": `["tool"]`}},
				{Remove: []string{"tool"}, Want: files{"tool_bin": ""}},
			},
		},
		{
			name: "a written binary of a shell script stays", rel: "bin",
			build: binary("tool_bin", "    srcs = [\"tool\"],\n"),
			steps: []fixture.Step{{Write: files{"tool": shell}, Want: files{"tool_bin.srcs": `["tool"]`}}},
		},
		{
			name: "a written binary of a script without an interpreter line stays", rel: "script",
			build: binary("tool_bin", "    srcs = [\"tool\"],\n    deps = [\"//lib:demo\"],\n"),
			steps: []fixture.Step{{Write: files{"tool": "print 1;\n"}, Want: files{"tool_bin.srcs": `["tool"]`, "tool_bin.deps": `["//lib:demo"]`}}},
		},
		{
			name: "a changed binary outlives a file that turns into a shell script", rel: "bin",
			build: binary("tool_bin", "    srcs = [\"tool\"],\n    args = [\"--fast\"],\n"),
			steps: []fixture.Step{{Write: files{"tool": shell}, Want: files{"tool_bin.srcs": `["tool"]`}}},
		},
		{
			name: "another program takes the name of a program that goes", rel: "bin",
			steps: []fixture.Step{
				{Write: files{"app": perl}, Want: files{"app_bin.srcs": `["app"]`}},
				{Write: files{"app": shell, "app.pl": perl}, Want: files{"app_bin.srcs": `["app"]`}},
				{Remove: []string{"app"}, Want: files{"app_bin.srcs": `["app.pl"]`}},
			},
		},
		{
			name: "a renamed binary stays until its program goes", rel: "demo",
			steps: []fixture.Step{
				{Write: files{"serve.pl": perl}, Want: files{"serve_bin.srcs": `["serve.pl"]`}},
				{Replace: "serve_bin", New: "server", Want: files{"server.srcs": `["serve.pl"]`, "serve_bin": ""}},
				{Remove: []string{"serve.pl"}, Want: files{"server": ""}},
			},
		},
		{
			name: "a changed binary with other sources outlives its main file", rel: "demo",
			build: binary("srv", "    srcs = [\n        \"srv.pl\",\n        \"helper.pl\",\n    ],\n    args = [\"--port=1\"],\n    main = \"srv.pl\",\n"),
			steps: []fixture.Step{
				{Write: files{"srv.pl": perl, "helper.pl": perl}, Want: files{"srv.main": `"srv.pl"`, "srv_bin": "", "helper_bin": ""}},
				{
					Remove: []string{"srv.pl"}, Want: files{"srv.main": `"srv.pl"`, "srv.args": `["--port=1"]`},
					Broken: []string{"perl_binary \"srv\" in demo/BUILD.bazel is broken: main file demo/srv.pl does not exist; fix or delete the target"},
				},
			},
		},
		{
			name: "a deleted binary names the deps that no program has", rel: "demo",
			build: binary("server", "    srcs = [\"srv.pl\"],\n    deps = [\"//lib:cfg\"],\n"),
			steps: []fixture.Step{
				{Write: files{"srv.pl": perl}, Want: files{"server.deps": `["//lib:cfg"]`, "srv_bin": ""}},
				{
					Write: files{"web.pl": perl}, Remove: []string{"srv.pl"}, Want: files{"server": "", "web_bin.srcs": `["web.pl"]`},
					Lost: []string{"perl_binary \"server\" is deleted from demo/BUILD.bazel, and no program generated there has its deps //lib:cfg; add them to the new target if it needs them"},
				},
			},
		},
		{
			name: "a binary for a script in another folder stays", rel: "demo",
			build: binary("tool_bin", "    srcs = [\"bin/tool\"],\n"),
			steps: []fixture.Step{{Write: files{"bin/tool": perl}, Want: files{"tool_bin.srcs": `["bin/tool"]`}}},
		},
	} {
		t.Run(tc.name, func(t *testing.T) { fixture.RerunAt(t, NewLanguage, tc.rel, tc.build, tc.steps...) })
	}
}

func TestGenerateReportsABinaryWithTheNameOfTheLibrary(t *testing.T) {
	l := common.MustAs[*perlLang](NewLanguage())
	l.Before(context.Background())
	args := fixture.Args(t, "demo", map[string]string{"demo/Demo.pm": "1;\n", "demo/run.pl": "print 1;\n"}, []string{"Demo.pm", "run.pl"})
	file, err := rule.LoadData("BUILD.bazel", "demo", []byte("perl_binary(\n    name = \"demo\",\n    srcs = [\"run.pl\"],\n)\n"))
	if err != nil {
		t.Fatal(err)
	}
	args.File = file
	result := l.GenerateRules(args)
	written := len(result.Gen) == 1 && result.Gen[0].Kind() == BinaryKind && slices.Equal(result.Gen[0].AttrStrings("srcs"), []string{"run.pl"})
	if !written || len(result.Empty) != 0 || !l.Failed() {
		t.Errorf("gen = %d empty = %d failed = %v, want a failure and only the binary as written", len(result.Gen), len(result.Empty), l.Failed())
	}
}

func TestGenerateReportsScriptsThatCannotBeRead(t *testing.T) {
	l := common.MustAs[*perlLang](NewLanguage())
	l.Before(context.Background())
	root := t.TempDir()
	result := l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "bin"), Rel: "bin", RegularFiles: []string{"app"}})
	if len(result.Gen) != 0 || !l.Failed() {
		t.Errorf("gen = %d failed = %v, want a failure and no rules", len(result.Gen), l.Failed())
	}
}

func TestImportsIndexModuleNames(t *testing.T) {
	lib := rule.NewRule(LibraryKind, "demo")
	lib.SetAttr("srcs", []string{"Demo.pm", "lib/Demo/Sub.pm", "notes.txt"})
	var got []string
	for _, spec := range NewLanguage().Imports(&config.Config{}, lib, nil) {
		got = append(got, spec.Imp)
	}
	if !reflect.DeepEqual(got, []string{"Demo", "Demo::Sub"}) {
		t.Errorf("imports = %v", got)
	}
	if specs := NewLanguage().Imports(&config.Config{}, rule.NewRule(TestKind, "x"), nil); specs != nil {
		t.Errorf("test imports = %v, want nil", specs)
	}
}

func resolveImports(t *testing.T, names []string) (*perlLang, *rule.Rule) {
	t.Helper()
	lang := common.MustAs[*perlLang](NewLanguage())
	lang.Before(context.Background())
	cfg := fixture.ResolverConfig(t, nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil })
	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet(names), label.New("", "app", "app"))
	return lang, r
}

func TestResolveSkipsCoreModules(t *testing.T) {
	lang, r := resolveImports(t, []string{"strict", "File::Spec", "Test::More"})
	if lang.Failed() {
		t.Fatalf("core imports were reported: %v", lang.Errors())
	}
	if deps := r.AttrStrings("deps"); len(deps) != 0 {
		t.Errorf("deps = %v, want none", deps)
	}
}

func TestResolveReportsCPANImportWithHint(t *testing.T) {
	lang, _ := resolveImports(t, []string{"Text::CSV"})
	errs := lang.Errors()
	if len(errs) != 1 || !strings.Contains(errs[0], "Text::CSV") || !strings.Contains(errs[0], "gazelle:resolve") {
		t.Errorf("errors = %v, want one unresolved Text::CSV with a resolve hint", errs)
	}
}

func TestGenerateSkipsFilesNamedLikeSourceTrees(t *testing.T) {
	cases := map[string]map[string]string{
		"lib": {"lib": "not a directory\n", "t/a.t": "1;\n"},
		"t":   {"lib/Foo/Bar.pm": "1;\n", "t": "not a directory\n"},
	}
	for name, files := range cases {
		l := common.MustAs[*perlLang](NewLanguage())
		l.Before(context.Background())
		root := t.TempDir()
		fixture.WriteAll(t, root, files)
		result := l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root})
		if len(result.Gen) != 1 || l.Failed() {
			t.Errorf("%s: gen = %d errors = %v, want one rule", name, len(result.Gen), l.Errors())
		}
	}
}

func TestGenerateReportsDirectoriesThatFailToRead(t *testing.T) {
	real := dirFS
	t.Cleanup(func() { dirFS = real })
	for _, locked := range []string{"lib", "lib/Foo", "t"} {
		l := common.MustAs[*perlLang](NewLanguage())
		l.Before(context.Background())
		root := t.TempDir()
		fixture.WriteAll(t, root, map[string]string{"lib/Foo/Bar.pm": "1;\n", "t/a.t": "1;\n"})
		dirFS = func(dir string) fs.FS { return fixture.FailReadDir(real(dir), locked) }
		result := l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root})
		if len(result.Gen) != 0 || !l.Failed() {
			t.Errorf("%s: gen = %d failed = %v, want a failure and no rules", locked, len(result.Gen), l.Failed())
		}
	}
}

func TestGenerateMissingTestDirectoryIsClean(t *testing.T) {
	l := common.MustAs[*perlLang](NewLanguage())
	l.Before(context.Background())
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{"lib/Foo.pm": "1;\n"})
	result := l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root})
	if len(result.Gen) != 1 || l.Failed() {
		t.Errorf("gen = %d failed = %v, want one rule", len(result.Gen), l.Failed())
	}
}

func TestGenerateKeepsHandwrittenTestsWithoutSources(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte(`perl_test(name = "bench_report_test", srcs = ["sum_bench.pl"])`))
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{"pkg/sum_bench.pl": "x\n"})
	result := NewLanguage().GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg", File: file, RegularFiles: []string{"sum_bench.pl"}})
	if len(result.Empty) != 0 {
		t.Errorf("empty = %v, want none", result.Empty)
	}
}

func TestGenerateLeavesModulesAnotherLibraryOwns(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte(`perl_library(name = "lint_dirty", srcs = ["lib/LintDirty.pm"])`))
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{
		"pkg/lib/Greet.pm":     "1;\n",
		"pkg/lib/LintDirty.pm": "1;\n",
	})
	result := NewLanguage().GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg", File: file})
	for _, r := range result.Gen {
		if r.Name() == "pkg" {
			if got := strings.Join(r.AttrStrings("srcs"), ","); got != "lib/Greet.pm" {
				t.Errorf("library srcs = %q, want lib/Greet.pm", got)
			}
			return
		}
	}
	t.Fatalf("no pkg library in %v", result.Gen)
}

func TestGenerateFollowsSymlinkedLibDirectoriesOnce(t *testing.T) {
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{
		"shared/Acme/Widget.pm": "1;\n",
		"pkg/lib/Top.pm":        "1;\n",
	})
	lib := filepath.Join(root, "pkg", "lib")
	linktest.Link(t, filepath.Join("..", "..", "shared", "Acme"), filepath.Join(lib, "Acme"))
	linktest.Link(t, ".", filepath.Join(lib, "Loop"))
	l := common.MustAs[*perlLang](NewLanguage())
	l.Before(context.Background())
	result := l.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg"})
	if l.Failed() {
		t.Fatalf("errors = %v", l.Errors())
	}
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want one perl_library", len(result.Gen))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "lib/Acme/Widget.pm,lib/Top.pm" {
		t.Errorf("library srcs = %q, want lib/Acme/Widget.pm,lib/Top.pm", got)
	}
}

func TestLibraryListsTheFilesBesideItsModules(t *testing.T) {
	type files = map[string]string
	library := func(attrs string) string {
		return "perl_library(\n    name = \"demo\",\n    srcs = [\"lib/Demo.pm\"],\n" + attrs + ")\n"
	}
	for _, tc := range []struct {
		name, rel, build string
		steps            []fixture.Step
	}{
		{
			name: "files below lib come and go", rel: "demo",
			steps: []fixture.Step{
				{
					Write: files{"lib/Demo.pm": "1;\n", "lib/Demo/words.txt": "a\n", "lib/unicore/Name.pl": "1;\n", "lib/.hidden": "", "lib/.cache/a": "", "notes.txt": "", "share/a.txt": ""},
					Want:  files{"demo.srcs": `["lib/Demo.pm"]`, "demo.data": `["lib/Demo/words.txt","lib/unicore/Name.pl"]`},
				},
				{Write: files{"lib/Demo/more.txt": ""}, Remove: []string{"lib/Demo/words.txt"}, Want: files{"demo.data": `["lib/Demo/more.txt","lib/unicore/Name.pl"]`}},
				{Remove: []string{"lib/Demo.pm"}, Want: files{"demo": ""}},
			},
		},
		{
			name: "written entries stay", rel: "demo",
			build: library("    data = [\n        \"share/a.txt\",\n        \"//other:files\",\n    ],\n"),
			steps: []fixture.Step{{
				Write: files{"lib/Demo.pm": "1;\n", "lib/b.txt": "", "share/a.txt": ""},
				Want:  files{"demo.data": `["lib/b.txt","share/a.txt","//other:files"]`},
			}},
		},
		{
			name: "a written glob stays", rel: "demo",
			build: library("    data = glob([\"lib/**/*.txt\"]),\n"),
			steps: []fixture.Step{{Write: files{"lib/Demo.pm": "1;\n", "lib/b.txt": ""}, Want: files{"demo.data": `glob(["lib/**/*.txt"])`}}},
		},
		{
			name: "files of a filegroup or another library stay out", rel: "demo",
			build: "filegroup(\n    name = \"words\",\n    srcs = [\"lib/words.txt\"],\n)\n\nperl_library(\n    name = \"extra\",\n    srcs = [\"lib/Extra.pm\"],\n    data = [\"lib/extra.txt\"],\n)\n",
			steps: []fixture.Step{{
				Write: files{"lib/Demo.pm": "1;\n", "lib/Extra.pm": "1;\n", "lib/words.txt": "", "lib/extra.txt": "", "lib/own.txt": ""},
				Want:  files{"demo.data": `["lib/own.txt"]`, "extra.data": `["lib/extra.txt"]`},
			}},
		},
		{
			name: "files of a test stay in the library too", rel: "demo",
			build: "perl_test(\n    name = \"a_test\",\n    srcs = [\"t/a.t\"],\n    data = [\"lib/words.txt\"],\n)\n",
			steps: []fixture.Step{{Write: files{"lib/Demo.pm": "1;\n", "lib/words.txt": "", "t/a.t": "1;\n"}, Want: files{"demo.data": `["lib/words.txt"]`}}},
		},
		{
			name: "templates and public files of a web app are data", rel: "demo",
			steps: []fixture.Step{{
				Write: files{"lib/Demo.pm": "1;\n", "templates/a.html.ep": "", "public/css/a.txt": "", "other/b.txt": ""},
				Want:  files{"demo.data": `["public/css/a.txt","templates/a.html.ep"]`},
			}},
		},
		{
			name: "views and settings of a Dancer2 app are data", rel: "demo",
			build: "# gazelle:dx_ignore_import perl Dancer2\n",
			steps: []fixture.Step{{
				Write: files{"lib/Demo.pm": "use Dancer2;\n1;\n", "lib/Demo/Api.pm": "use Dancer2;\n1;\n", "views/index.tt": "", "views/layouts/main.tt": "", "environments/production.yml": "", "config.yml": "", "other.yml": ""},
				Want:  files{"demo.data": `["config.yml","environments/production.yml","views/index.tt","views/layouts/main.tt"]`},
			}},
		},
		{
			name: "the settings of a Mojolicious app are data", rel: "demo",
			build: "# gazelle:dx_ignore_import perl Mojo::Base\n# gazelle:dx_ignore_import perl Mojolicious\n",
			steps: []fixture.Step{{
				Write: files{"lib/ShopApp.pm": "use Mojo::Base 'Mojolicious';\nsub startup { shift->plugin('NotYAMLConfig') }\n1;\n", "shop_app.yml": "", "config.yml": ""},
				Want:  files{"demo.data": `["shop_app.yml"]`},
			}},
		},
		{
			name: "files leave when their folder becomes a package", rel: "demo",
			steps: []fixture.Step{
				{Write: files{"lib/Demo.pm": "1;\n", "lib/res/a.txt": "", "lib/b.txt": ""}, Want: files{"demo.data": `["lib/b.txt","lib/res/a.txt"]`}},
				{Write: files{"lib/res/BUILD.bazel": ""}, Want: files{"demo.data": `["lib/b.txt"]`}},
			},
		},
		{
			name: "ignored files stay out", rel: "demo",
			steps: []fixture.Step{{Write: files{".gitignore": "*.so\n", "lib/Demo.pm": "1;\n", "lib/auto/demo.so": ""}, Want: files{"demo.srcs": `["lib/Demo.pm"]`, "demo.data": ""}}},
		},
		{
			name: "a package below lib lists its own files", rel: "lib/demo",
			steps: []fixture.Step{{
				Write: files{"Demo.pm": "1;\n", "words.txt": "", "res/a.txt": "", "run.pl": "1;\n"},
				Want:  files{"demo.srcs": `["Demo.pm"]`, "demo.data": `["res/a.txt","words.txt"]`, "run_bin.srcs": `["run.pl"]`},
			}},
		},
	} {
		t.Run(tc.name, func(t *testing.T) { fixture.RerunAt(t, NewLanguage, tc.rel, tc.build, tc.steps...) })
	}
}

func TestTestsBelowFoldersShareASupportLibrary(t *testing.T) {
	type files = map[string]string
	for _, tc := range []struct {
		name, rel, build string
		steps            []fixture.Step
	}{
		{
			name: "helpers and data come and go", rel: "demo",
			steps: []fixture.Step{
				{
					Write: files{"lib/Demo.pm": "1;\n", "t/a.t": "use Demo;\n", "t/web/b.t": "1;\n"},
					Want:  files{"web_b_test.srcs": `["t/web/b.t"]`, "demo_test_support": ""},
				},
				{
					Write: files{"t/web/lib/My/Helper.pm": "use Demo;\nuse My::Other;\n", "t/web/lib/My/Other.pm": "1;\n", "t/web/b.t": "use My::Helper;\n", "t/web/certs/a.pem": ""},
					Want: files{
						"demo.data": "", "demo_test_support.srcs": `["t/web/lib/My/Helper.pm","t/web/lib/My/Other.pm"]`,
						"demo_test_support.data": `["t/web/certs/a.pem"]`, "demo_test_support.includes": `[".","t/web/lib"]`, "demo_test_support.testonly": "True",
					},
				},
				{
					Remove: []string{"t/web/lib/My/Helper.pm", "t/web/lib/My/Other.pm"}, Write: files{"t/web/b.t": "1;\n"},
					Want: files{"demo_test_support.srcs": "", "demo_test_support.includes": "", "demo_test_support.data": `["t/web/certs/a.pem"]`},
				},
				{Remove: []string{"t/web/certs/a.pem"}, Want: files{"demo_test_support": ""}},
			},
		},
		{
			name: "a folder that is a package keeps its tests", rel: "demo",
			steps: []fixture.Step{{
				Write: files{"t/a.t": "1;\n", "t/own/BUILD.bazel": "", "t/own/b.t": "1;\n", "t/own/words.txt": ""},
				Want:  files{"a_test.srcs": `["t/a.t"]`, "own_b_test": "", "demo_test_support": ""},
			}},
		},
		{
			name: "a written helper library keeps its modules", rel: "demo",
			build: "perl_library(\n    name = \"helpers\",\n    srcs = [\"t/lib/Helper.pm\"],\n    includes = [\"t/lib\"],\n)\n",
			steps: []fixture.Step{{
				Write: files{"t/lib/Helper.pm": "1;\n", "t/a.t": "use Helper;\n"},
				Want:  files{"helpers.includes": `["t/lib"]`, "demo_test_support": ""},
			}},
		},
		{
			name: "written includes stay", rel: "demo",
			build: "perl_library(\n    name = \"demo\",\n    srcs = [\"lib/Demo.pm\"],\n    includes = [\"share\"],\n)\n\n" +
				"perl_library(\n    name = \"demo_test_support\",\n    srcs = [\"t/lib/Helper.pm\"],\n    includes = [\n        \"share\",\n        \"t/old\",\n    ],\n)\n",
			steps: []fixture.Step{{
				Write: files{"lib/Demo.pm": "1;\n", "t/lib/Helper.pm": "1;\n", "t/a.t": "1;\n"},
				Want:  files{"demo.includes": `["share"]`, "demo_test_support.includes": `[".","share","t/lib"]`, "demo_test_support.testonly": ""},
			}},
		},
		{
			name: "a package below lib keeps test files out of its library", rel: "lib/demo",
			steps: []fixture.Step{{
				Write: files{"Demo.pm": "1;\n", "t/a.t": "1;\n", "t/words.txt": ""},
				Want:  files{"demo.data": "", "demo_test_support.data": `["t/words.txt"]`},
			}},
		},
	} {
		t.Run(tc.name, func(t *testing.T) { fixture.RerunAt(t, NewLanguage, tc.rel, tc.build, tc.steps...) })
	}
}

func TestTestsImportNoHelperByName(t *testing.T) {
	type files = map[string]string
	for _, tc := range []struct {
		name, test string
		files      files
		want       []string
	}{
		{"no helpers", "use Near;\n", nil, []string{"Near"}},
		{"every path to a helper", "use t::Near;\nuse Near;\nuse Beside;\nuse web::Beside;\n", files{"demo/t/Near.pm": "1;\n", "demo/t/web/Beside.pm": "1;\n"}, []string{":demo_test_support"}},
		{"a helper below lib", "use My::JSON;\nuse JSON;\n", files{"demo/t/lib/My/JSON.pm": "1;\n"}, []string{"JSON", ":demo_test_support"}},
		{"a module of the package", "use Demo;\n", files{"demo/lib/Demo.pm": "1;\n", "demo/t/lib/Demo.pm": "1;\n"}, []string{"Demo", ":demo_test_support"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			all := files{"demo/t/web/a.t": tc.test}
			maps.Copy(all, tc.files)
			result := fixture.GenerateAt(t, NewLanguage(), "demo", all, nil)
			i := slices.IndexFunc(result.Gen, func(r *rule.Rule) bool { return r.Name() == "web_a_test" })
			if i < 0 {
				t.Fatal("no web_a_test")
			}
			slices.Sort(tc.want)
			if got := common.MustAs[common.ImportSet](result.Imports[i]).Names; !slices.Equal(got, tc.want) {
				t.Errorf("imports = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestLibraryLeavesOutFilesBazelCannotName(t *testing.T) {
	common.TakeSkippedFiles()
	result := fixture.GenerateAt(t, NewLanguage(), "lib/demo", map[string]string{"lib/demo/BUILD.bazel": "", "lib/demo/Demo.pm": "1;\n", "lib/demo/@a.txt": "", "lib/demo/ok.txt": ""}, []string{"@a.txt", "Demo.pm", "ok.txt"})
	if got := result.Gen[0].AttrStrings("data"); !slices.Equal(got, []string{"ok.txt"}) {
		t.Errorf("data = %q, want only ok.txt", got)
	}
	notices := common.TakeSkippedFiles()
	if len(notices) != 1 || notices[0].Path != "lib/demo/@a.txt" {
		t.Errorf("notices = %v, want one for lib/demo/@a.txt", notices)
	}
}

func TestResolveMapsRunfilesModule(t *testing.T) {
	for repo, apparentName := range fixture.RulesDxNames() {
		for _, tc := range []struct{ directives, want string }{
			{"", "@" + repo + "//perl:runfiles"},
			{"# gazelle:resolve perl Runfiles //own:runfiles\n", "//own:runfiles"},
		} {
			lang := common.MustAs[*perlLang](NewLanguage())
			cfg := fixture.ResolverConfig(t, fixture.DirectivesFile(t, tc.directives).Directives)
			cfg.ModuleToApparentName = apparentName
			lang.Configure(cfg, "app", nil)
			index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
			index.Finish()
			r := rule.NewRule(TestKind, "app")
			lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"Runfiles"}), label.New("", "app", "app"))
			if got := strings.Join(r.AttrStrings("deps"), ","); got != tc.want || lang.Failed() {
				t.Errorf("%q: deps = %s (failed=%v), want %s", tc.directives, got, lang.Failed(), tc.want)
			}
		}
	}
}
