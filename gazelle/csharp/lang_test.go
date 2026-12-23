package csharp

import (
	"context"
	"path/filepath"
	"sort"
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
	got := result.Imports[0].(common.ImportSet)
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
	if got := result.Imports[0].(common.ImportSet); len(got.Names) != 0 {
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

func TestGenerateMixedPackagesFail(t *testing.T) {
	regular := []string{"A.cs", "B.cs"}
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/A.cs": "namespace Alpha;\n\nclass A {}\n",
		"pkg/demo/B.cs": "namespace Beta;\n\nclass B {}\n",
	}, regular)
	fixture.WantRefusal(t, got, "csharp: pkg/demo: mixed packages Alpha, Beta in one directory;")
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

func TestGenerateMainRefusesBrokenSplit(t *testing.T) {
	const program = "namespace Demo;\n\nclass Program {\n  static void Main() { Helper.Run(); }\n}\n"
	for _, tc := range []struct{ name, main, other, want string }{
		{"internal type", program, "namespace Demo;\nstatic class Helper {}\n", "Program.cs defines main and gets its own csharp_binary, which cannot use the internal type Helper of Other.cs; make Helper public,"},
		{"internal type by full name", "Acme.Demo.Helper.Run();\n", "namespace Acme.Demo;\ninternal static class Helper {}\n", "cannot use the internal type Helper of Other.cs"},
		{"internal type argument", "var all = new System.Collections.Generic.List<Item>();\n", "record Item(int X);\n", "cannot use the internal type Item of Other.cs"},
		{"type of the main", "class Options {}\nclass Program {\n  static void Main() {}\n}\n", "public class Other {\n  Options options;\n}\n", "Other.cs uses its type Options; move Options to a file without a main,"},
		{"program of statements", "return 0;\n", "public class Other {\n  object log = typeof(Program);\n}\n", "Other.cs uses its type Program;"},
		{"partial type", "partial class Program {\n  static void Main() {}\n}\n", "partial class Program {\n  void Run() {}\n}\n", "Other.cs holds another part of its type Program; put Program in one file,"},
		{"extension method of an internal type", "\"hi\".Shout();\n", "static class Text {\n  public static string Shout(this string text) => text;\n}\n", "cannot use the extension method Shout of the internal type Text of Other.cs; make Text public,"},
		{"extension block of an internal type", "\"hi\".Shout();\n", "static class Text {\n  extension(string text) {\n    public string Shout() => text;\n  }\n}\n", "cannot use the extension method Shout of the internal type Text of Other.cs;"},
		{"extension method that foreach calls", "foreach (var i in 3) {}\n", "static class Numbers {\n  public static IEnumerator<int> GetEnumerator(this int count) => null;\n}\n", "cannot use the extension method GetEnumerator of the internal type Numbers of Other.cs;"},
		{"extension method that await calls", "await 3;\n", "static class Numbers {\n  public static TaskAwaiter GetAwaiter(this int count) => default;\n}\n", "cannot use the extension method GetAwaiter of the internal type Numbers of Other.cs;"},
		{"extension method of a query", "var all = from i in box select i;\n", "static class Boxes {\n  public static Box Select(this Box box, Func<int, int> f) => box;\n}\npublic class Box {}\n", "cannot use the extension method Select of the internal type Boxes of Other.cs;"},
		{"internal method", "new Other().Reset();\n", "public class Other {\n  internal void Reset() {}\n}\n", "cannot use the internal member Reset of Other.cs; make Reset public,"},
		{"internal method in an interpolated string", "var text = $\"{Other.Reset()}\";\n", "public class Other {\n  internal static int Reset() => 0;\n}\n", "cannot use the internal member Reset of Other.cs;"},
		{"member for the assembly and derived types", "new Other().Reset();\n", "public class Other {\n  protected internal void Reset() {}\n}\n", "cannot use the internal member Reset of Other.cs;"},
		{"member for derived types of the assembly", "class Program : Other {\n  static void Main() { new Program().Reset(); }\n}\n", "public class Other {\n  private protected void Reset() {}\n}\n", "cannot use the internal member Reset of Other.cs;"},
		{"internal field", "var count = Other.Second;\n", "public class Other {\n  internal static int First, Second = 2;\n}\n", "cannot use the internal member Second of Other.cs;"},
		{"internal event", "other.Changed += Run;\n", "public class Other {\n  internal event Action Changed;\n}\n", "cannot use the internal member Changed of Other.cs;"},
		{"internal setter", "other.Name = \"\";\n", "public class Other {\n  public string Name { get; internal set; }\n}\n", "cannot use the internal member Name of Other.cs;"},
		{"internal indexer", "var first = other[0];\n", "public class Other {\n  internal int this[int i] => i;\n}\n", "cannot use the internal indexer of Other.cs; make the indexer public,"},
		{"internal constructor", "new Other();\n", "public class Other {\n  internal Other() {}\n}\n", "cannot use the internal constructor of Other in Other.cs; make the constructor public,"},
		{"internal constructor without its name", "Run(new());\n", "public class Item {\n  internal Item() {}\n}\n", "cannot use the internal constructor of Item in Other.cs;"},
		{"internal type in a public type", "new Other.Options();\n", "public class Other {\n  internal class Options {}\n}\n", "cannot use the internal member Options of Other.cs;"},
		{"internal type deeper in a public type", "new Other.Inner.Options();\n", "public class Other {\n  public class Inner {\n    internal enum Options {}\n  }\n}\n", "cannot use the internal member Options of Other.cs;"},
		{"internal type by part of its name", "namespace Acme;\n\nclass Program {\n  static void Main() { Demo.Helper.Run(); }\n}\n", "namespace Acme.Demo;\nstatic class Helper {}\n", "cannot use the internal type Helper of Other.cs"},
		{"internal type by an alias", "using D = Acme.Demo;\n\nD.Helper.Run();\n", "namespace Acme.Demo;\nstatic class Helper {}\n", "cannot use the internal type Helper of Other.cs"},
		{"internal attribute", "class Program {\n  [Mark] static void Main() {}\n}\n", "class MarkAttribute : System.Attribute {}\n", "cannot use the internal type MarkAttribute of Other.cs"},
		{"internal generic type next to a public one", "new Item<int>();\n", "class Item<T> {}\npublic class Item {}\n", "cannot use the internal type Item of Other.cs"},
		{"extension method of the main", "static class Text {\n  public static string Shout(this string text) => text;\n}\nclass Program {\n  static void Main() {}\n}\n", "public class Other {\n  string Name => \"\".Shout();\n}\n", "Other.cs uses its extension method Shout; move Text to a file without a main,"},
		{"extension operator of an internal type", "var sum = left + right;\n", "static class Boxes {\n  extension(Box) {\n    public static Box operator +(Box a, Box b) => a;\n  }\n}\npublic class Box {}\n", "cannot use the extension method operator of the internal type Boxes of Other.cs;"},
		{"internal indexer after a question mark", "var first = other?[0];\n", "public class Other {\n  internal int this[int i] => i;\n}\n", "cannot use the internal indexer of Other.cs;"},
		{"source that does not parse", "return 0;\n", "public class Other {\n  internal void (\n", "Gazelle cannot parse all of Other.cs to see whether that builds; fix its syntax,"},
		{"global using of the library", "return 0;\n", "global using System;\n", "the global using in Other.cs cannot reach both the binary and the library;"},
		{"global using of the main", "global using System;\nreturn 0;\n", "public class Other {}\n", "the global using in Program.cs cannot reach both the binary and the library;"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := fixture.Refuse(t, NewLanguage(), map[string]string{"pkg/demo/Program.cs": tc.main, "pkg/demo/Other.cs": tc.other}, []string{"Other.cs", "Program.cs"})
			fixture.WantRefusal(t, got, tc.want)
		})
	}
}

func TestGenerateMainAcceptsSplit(t *testing.T) {
	const main = "class Program {\n  static void Main() { Run(); }\n  static void Run() { var x = this.Helper; }\n}\n"
	for name, other := range map[string]string{
		"unused internal type":      "class Hidden {}\n",
		"member with a type name":   "class Helper {}\n",
		"own type of the same name": "class Other {\n  class Program {}\n}\n",
		"file-local type":           "file class Program {}\npublic class Other {}\n",
		"unused internal member":    "public class Other {\n  internal void Reset() {}\n}\n",
		"private member":            "public class Other {\n  private void Run() {}\n  void Main() {}\n}\n",
		"member of an unused type":  "class Hidden {\n  internal void Run() {}\n}\n",
	} {
		t.Run(name, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, "",
				fixture.Step{Write: map[string]string{"Program.cs": main, "Other.cs": other}, Want: map[string]string{"demo.srcs": `["Other.cs"]`, "Program.deps": `[":demo"]`}},
			)
		})
	}
}

func TestGenerateMainAndTests(t *testing.T) {
	const program = "class Program {\n  static void Main() {}\n}\n"
	const text = "static class Text {\n  public static string Shout(this string text) => text;\n}\n"
	for _, tc := range []struct{ name, main, test, want string }{
		{"type", program, "class AppTest {\n  object app = typeof(Program);\n}\n", "the test AppTest.cs uses its type Program; move what the test needs to a file without a main"},
		{"extension method", program + text, "class AppTest {\n  string name = \"\".Shout();\n}\n", "the test AppTest.cs uses its extension method Shout;"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := fixture.Refuse(t, NewLanguage(), map[string]string{"pkg/demo/Program.cs": tc.main, "pkg/demo/AppTest.cs": tc.test}, []string{"AppTest.cs", "Program.cs"})
			fixture.WantRefusal(t, got, tc.want)
		})
	}
	const binary = "csharp_binary(\n    name = \"Program\",\n    srcs = [\"Program.cs\"],\n)\n"
	const test = "csharp_test(\n    name = \"app_test\",\n    srcs = [\"AppTest.cs\"],\n)\n"
	sources := map[string]string{"Program.cs": program, "AppTest.cs": "class AppTest {\n  object app = typeof(Program);\n}\n"}
	fixture.Rerun(t, NewLanguage, binary+"\n"+test,
		fixture.Step{Write: sources, Want: map[string]string{"Program": BinaryKind, "app_test": TestKind}},
	)
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"Program.cs": program, "AppTest.cs": "class AppTest {\n  class Program {}\n}\n"}, Want: map[string]string{"Program": BinaryKind, "app_test": TestKind}},
	)
}

func TestImportsIndexNonTestSources(t *testing.T) {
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
	if want := "Acme.Demo,Acme.Demo.Demo,Acme.Demo.Helper"; strings.Join(got, ",") != want {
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
	lang := NewLanguage().(*common.SingleLang)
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
		lang := NewLanguage().(*common.SingleLang)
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
		lang := NewLanguage().(*common.SingleLang)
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
	got := result.Imports[0].(common.ImportSet)
	if strings.Join(got.Names, ",") != "Acme.Shared" {
		t.Errorf("imports = %+v, want [Acme.Shared]", got.Names)
	}
}
