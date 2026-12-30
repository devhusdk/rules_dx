package ruby

import (
	"context"
	"log"
	"maps"
	"os"
	"path"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/merger"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

func TestGeneratePackageLevelLibrary(t *testing.T) {
	regular := []string{"demo.rb", "helper.rb", "notes.txt"}
	result := fixture.GenerateAt(t, NewLanguage(), "spec/demo", map[string]string{
		"spec/demo/demo.rb":      "require \"acme/widget\"\n\nmodule Demo\n",
		"spec/demo/helper.rb":    "require \"json\"\n\nmodule Helper\n",
		"spec/demo/notes.txt":    "not a source\n",
		"spec/demo/demo_spec.rb": "require \"json\"\n\nRSpec.describe Demo\n",
	}, regular)
	if len(result.Gen) != 1 || len(result.Imports) != 1 {
		t.Fatalf("generated %d rules and %d import sets, want 1 each", len(result.Gen), len(result.Imports))
	}
	lib := result.Gen[0]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Fatalf("library = %s(%s), want ruby_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "demo.rb,helper.rb" {
		t.Errorf("library srcs = %q, want demo.rb,helper.rb", got)
	}
	got := common.MustAs[common.ImportSet](result.Imports[0])
	if strings.Join(got.Names, ",") != "acme/widget" {
		t.Errorf("library imports = %+v, want [acme/widget]", got.Names)
	}
}

func TestGenerateTestSourcesGetTestRule(t *testing.T) {
	regular := []string{"demo.rb", "demo_spec.rb"}
	result := fixture.GenerateAt(t, NewLanguage(), "spec/demo", map[string]string{
		"spec/demo/demo.rb":      "module Demo\n",
		"spec/demo/demo_spec.rb": "require \"acme/only_by_test\"\n\nRSpec.describe Demo\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "demo.rb" {
		t.Errorf("library srcs = %q, want demo.rb", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]); len(got.Names) != 0 {
		t.Errorf("library imports = %+v, want empty", got.Names)
	}
	test := result.Gen[1]
	if test.Kind() != TestKind || test.Name() != "demo_spec" || strings.Join(test.AttrStrings("srcs"), ",") != "demo_spec.rb" {
		t.Errorf("test = %s(%s) srcs=%v, want ruby_test(demo_spec) srcs=[demo_spec.rb]", test.Kind(), test.Name(), test.AttrStrings("srcs"))
	}
	if got := common.MustAs[common.ImportSet](result.Imports[1]); strings.Join(got.Names, ",") != "acme/only_by_test,rspec" {
		t.Errorf("test imports = %+v, want [acme/only_by_test rspec]", got.Names)
	}
}

func TestGenerateSpecRunner(t *testing.T) {
	const directive = "# gazelle:resolve ruby rspec @gems\n"
	const loaded = "load(\"@rules_dx//ruby:defs.bzl\", \"ruby_test\")\n\n"
	for _, tc := range []struct{ name, build, spec, main, args, deps string }{
		{"rspec", directive, "RSpec.describe 1\n", "@gems//bin:rspec", "$(rootpath demo_spec.rb)", "@gems"},
		{"rspec required", directive, "require \"rspec\"\n", "@gems//bin:rspec", "$(rootpath demo_spec.rb)", "@gems"},
		{"rule without main", directive + loaded + "ruby_test(\n    name = \"demo_spec\",\n    srcs = [\"demo_spec.rb\"],\n)\n", "RSpec.describe 1\n", "@gems//bin:rspec", "$(rootpath demo_spec.rb)", "@gems"},
		{"rule with main", loaded + "ruby_test(\n    name = \"demo_spec\",\n    srcs = [\"demo_spec.rb\"],\n    main = \"//tools:runner.rb\",\n)\n", "RSpec.describe 1\n", "//tools:runner.rb", "", ""},
		{"runs itself", directive + "# gazelle:resolve ruby minitest/autorun @gems\n", "require \"minitest/autorun\"\n", "demo_spec.rb", "", "@gems"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			merged := fixture.MergeDepsAt(t, NewLanguage, "spec/app", map[string]string{"demo_spec.rb": tc.spec}, tc.build)
			file, err := rule.LoadData("BUILD.bazel", "app", []byte(merged))
			if err != nil {
				t.Fatal(err)
			}
			if len(file.Rules) != 1 {
				t.Fatalf("got %d rules, want 1 in\n%s", len(file.Rules), merged)
			}
			r := file.Rules[0]
			got := []string{r.AttrString("main"), strings.Join(r.AttrStrings("args"), ","), strings.Join(r.AttrStrings("deps"), ",")}
			if want := []string{tc.main, tc.args, tc.deps}; !reflect.DeepEqual(got, want) {
				t.Errorf("main, args, deps = %q, want %q in\n%s", got, want, merged)
			}
		})
	}
}

func TestGenerateSpecRequiresOptionsFile(t *testing.T) {
	const directive = "# gazelle:resolve ruby rspec @gems\n"
	const spec = "$(rootpath demo_spec.rb)"
	for _, tc := range []struct {
		name  string
		files map[string]string
		args  []string
		deps  []string
	}{
		{"package folder", map[string]string{".rspec": "--color\n--require spec_helper\n", "spec/spec_helper.rb": "module Helper\n"}, []string{spec, "-I", "spec/app/spec", "--require", "spec_helper"}, []string{"//spec/app/spec", "@gems"}},
		{"nothing required", map[string]string{".rspec": "--color\n"}, []string{spec}, []string{"@gems"}},
		{"no options file", nil, []string{spec}, []string{"@gems"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"demo_spec.rb": "RSpec.describe 1\n"}
			maps.Copy(files, tc.files)
			build := directive + "# gazelle:resolve ruby //spec/app/spec/spec_helper //spec/app/spec\n"
			file, err := rule.LoadData("BUILD.bazel", "app", []byte(fixture.MergeDepsAt(t, NewLanguage, "spec/app", files, build)))
			if err != nil {
				t.Fatal(err)
			}
			r := file.Rules[0]
			if got := r.AttrStrings("args"); !reflect.DeepEqual(got, tc.args) {
				t.Errorf("args = %q, want %q", got, tc.args)
			}
			if got := r.AttrStrings("deps"); !reflect.DeepEqual(got, tc.deps) {
				t.Errorf("deps = %q, want %q", got, tc.deps)
			}
		})
	}
}

func TestGenerateMarksTestSupportTestonly(t *testing.T) {
	for _, tc := range []struct {
		pkg, src string
		testonly bool
	}{
		{"spec", "spec_helper.rb", true},
		{"test/support", "factory.rb", true},
		{"lib/test", "server.rb", false},
		{"app", "shop.rb", false},
	} {
		result := fixture.GenerateAt(t, NewLanguage(), tc.pkg, map[string]string{
			path.Join(tc.pkg, tc.src): "module Helper\nend\n",
		}, []string{tc.src})
		if len(result.Gen) != 1 || result.Gen[0].AttrBool("testonly") != tc.testonly {
			t.Errorf("%s/%s: rules %v, want testonly %v", tc.pkg, tc.src, result.Gen, tc.testonly)
		}
	}
}

func TestGenerateDepsFollowRequiredGlobs(t *testing.T) {
	for _, pattern := range []string{
		`File.expand_path('support/**/*.rb', __dir__)`,
		`File.expand_path("../support/**/*.rb", __FILE__)`,
		`File.join(__dir__, "support", "**", "*.rb")`,
		`"#{__dir__}/support/**/*.rb"`,
		`"#{File.dirname(__FILE__)}/support/**/*.rb"`,
	} {
		for _, call := range []string{"Dir[" + pattern + "].each { |f| require f }\n", "Dir.glob(" + pattern + ").sort.each do |f|\n  require f\nend\n"} {
			result := fixture.GenerateAt(t, NewLanguage(), "spec", map[string]string{
				"spec/spec_helper.rb":           call,
				"spec/support/app.rb":           "module App\n",
				"spec/support/deep/examples.rb": "module Examples\n",
				"spec/support/notes.txt":        "not ruby\n",
			}, []string{"spec_helper.rb"})
			got := common.MustAs[common.ImportSet](result.Imports[0]).Names
			if want := []string{"//spec/support/app", "//spec/support/deep/examples"}; !reflect.DeepEqual(got, want) {
				t.Errorf("%q imports = %v, want %v", call, got, want)
			}
		}
	}
}

func TestGenerateDepsFollowNamedFiles(t *testing.T) {
	for _, source := range []string{
		"spawn(File.join(__dir__, \"integration\", \"app.rb\"))\n",
		"spawn(File.expand_path('integration/app.rb', __dir__))\n",
		"spawn(\"#{__dir__}/integration/app.rb\")\n",
	} {
		result := fixture.GenerateAt(t, NewLanguage(), "test", map[string]string{
			"test/start.rb":           source + "File.join(__dir__, \"integration\", \"absent.rb\")\n",
			"test/integration/app.rb": "puts 1\n",
		}, []string{"start.rb"})
		got := common.MustAs[common.ImportSet](result.Imports[0]).Names
		if want := []string{"//test/integration/app"}; !reflect.DeepEqual(got, want) {
			t.Errorf("%q imports = %v, want %v", source, got, want)
		}
	}
}

func TestGenerateDeletedSpec(t *testing.T) {
	const spec = "# gazelle:resolve ruby rspec @gems\n\nruby_test(\n    name = \"demo_spec\",\n    srcs = [\"demo_spec.rb\"],\n    args = [\"$(rootpath demo_spec.rb)\"],\n    main = \"@gems//bin:rspec\",\n    deps = [\"@gems\"],\n)\n"
	content := map[string]string{"demo_spec.rb": "RSpec.describe 1\n"}
	for _, tc := range []struct {
		name, build string
		write, want map[string]string
	}{
		{"deleted", spec, nil, map[string]string{"demo_spec": ""}},
		{"renamed", spec, map[string]string{"other_spec.rb": content["demo_spec.rb"]}, map[string]string{"demo_spec": "", "other_spec": TestKind, "other_spec.srcs": `["other_spec.rb"]`}},
		{"edited", strings.Replace(spec, "    srcs", "    size = \"large\",\n    srcs", 1), nil, map[string]string{"demo_spec": TestKind}},
		{"runner without sources", spec + "\nruby_test(\n    name = \"all\",\n    main = \"@gems//bin:rspec\",\n)\n", nil, map[string]string{"demo_spec": "", "all": TestKind}},
		{"runner of this repository", strings.Replace(spec, "@gems//bin:rspec", "@demo_repo//tools:rspec.rb", 1), nil, map[string]string{"demo_spec": TestKind}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.RerunAt(t, NewLanguage, "spec/demo", tc.build,
				fixture.Step{Write: content, Want: map[string]string{"demo_spec": TestKind}},
				fixture.Step{Write: tc.write, Remove: []string{"demo_spec.rb"}, Want: tc.want},
			)
		})
	}
}

func TestGenerateMixedPackagesSucceed(t *testing.T) {
	regular := []string{"a.rb", "b.rb"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/a.rb": "require \"alpha\"\n\nmodule A\n",
		"pkg/demo/b.rb": "require \"beta\"\n\nmodule B\n",
	}, regular)
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1 (no mixed-package failure for Ruby)", len(result.Gen))
	}
}

func TestGenerateTestDataAgainMergesCleanly(t *testing.T) {
	var logs strings.Builder
	log.SetOutput(&logs)
	defer log.SetOutput(os.Stderr)
	args := fixture.Args(t, "test", map[string]string{
		"test/money_test.rb":       "puts 1\n",
		"test/fixtures/prices.txt": "1\n",
	}, []string{"money_test.rb"})
	lang := NewLanguage()
	finish := func(content string) *rule.File {
		file, err := rule.LoadData("BUILD.bazel", "test", []byte(content))
		if err != nil {
			t.Fatal(err)
		}
		args.File = file
		result := common.FinishTestData(args, []*rule.Rule{rule.NewRule(TestKind, "money_test")})
		kinds := maps.Clone(lang.Kinds())
		kinds["filegroup"] = rule.KindInfo{MergeableAttrs: map[string]bool{"srcs": true}}
		merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, kinds, nil)
		return file
	}
	first := string(finish("").Format())
	if !strings.Contains(first, "test_data") {
		t.Fatalf("no test data group in\n%s", first)
	}
	if again := string(finish(first).Format()); again != first {
		t.Errorf("a second run changed\n%s\nto\n%s", first, again)
	}
	if logs.Len() != 0 {
		t.Errorf("merging the generated rules again logged %q", logs.String())
	}
}

func TestGenerateMain(t *testing.T) {
	const main = "require_relative \"greet\"\n\nputs Greet::TEXT if __FILE__ == $0\n"
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"cli.rb": main, "greet.rb": "module Greet\n  TEXT = \"hi\"\nend\n"}, Want: map[string]string{"demo.srcs": `["greet.rb"]`, "cli": BinaryKind, "cli.srcs": `["cli.rb"]`, "cli.main": `"cli.rb"`, "cli.deps": `[":demo"]`}},
		fixture.Step{Write: map[string]string{"tool.rb": main}, Want: map[string]string{"demo.srcs": `["greet.rb"]`, "cli.main": `"cli.rb"`, "tool.main": `"tool.rb"`}},
		fixture.Step{Remove: []string{"cli.rb", "tool.rb"}, Want: map[string]string{"demo": LibraryKind, "cli": "", "tool": ""}},
	)
}

func TestGenerateMainKeepsHandwrittenBinary(t *testing.T) {
	for _, tc := range []struct{ name, build string }{
		{"several sources", "ruby_binary(\n    name = \"cli\",\n    srcs = [\n        \"cli.rb\",\n        \"options.rb\",\n    ],\n    main = \"cli.rb\",\n)\n"},
		{"main without a guard", "ruby_binary(\n    name = \"options\",\n    srcs = [\"cli.rb\"],\n    main = \"options.rb\",\n)\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			merged := fixture.Rerun(t, NewLanguage, tc.build,
				fixture.Step{Write: map[string]string{"cli.rb": "puts 1 if __FILE__ == $0\n", "options.rb": "puts 2\n", "demo.rb": "module Demo\nend\n"}, Want: map[string]string{"demo.srcs": `["demo.rb"]`}},
			)
			if got := string(merged.Format()); !strings.Contains(got, tc.build) {
				t.Errorf("the handwritten binary changed in\n%s", got)
			}
		})
	}
}

func TestImportsIndexNonTestSources(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(LibraryKind, "demo")
	lib.SetAttr("srcs", []string{"demo.rb", "helper.rb", "demo_spec.rb", "notes.txt"})
	imports := lang.Imports(&config.Config{}, lib, nil)
	if got := impNames(imports); !reflect.DeepEqual(got, []string{"demo", "//demo", "helper", "//helper"}) {
		t.Errorf("imports = %v, want demo+helper identities", got)
	}
	nested := lang.Imports(&config.Config{}, lib, &rule.File{Pkg: "lib/acme"})
	if got := impNames(nested); !reflect.DeepEqual(got, []string{"acme/demo", "//lib/acme/demo", "acme/helper", "//lib/acme/helper"}) {
		t.Errorf("lib imports = %v, want acme identities", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule("filegroup", "demo"), nil); got != nil {
		t.Errorf("other-kind imports = %+v, want nil", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(LibraryKind, "empty"), nil); got != nil {
		t.Errorf("srcless imports = %+v, want nil", got)
	}
}

func TestResolveSkipsStdlibImports(t *testing.T) {
	lang := common.MustAs[*rubyLang](NewLanguage())
	lang.Before(context.Background())
	cfg := fixture.ResolverConfig(t, nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil })
	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"json"}), label.New("", "app", "app"))
	if lang.Failed() {
		t.Fatal("a stdlib import was reported")
	}
	lang.AfterResolvingDeps(context.Background())
}

func TestAspectHintsSurviveRegen(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"pkg/demo/demo.rb":   "module Demo\n",
		"pkg/demo/helper.rb": "module Helper\n",
	} {
		fixture.Write(t, root, name, content)
	}
	build := `load("@rules_dx//ruby:defs.bzl", "ruby_library")

ruby_library(
    name = "demo",
    srcs = [
        "demo.rb",
        "helper.rb",
    ],
    aspect_hints = [":my_config"],
)
`
	file, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"demo.rb", "helper.rb"},
		File:         file,
	})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, rubyKinds, nil)
	var merged *rule.Rule
	for _, r := range file.Rules {
		if r.Kind() == LibraryKind && r.Name() == "demo" {
			merged = r
		}
	}
	if merged == nil {
		t.Fatal("merged demo rule missing")
	}
	if got := strings.Join(merged.AttrStrings("aspect_hints"), ","); got != ":my_config" {
		t.Errorf("merged aspect_hints = %q, want :my_config to survive regen", got)
	}
}

func TestGenerateLeavesHandwrittenLibrary(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"pkg/demo/greet.rb": "module Greet\nend\n",
		"pkg/demo/main.rb":  "require_relative \"greet\"\n",
	} {
		fixture.Write(t, root, name, content)
	}
	build := `load("@rules_dx//ruby:defs.bzl", "ruby_binary", "ruby_library")

ruby_library(
    name = "greet_lib",
    srcs = ["greet.rb"],
)

ruby_binary(
    name = "demo",
    srcs = ["main.rb"],
    main = "main.rb",
    deps = [":greet_lib"],
)
`
	file, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	lang := NewLanguage()
	result := lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"greet.rb", "main.rb"},
		File:         file,
	})
	if got := common.Errors.Take(); len(got) != 0 {
		t.Fatalf("errors = %#v, want none", got)
	}
	if created := fixture.Created(t, lang, file, result); len(created) != 0 {
		t.Fatalf("generated %d rules, want 0 for a handwritten library", len(created))
	}
}

func TestGenerateRootPackage(t *testing.T) {
	fixture.CheckRootLibrary(t, NewLanguage(), LibraryKind, map[string]string{"lib.rb": "module Lib\nend\n"}, "lib.rb")
}

func TestResolveLoadPath(t *testing.T) {
	lang := common.MustAs[*rubyLang](NewLanguage())
	lang.Before(context.Background())
	cfg := fixture.ResolverConfig(t, nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	for _, pkg := range []string{"lib/acme", "tools/lib"} {
		lib := rule.NewRule(LibraryKind, path.Base(pkg))
		lib.SetAttr("srcs", []string{"widget.rb"})
		index.AddRule(cfg, lib, &rule.File{Pkg: pkg})
	}
	index.Finish()
	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"acme/widget", "widget"}), label.New("", "app", "app"))
	if lang.Failed() {
		t.Fatal("a load path was reported unresolved or ambiguous")
	}
	got := r.AttrStrings("deps")
	if strings.Join(got, ",") != "//lib/acme,//tools/lib" {
		t.Fatalf("deps = %v, want //lib/acme and //tools/lib", got)
	}
}

func impNames(specs []resolve.ImportSpec) []string {
	var out []string
	for _, s := range specs {
		out = append(out, s.Imp)
	}
	return out
}

func TestImportsIndexPathIdentity(t *testing.T) {
	lib := rule.NewRule(LibraryKind, "lib")
	lib.SetAttr("srcs", []string{"foo.rb", "sub/bar.rb", "foo_test.rb"})
	got := impNames(NewLanguage().Imports(&config.Config{}, lib, &rule.File{Pkg: "pkg/lib"}))
	want := []string{"foo", "//pkg/lib/foo", "sub/bar", "//pkg/lib/sub/bar"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("imports = %v, want %v", got, want)
	}
}

func TestResolveLockedGem(t *testing.T) {
	fixture.CheckLockedImports(t, NewLanguage(), fixture.LockedImports{
		Kind:    LibraryKind,
		Lock:    common.LockName("ruby"),
		Content: `{"ecosystem": "ruby", "packages": [{"name": "rspec-core", "provides": ["rspec/core"]}]}`,
		Imports: common.WrapImportSet([]string{"rspec/core/rake_task"}),
		Deps:    "@gems//rspec-core",
	})
}

func TestGenerateMainRequiredBySibling(t *testing.T) {
	const main = "module Greet\n  TEXT = \"hi\"\nend\n\nputs Greet::TEXT if __FILE__ == $0\n"
	kept := map[string]string{"demo.srcs": `["greet.rb","plain.rb"]`, "greet": BinaryKind, "greet.srcs": `["greet.rb"]`, "greet.main": `"greet.rb"`, "greet.deps": `[":demo"]`}
	for _, tc := range []struct{ name, file, content string }{
		{"test", "greet_test.rb", "require_relative \"greet\"\n"},
		{"test with extension", "greet_test.rb", "require_relative \"./greet.rb\"\n"},
		{"load path", "greet_test.rb", "require \"greet\"\n"},
		{"optional", "greet_test.rb", "begin\n  require_relative \"greet\"\nrescue LoadError\n  nil\nend\n"},
		{"main", "tool.rb", "require_relative \"greet\"\n\nputs 1 if __FILE__ == $0\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.RerunAt(t, NewLanguage, "test/demo", "",
				fixture.Step{Write: map[string]string{"greet.rb": main, "plain.rb": "", tc.file: tc.content}, Want: kept},
				fixture.Step{Remove: []string{tc.file}, Want: map[string]string{"demo.srcs": `["plain.rb"]`, "greet.srcs": `["greet.rb"]`, "greet.deps": `[":demo"]`}},
			)
		})
	}
	fixture.RerunAt(t, NewLanguage, "test/demo", "",
		fixture.Step{Write: map[string]string{"greet.rb": main, "helper.rb": "require_relative \"greet\"\n"}, Want: map[string]string{"demo.srcs": `["greet.rb","helper.rb"]`, "greet.deps": `[":demo"]`}},
		fixture.Step{Remove: []string{"helper.rb"}, Want: map[string]string{"demo": "", "greet": BinaryKind, "greet.srcs": `["greet.rb"]`, "greet.deps": ""}},
	)
	fixture.RerunAt(t, NewLanguage, "test/demo", "",
		fixture.Step{Write: map[string]string{"greet.rb": main, "greet_test.rb": "require_relative \"greet\"\n"}, Want: map[string]string{"demo.srcs": `["greet.rb"]`, "greet.deps": `[":demo"]`}},
		fixture.Step{Remove: []string{"greet_test.rb"}, Want: map[string]string{"demo.srcs": `["greet.rb"]`, "greet.deps": `[":demo"]`, "greet_test": ""}},
	)
	fixture.RerunAt(t, NewLanguage, "test/demo", "load(\"@rules_dx//ruby:defs.bzl\", \"ruby_test\")\n\nruby_test(\n    name = \"all\",\n    srcs = [\"test/greet_test.rb\"],\n)\n",
		fixture.Step{Write: map[string]string{"greet.rb": main, "plain.rb": "", "test/greet_test.rb": "require_relative \"../greet\"\n"}, Want: kept},
	)
}

func TestProgramDepsFollowItsRequires(t *testing.T) {
	const guard = "puts \"area\" if __FILE__ == $PROGRAM_NAME\n"
	const build = `load("@rules_dx//ruby:defs.bzl", "ruby_binary")

ruby_binary(
    name = "area",
    srcs = ["area.rb"],
    main = "area.rb",
    deps = ["@gems//rainbow"],
)
`
	lock := `{"ecosystem": "ruby", "packages": [{"name": "rainbow", "provides": ["rainbow"]}]}`
	missing := "ruby: //:area: unresolved import \"tty-table\"; no package in ruby.lock.json provides tty-table; add it to Gemfile (ruby.lock.json); add a local one-source library or an exact # gazelle:resolve mapping; or add \"# gazelle:dx_ignore_import ruby tty-table\" to BUILD.bazel"
	fixture.RerunAt(t, NewLanguage, "", build,
		fixture.Step{Write: map[string]string{common.LockName("ruby"): lock, "area.rb": guard}, Want: map[string]string{"area": BinaryKind, "area.deps": ""}},
		fixture.Step{Write: map[string]string{"area.rb": "require \"tty-table\"\n\n" + guard}, Refused: []string{missing}},
	)
}

func TestRailsSourcesDropDeletedRootFiles(t *testing.T) {
	const before = "ruby_library(\n    name = \"rails_app\",\n    srcs = [\n        \"Gemfile\",\n        \"config.ru\",\n    ] + glob(\n        [\"app/**/*.rb\"],\n        exclude = [\n            \"**/.env*\",\n            \"config/**/*.key\",\n            \"db/**/*.sqlite3*\",\n            \"vendor/bundle/**\",\n        ],\n    ),\n)\n"
	for gone, kept := range map[string]string{"Gemfile": "config.ru", "config.ru": "Gemfile"} {
		t.Run(gone, func(t *testing.T) {
			root := t.TempDir()
			fixture.WriteAll(t, root, map[string]string{
				kept:                    "",
				"config/application.rb": "module Demo\nend\n",
				"bin/rails":             "#!/usr/bin/env ruby\n",
				"app/models/user.rb":    "class User\nend\n",
				"ruby.lock.json":        `{"ecosystem": "ruby", "packages": [{"name": "rails", "provides": ["rails"]}]}`,
			})
			file, err := rule.LoadData(filepath.Join(root, "BUILD.bazel"), "", []byte(before))
			if err != nil {
				t.Fatal(err)
			}
			cfg := fixture.ResolverConfig(t, nil)
			cfg.RepoRoot, cfg.ValidBuildFileNames = root, config.DefaultValidBuildFileNames
			lang := NewLanguage()
			lang.Configure(cfg, "", file)
			result := lang.GenerateRules(language.GenerateArgs{Config: cfg, Dir: root, File: file, RegularFiles: []string{kept, "ruby.lock.json"}, Subdirs: []string{"app", "bin", "config"}})
			merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, lang.Kinds(), nil)
			index := slices.IndexFunc(file.Rules, func(r *rule.Rule) bool { return r.Name() == "rails_app" })
			if index < 0 {
				t.Fatalf("no rails_app in\n%s", file.Format())
			}
			sum, ok := file.Rules[index].Attr("srcs").(*build.BinaryExpr)
			if !ok {
				t.Fatalf("srcs should add named files to a glob in\n%s", file.Format())
			}
			list, ok := sum.X.(*build.ListExpr)
			if !ok {
				t.Fatalf("srcs should start with a list in\n%s", file.Format())
			}
			var named []string
			for _, entry := range list.List {
				if name, isString := entry.(*build.StringExpr); isString {
					named = append(named, name.Value)
				}
			}
			glob, ok := rule.ParseGlobExpr(sum.Y)
			if !ok || !slices.Equal(named, []string{kept}) || !slices.Equal(glob.Patterns, []string{"app/**/*.rb", "config/**/*.rb"}) {
				t.Errorf("srcs should name %s and glob the ruby folders in\n%s", kept, file.Format())
			}
		})
	}
}
