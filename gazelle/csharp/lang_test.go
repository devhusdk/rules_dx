package csharp

import (
	"context"
	"encoding/binary"
	"path/filepath"
	"sort"
	"strings"
	"testing"
	"unicode/utf16"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/merger"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

func TestGeneratePackageLevelLibrary(t *testing.T) {
	regular := []string{"Demo.cs", "Helper.cs", "notes.txt"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/Demo.cs":   "namespace Demo;\n\nusing Acme.Widget;\n\nclass Demo {}\n",
		"pkg/demo/Helper.cs": "namespace Demo;\n\nusing System.Collections.Generic;\n\nclass Helper {}\n",
		"pkg/demo/notes.txt": "not a source\n",
	}, regular)
	if len(result.Gen) != 1 || len(result.Imports) != 1 {
		t.Fatalf("generated %d rules and %d import sets, want 1 each", len(result.Gen), len(result.Imports))
	}
	lib := result.Gen[0]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Fatalf("library = %s(%s), want csharp_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "Demo.cs,Helper.cs" {
		t.Errorf("library srcs = %q, want Demo.cs,Helper.cs", got)
	}
	got := common.MustAs[common.ImportSet](result.Imports[0])
	if strings.Join(got.Names, ",") != "Acme.Widget" {
		t.Errorf("library imports = %+v, want [Acme.Widget]", got.Names)
	}
}

func TestGenerateTestSourcesBecomeTestRules(t *testing.T) {
	regular := []string{"Demo.cs", "DemoTest.cs"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/Demo.cs":     "namespace Demo;\n\nclass Demo {}\n",
		"pkg/demo/DemoTest.cs": "namespace Demo;\n\nusing Acme.OnlyByTest;\n\nclass DemoTest {}\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "Demo.cs" {
		t.Errorf("library srcs = %q, want Demo.cs", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]); len(got.Names) != 0 {
		t.Errorf("library imports = %+v, want empty", got.Names)
	}
	test := result.Gen[1]
	if test.Kind() != "csharp_test" || test.Name() != "demo_test" {
		t.Errorf("test rule = %s(%s), want csharp_test(demo_test)", test.Kind(), test.Name())
	}
	if got := strings.Join(test.AttrStrings("srcs"), ","); got != "DemoTest.cs" {
		t.Errorf("test srcs = %q, want DemoTest.cs", got)
	}
}

func TestGenerateMixedNamespaces(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{
			"A.cs": "namespace Alpha;\n\nclass A {}\n",
			"B.cs": "namespace Beta { class B {} }\nnamespace Gamma { class C {} }\n",
		}, Want: map[string]string{"demo": LibraryKind, "demo.srcs": `["A.cs","B.cs"]`}},
	)
}

func TestGenerateMainFollowsSources(t *testing.T) {
	const main = "using Demo;\n\nHelper.Run();\n"
	const helper = "namespace Demo;\n\npublic static class Helper {\n  public static void Run() {}\n}\n"
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"Program.cs": main, "Helper.cs": helper}, Want: map[string]string{"demo.srcs": `["Helper.cs"]`, "Program": BinaryKind, "Program.srcs": `["Program.cs"]`, "Program.deps": `[":demo"]`}},
		fixture.Step{Write: map[string]string{"Program.cs": "class Program {\n  private static async Task Main(string[] args) => await Task.Yield();\n}\n"}, Want: map[string]string{"Program": BinaryKind, "Program.srcs": `["Program.cs"]`}},
		fixture.Step{Write: map[string]string{"Tool.cs": "class Program {\n  static void Main() {}\n}\n"}, Want: map[string]string{"demo.srcs": `["Helper.cs"]`, "Program": BinaryKind, "Tool.srcs": `["Tool.cs"]`}},
		fixture.Step{Remove: []string{"Program.cs", "Tool.cs"}, Want: map[string]string{"demo": LibraryKind, "Program": "", "Tool": ""}},
	)
}

func TestGenerateMainInFileWithoutStem(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{".cs": "return 0;\n"}, Want: map[string]string{"_bin.srcs": `[".cs"]`}},
		fixture.Step{Remove: []string{".cs"}, Want: map[string]string{"_bin": ""}},
	)
}

func TestGenerateMainKeepsHandwrittenBinary(t *testing.T) {
	const build = "csharp_binary(\n    name = \"cli\",\n    srcs = [\n        \"Options.cs\",\n        \"Program.cs\",\n    ],\n    out = \"cli\",\n)\n"
	merged := fixture.Rerun(t, NewLanguage, build,
		fixture.Step{Write: map[string]string{"Options.cs": "class Options {}\n", "Program.cs": "new Options();\n", "Demo.cs": "class Demo {}\n"}, Want: map[string]string{"cli": BinaryKind, "demo.srcs": `["Demo.cs"]`, "Program": ""}},
	)
	if got := string(merged.Format()); !strings.Contains(got, build) {
		t.Errorf("the handwritten binary changed in\n%s", got)
	}
}

func TestGenerateMainAndTestsSeeInternals(t *testing.T) {
	for _, tc := range []struct{ name, main, library string }{
		{"internal type and member", "Helper.Run();\n", "static class Helper {\n  internal static void Run() {}\n}\n"},
		{"public getter with an internal setter", "Console.WriteLine(new Item().Name);\n", "public class Item {\n  public string Name { get; internal set; } = \"\";\n}\n"},
		{"public factory with an internal constructor", "Item.Create();\n", "public class Item {\n  internal Item() {}\n  public static Item Create() => new();\n}\n"},
		{"target-typed new of another type", "List<int> l = new();\n", "public class Item {\n  internal Item() {}\n}\n"},
		{"own names equal to internal members", "class Program {\n  static void Main(string[] args) {\n    var count = args.Length;\n    Parse();\n  }\n  static void Parse() {}\n}\n", "public class Item {\n  internal int count, Length;\n  internal void Parse() {}\n}\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.RerunAt(t, NewLanguage, "tests/demo", "",
				fixture.Step{Write: map[string]string{"Program.cs": tc.main, "Library.cs": tc.library, "LibraryTest.cs": "class LibraryTest {}\n"}, Want: map[string]string{
					"demo.srcs": `["Library.cs"]`, "demo.internals_visible_to": `["Program","library_test"]`, "Program.deps": `[":demo"]`, "library_test.deps": `[":demo"]`,
				}},
			)
		})
	}
}

func TestGenerateFriendsFollowTargets(t *testing.T) {
	const build = `csharp_library(
    name = "demo",
    srcs = ["Library.cs"],
    internals_visible_to = ["Handwritten"],
)

csharp_binary(
    name = "Program",
    srcs = ["Program.cs"],
    out = "cli",
    deps = [":demo"],
)
`
	const main = "class Program {\n  static void Main() {}\n}\n"
	fixture.RerunAt(t, NewLanguage, "tests/demo", build,
		fixture.Step{Write: map[string]string{"Program.cs": main, "Tool.cs": main, "Library.cs": "class Library {}\n", "LibraryTest.cs": "class LibraryTest {}\n"}, Want: map[string]string{
			"demo.internals_visible_to": `["Handwritten","cli","Tool","library_test"]`,
		}},
		fixture.Step{Remove: []string{"Tool.cs", "LibraryTest.cs"}, Want: map[string]string{"demo.internals_visible_to": `["Handwritten","cli"]`, "Tool": "", "library_test": ""}},
	)
	fixture.RerunAt(t, NewLanguage, "tests/demo", "FRIENDS = [\"Handwritten\"]\n\ncsharp_library(\n    name = \"demo\",\n    srcs = [\"Library.cs\"],\n    internals_visible_to = FRIENDS,\n)\n",
		fixture.Step{Write: map[string]string{"Program.cs": main, "Library.cs": "class Library {}\n"}, Want: map[string]string{"demo.internals_visible_to": "FRIENDS"}},
	)
	for attr, want := range map[string]string{
		"": "",
		"    internals_visible_to = [\"Handwritten, PublicKey=0024\"],\n": `["Handwritten,PublicKey=0024"]`,
	} {
		fixture.RerunAt(t, NewLanguage, "tests/demo", "csharp_library(\n    name = \"demo\",\n    srcs = [\"Library.cs\"],\n"+attr+"    keyfile = \"demo.snk\",\n)\n",
			fixture.Step{Write: map[string]string{"Program.cs": main, "Library.cs": "class Library {}\n", "LibraryTest.cs": "class LibraryTest {}\n"}, Want: map[string]string{
				"demo.internals_visible_to": want, "library_test.deps": `[":demo"]`,
			}},
		)
	}
	fixture.RerunAt(t, NewLanguage, "tests/demo", "csharp_library(\n    name = \"demo\",\n    srcs = [\"Library.cs\"],\n    internals_visible_to = [\"Handwritten\"] + select({\"//:x\": [\"Other\"], \"//conditions:default\": []}),\n)\n",
		fixture.Step{Write: map[string]string{"Program.cs": main, "Library.cs": "class Library {}\n"}, Want: map[string]string{"demo.internals_visible_to": `["Handwritten","Program"]+select({"//:x":["Other"],"//conditions:default":[]})`}},
	)
}

func TestImportsIndexLibrarySources(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/Demo.cs", "namespace Acme.Demo;\n\nclass Demo {}\n")
	fixture.Write(t, root, "pkg/demo/Helper.cs", "namespace Acme.Demo;\n\nclass Helper {}\n")
	fixture.Write(t, root, "pkg/demo/DemoTest.cs", "namespace Acme.Demo.Tests;\n\nclass DemoTest {}\n")
	fixture.Write(t, root, "pkg/demo/notes.txt", "namespace Acme.Notes;\n")
	lang := NewLanguage()
	lib := rule.NewRule(LibraryKind, "demo")
	lib.SetAttr("srcs", []string{"Demo.cs", "Helper.cs", "DemoTest.cs", "notes.txt"})
	imports := lang.Imports(&config.Config{}, lib, &rule.File{Path: filepath.Join(root, "pkg", "demo", "BUILD.bazel"), Pkg: "pkg/demo"})
	var got []string
	for _, imp := range imports {
		if imp.Lang != languageName {
			t.Errorf("import %+v has lang %q", imp, imp.Lang)
		}
		got = append(got, imp.Imp)
	}
	sort.Strings(got)
	if want := "Acme.Demo,Acme.Demo.Demo,Acme.Demo.Helper,Acme.Demo.Tests,Acme.Demo.Tests.DemoTest"; strings.Join(got, ",") != want {
		t.Errorf("imports = %v, want %s and no bare file stems", got, want)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule("filegroup", "demo"), nil); got != nil {
		t.Errorf("other-kind imports = %+v, want nil", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(LibraryKind, "empty"), nil); got != nil {
		t.Errorf("srcless imports = %+v, want nil", got)
	}
}

func TestResolveSkipsStdlibImports(t *testing.T) {
	lang := common.MustAs[*common.SingleLang](NewLanguage())
	lang.Before(context.Background())
	cfg := fixture.ResolverConfig(t, nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil })
	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"System.Collections.Generic"}), label.New("", "app", "app"))
	if lang.Failed() {
		t.Fatal("a stdlib import was reported")
	}
	lang.AfterResolvingDeps(context.Background())
}

func TestResolveNamespaceExactParentAndAmbiguous(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "lib/Greeter.cs", "namespace Acme.Lib;\n\nclass Greeter {}\n")
	fixture.Write(t, root, "split/a/A.cs", "namespace Acme.Split;\n\nclass A {}\n")
	fixture.Write(t, root, "split/b/B.cs", "namespace Acme.Split;\n\nclass B {}\n")
	setup := func() (*common.SingleLang, *config.Config, *resolve.RuleIndex) {
		lang := common.MustAs[*common.SingleLang](NewLanguage())
		lang.Before(context.Background())
		cfg := fixture.ResolverConfig(t, nil)
		index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
			if r.Kind() == LibraryKind {
				return lang
			}
			return nil
		})
		for _, lib := range []struct{ pkg, src string }{{"lib", "Greeter.cs"}, {"split/a", "A.cs"}, {"split/b", "B.cs"}} {
			r := rule.NewRule(LibraryKind, filepath.Base(lib.pkg))
			r.SetAttr("srcs", []string{lib.src})
			index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(root, filepath.FromSlash(lib.pkg), "BUILD.bazel"), lib.pkg))
		}
		index.Finish()
		return lang, cfg, index
	}
	from := label.New("", "app", "app")
	for _, imp := range []string{"Acme.Lib", "Acme.Lib.Greeter", "Acme.Lib.Other"} {
		lang, cfg, index := setup()
		r := rule.NewRule(LibraryKind, "app")
		lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{imp}), from)
		if lang.Failed() {
			t.Fatalf("%s: unexpected failure", imp)
		}
		if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib" {
			t.Errorf("%s: deps = %q, want //lib", imp, got)
		}
	}
	lang, cfg, index := setup()
	lang.Resolve(cfg, index, nil, rule.NewRule(LibraryKind, "app"), common.WrapImportSet([]string{"Acme.Split"}), from)
	got := fixture.Refusal(t, lang)
	fixture.WantRefusal(t, got, `ambiguous import "Acme.Split"`)
	fixture.WantRefusal(t, got, "//split/a")
	fixture.WantRefusal(t, got, "//split/b")

	lang, cfg, index = setup()
	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"Greeter"}), from)
	if r.Attr("deps") != nil {
		t.Errorf("bare type name bound deps = %v", r.AttrStrings("deps"))
	}
	fixture.WantRefusal(t, fixture.Refusal(t, lang), `unresolved import "Greeter"; `+unresolvedHint)
}

func TestAspectHintsSurviveRegen(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"pkg/demo/Demo.cs":   "namespace Demo;\n\nclass Demo {}\n",
		"pkg/demo/Helper.cs": "namespace Demo;\n\nclass Helper {}\n",
	} {
		fixture.Write(t, root, name, content)
	}
	build := `load("@rules_dx//csharp:defs.bzl", "csharp_library")

csharp_library(
    name = "demo",
    srcs = [
        "Demo.cs",
        "Helper.cs",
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
		RegularFiles: []string{"Demo.cs", "Helper.cs"},
		File:         file,
	})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, NewLanguage().Kinds(), nil)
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

func TestGenerateRootPackage(t *testing.T) {
	fixture.CheckRootLibrary(t, NewLanguage(), LibraryKind, map[string]string{"Lib.cs": "namespace Lib;\n\nclass Lib {}\n"}, "Lib.cs")
}

func TestResolveNuGetNamespaceUsesMappingAndFailsWhenUnmapped(t *testing.T) {
	setup := func(directives string) (*common.SingleLang, *config.Config, *resolve.RuleIndex) {
		lang := common.MustAs[*common.SingleLang](NewLanguage())
		lang.Before(context.Background())
		cfg := fixture.ResolverConfig(t, fixture.DirectivesFile(t, directives).Directives)
		return lang, cfg, resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil })
	}
	parsed := Parse([]byte("using System.CommandLine;\n")).Imports
	if len(parsed) != 1 {
		t.Fatalf("ParseImports = %v, want one import", parsed)
	}
	imports := common.WrapImportSet(parsed)
	from := label.New("", "app", "app")

	lang, cfg, index := setup("# gazelle:resolve csharp " + parsed[0] + " @nuget//system.commandline\n")
	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, imports, from)
	if lang.Failed() {
		t.Fatal("a mapped NuGet import was reported")
	}
	if got := r.AttrStrings("deps"); len(got) != 1 || got[0] != "@nuget//system.commandline" {
		t.Fatalf("deps = %v", got)
	}

	lang, cfg, index = setup("")
	r = rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, imports, from)
	if !lang.Failed() {
		t.Fatal("an unresolved NuGet import was not reported")
	}
}

func TestGenerateBOMKeepsUsing(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/Demo.cs": "\xEF\xBB\xBFusing Acme.Shared;\n\nnamespace Demo;\n\nclass Demo {}\n",
	}, []string{"Demo.cs"})
	if len(result.Imports) != 1 {
		t.Fatalf("generated %d import sets, want 1", len(result.Imports))
	}
	got := common.MustAs[common.ImportSet](result.Imports[0])
	if strings.Join(got.Names, ",") != "Acme.Shared" {
		t.Errorf("imports = %+v, want [Acme.Shared]", got.Names)
	}
}

func TestGenerateReadsUTF16SourcesByTheirByteOrderMark(t *testing.T) {
	var content []byte
	for _, unit := range utf16.Encode([]rune("\ufeffusing Acme.Shared;\n\nnamespace Demo;\n\nclass Demo {}\n")) {
		content = binary.LittleEndian.AppendUint16(content, unit)
	}
	result := fixture.Generate(t, NewLanguage(), map[string]string{"pkg/demo/Demo.cs": string(content)}, []string{"Demo.cs"})
	if len(result.Imports) != 1 {
		t.Fatalf("generated %d import sets, want 1", len(result.Imports))
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]).Names; strings.Join(got, ",") != "Acme.Shared" {
		t.Errorf("imports = %v, want [Acme.Shared]", got)
	}
}

func TestGenerateMainReportsUnresolvedImportsOfAGeneratedBinary(t *testing.T) {
	for _, tc := range []struct {
		name, deps string
		optional   bool
	}{
		{"deps dx wrote", `deps = ["//other"]`, false},
		{"deps with a select", `deps = select({"//conditions:default": ["//other"]})`, true},
		{"a kept dep", "deps = [\n        \"//other\",  # keep\n    ]", true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := "csharp_binary(\n    name = \"Program\",\n    srcs = [\"Program.cs\"],\n    " + tc.deps + ",\n)\n"
			args := fixture.Args(t, "pkg/demo", map[string]string{"pkg/demo/Program.cs": "using Humanizer;\n\nreturn 0;\n"}, []string{"Program.cs"})
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			result := NewLanguage().GenerateRules(args)
			for i, r := range result.Gen {
				if r.Name() == "Program" {
					if got := common.MustAs[common.ImportSet](result.Imports[i]).Optional; got != tc.optional {
						t.Errorf("optional = %v, want %v", got, tc.optional)
					}
					return
				}
			}
			t.Fatal("no Program rule")
		})
	}
}

func TestResolveUsingRelativeToEnclosingNamespace(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"file scoped", "namespace Tool.App;\n\nusing Internal;\n\nclass Runner {}\n", "//inner"},
		{"block", "namespace Tool\n{\n    using Internal;\n\n    class Runner {}\n}\n", "//inner"},
		{"above the namespace", "using Internal;\n\nnamespace Tool;\n\nclass Runner {}\n", "//outer"},
		{"global alias", "namespace Tool;\n\nusing global::Internal;\n\nclass Runner {}\n", "//outer"},
		{"no enclosing match", "namespace Other;\n\nusing Internal;\n\nclass Runner {}\n", "//outer"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "inner/Helper.cs", "namespace Tool.Internal;\n\nclass Helper {}\n")
			fixture.Write(t, root, "outer/Other.cs", "namespace Internal;\n\nclass Other {}\n")
			lang := common.MustAs[*common.SingleLang](NewLanguage())
			lang.Before(context.Background())
			index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
				return lang
			})
			for _, lib := range []struct{ pkg, src string }{{"inner", "Helper.cs"}, {"outer", "Other.cs"}} {
				r := rule.NewRule(LibraryKind, lib.pkg)
				r.SetAttr("srcs", []string{lib.src})
				index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(root, lib.pkg, "BUILD.bazel"), lib.pkg))
			}
			index.Finish()
			result := lang.GenerateRules(fixture.Args(t, "app", map[string]string{"app/Runner.cs": tc.src}, []string{"Runner.cs"}))
			if len(result.Gen) != 1 {
				t.Fatalf("rules = %d, want 1", len(result.Gen))
			}
			lang.Resolve(fixture.ResolverConfig(t, nil), index, nil, result.Gen[0], result.Imports[0], label.New("", "app", "app"))
			if lang.Failed() {
				t.Fatal(fixture.Refusal(t, lang))
			}
			if got := strings.Join(result.Gen[0].AttrStrings("deps"), ","); got != tc.want {
				t.Errorf("deps = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestResolveProjectTestUsingItsOwnNamesRelatively(t *testing.T) {
	for _, dir := range []string{"app.Tests", "app.Test"} {
		t.Run(dir, func(t *testing.T) {
			args := fixture.Args(t, dir, map[string]string{
				dir + "/App.Tests.csproj": `<Project Sdk="Microsoft.NET.Sdk" />`,
				dir + "/RunnerTests.cs":   "namespace Tool.Tests;\n\nusing Included;\nusing static Helpers;\n\nclass RunnerTests\n{\n    [Fact]\n    void Runs() {}\n}\n",
				dir + "/Helpers.cs":       "namespace Tool.Tests\n{\n    static class Helpers {}\n}\n\nnamespace Tool.Tests.Included\n{\n    class Foo {}\n}\n",
			}, []string{"App.Tests.csproj", "Helpers.cs", "RunnerTests.cs"})
			lang := common.MustAs[*common.SingleLang](NewLanguage())
			lang.Before(context.Background())
			index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
				return lang
			})
			index.Finish()
			result := lang.GenerateRules(args)
			if len(result.Gen) != 1 || result.Gen[0].Kind() != TestKind {
				t.Fatalf("rules = %v, want one %s", result.Gen, TestKind)
			}
			lang.Resolve(fixture.ResolverConfig(t, nil), index, nil, result.Gen[0], result.Imports[0], label.New("", dir, dir))
			if lang.Failed() {
				t.Fatal(fixture.Refusal(t, lang))
			}
		})
	}
}

func TestResolveLinksReferencedProjectsOfTheSameNamespace(t *testing.T) {
	args := fixture.Args(t, "ext", map[string]string{
		"ext/Ext.csproj": `<Project Sdk="Microsoft.NET.Sdk"><ItemGroup>` +
			`<ProjectReference Include="../core/Core.csproj" />` +
			`<ProjectReference Include="../gen/Gen.csproj" OutputItemType="Analyzer" />` +
			`</ItemGroup></Project>`,
		"ext/More.cs":      "namespace Acme;\n\nclass More {}\n",
		"core/Core.csproj": `<Project Sdk="Microsoft.NET.Sdk" />`,
		"core/Text.cs":     "namespace Acme;\n\nclass Text {}\n",
		"gen/Gen.csproj":   `<Project Sdk="Microsoft.NET.Sdk" />`,
		"gen/Gen.cs":       "namespace Acme;\n\nclass Gen {}\n",
	}, []string{"Ext.csproj", "More.cs"})
	lang := common.MustAs[*common.SingleLang](NewLanguage())
	lang.Before(context.Background())
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		return lang
	})
	for _, lib := range []struct{ pkg, src string }{{"core", "Text.cs"}, {"gen", "Gen.cs"}} {
		r := rule.NewRule(LibraryKind, lib.pkg)
		r.SetAttr("srcs", []string{lib.src})
		index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(args.Config.RepoRoot, lib.pkg, "BUILD.bazel"), lib.pkg))
	}
	index.Finish()
	result := lang.GenerateRules(args)
	if len(result.Gen) != 1 {
		t.Fatalf("rules = %d, want 1", len(result.Gen))
	}
	lang.Resolve(args.Config, index, nil, result.Gen[0], result.Imports[0], label.New("", "ext", "ext"))
	if lang.Failed() {
		t.Fatal(fixture.Refusal(t, lang))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("deps"), ","); got != "//core" {
		t.Errorf("deps = %q, want //core", got)
	}
}

func TestResolveLinksAReferencedProgramWithoutANamespace(t *testing.T) {
	args := fixture.Args(t, "tests", map[string]string{
		"tests/Tests.csproj": `<Project Sdk="Microsoft.NET.Sdk"><ItemGroup>` +
			`<ProjectReference Include="../app/App.csproj" />` +
			`</ItemGroup></Project>`,
		"tests/More.cs":  "namespace Acme.Tests;\n\nclass More {}\n",
		"app/App.csproj": `<Project Sdk="Microsoft.NET.Sdk.Web" />`,
		"app/Program.cs": "System.Console.WriteLine();\n",
	}, []string{"Tests.csproj", "More.cs"})
	lang := common.MustAs[*common.SingleLang](NewLanguage())
	lang.Before(context.Background())
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		return lang
	})
	program := rule.NewRule(BinaryKind, "Program")
	program.SetAttr("srcs", []string{"Program.cs"})
	index.AddRule(config.New(), program, rule.EmptyFile(filepath.Join(args.Config.RepoRoot, "app", "BUILD.bazel"), "app"))
	index.Finish()
	result := lang.GenerateRules(args)
	if len(result.Gen) != 1 {
		t.Fatalf("rules = %d, want 1", len(result.Gen))
	}
	lang.Resolve(args.Config, index, nil, result.Gen[0], result.Imports[0], label.New("", "tests", "tests"))
	if lang.Failed() {
		t.Fatal(fixture.Refusal(t, lang))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("deps"), ","); got != "//app:Program" {
		t.Errorf("deps = %q, want //app:Program", got)
	}
}

func TestGenerateRejectsTestsBesideProductionCode(t *testing.T) {
	const test = "namespace Demo;\n\nclass Checks {\n  [Fact]\n  void Adds() {}\n}\n"
	const project = `<Project Sdk="Microsoft.NET.Sdk" />`
	for _, tc := range []struct {
		name, rel, build string
		files            map[string]string
		regular          []string
		want             []string
	}{
		{
			name: "file outside a project", rel: "pkg",
			files: map[string]string{"Checks.cs": test}, regular: []string{"Checks.cs"},
			want: []string{"git mv pkg/Checks.cs pkg/tests/Checks.cs"},
		},
		{
			name: "file in a project", rel: "pkg/Demo",
			files: map[string]string{"Demo.csproj": project, "Unit/Checks.cs": test}, regular: []string{"Demo.csproj"},
			want: []string{"git mv pkg/Demo/Unit/Checks.cs pkg/Demo.Tests/Unit/Checks.cs"},
		},
		{
			name: "source of a written test", rel: "pkg",
			build: `csharp_test(name = "checks", srcs = ["ChecksTest.cs"])`,
			files: map[string]string{"ChecksTest.cs": "class ChecksTest {}\n"}, regular: []string{"ChecksTest.cs"},
			want: []string{"git mv pkg/ChecksTest.cs pkg/tests/ChecksTest.cs"},
		},
		{
			name: "test project", rel: "pkg/Demo.Tests",
			files: map[string]string{"Demo.Tests.csproj": project, "Checks.cs": test}, regular: []string{"Demo.Tests.csproj", "Checks.cs"},
		},
		{
			name: "project in a test folder", rel: "tests/Demo",
			files: map[string]string{"Demo.csproj": project, "Checks.cs": test}, regular: []string{"Demo.csproj", "Checks.cs"},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			dir := filepath.Join(root, filepath.FromSlash(tc.rel))
			fixture.WriteAll(t, dir, tc.files)
			fixture.Write(t, dir, "BUILD.bazel", tc.build)
			file, err := rule.LoadFile(filepath.Join(dir, "BUILD.bazel"), tc.rel)
			if err != nil {
				t.Fatal(err)
			}
			lang := NewLanguage()
			lang.GenerateRules(language.GenerateArgs{
				Config: &config.Config{RepoRoot: root, ValidBuildFileNames: []string{"BUILD.bazel"}},
				Dir:    dir, Rel: tc.rel, File: file, RegularFiles: tc.regular,
			})
			got := fixture.Refusals(t, lang)
			for i, message := range got {
				got[i] = message[strings.Index(message, "git mv"):]
			}
			if strings.Join(got, "\n") != strings.Join(tc.want, "\n") {
				t.Errorf("moves = %q, want %q", got, tc.want)
			}
		})
	}
}
