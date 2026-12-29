package java

import (
	"context"
	"path/filepath"
	"slices"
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

func TestGeneratePackageLevelLibrary(t *testing.T) {
	regular := []string{"Demo.java", "Helper.java", "notes.txt", "DemoTest.java"}
	result := fixture.GenerateAt(t, NewLanguage(), "src/test/java/pkg/demo", map[string]string{
		"src/test/java/pkg/demo/Demo.java":     "package demo;\n\nimport com.example.Widget;\n\npublic class Demo {}\n",
		"src/test/java/pkg/demo/Helper.java":   "package demo;\n\nimport java.util.List;\n\npublic class Helper {}\n",
		"src/test/java/pkg/demo/notes.txt":     "not a source\n",
		"src/test/java/pkg/demo/DemoTest.java": "package demo;\n\nimport org.junit.Test;\n\npublic class DemoTest {}\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	lib := result.Gen[0]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Fatalf("library = %s(%s), want java_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "Demo.java,Helper.java" {
		t.Errorf("library srcs = %q, want Demo.java,Helper.java", got)
	}
	got := common.MustAs[common.ImportSet](result.Imports[0])
	if strings.Join(got.Names, ",") != "com.example.Widget" {
		t.Errorf("library imports = %+v, want [com.example.Widget]", got.Names)
	}
	test := result.Gen[1]
	if test.Kind() != TestKind || test.Name() != "demo_test" {
		t.Fatalf("test = %s(%s), want java_test(demo_test)", test.Kind(), test.Name())
	}
	if testImports := common.MustAs[common.ImportSet](result.Imports[1]); len(testImports.Names) != 0 {
		t.Errorf("test imports = %+v, want empty (JUnit 4 is implicit)", testImports.Names)
	}
}

func TestGenerateTestTarget(t *testing.T) {
	regular := []string{"Demo.java", "DemoTest.java"}
	result := fixture.GenerateAt(t, NewLanguage(), "src/test/java/pkg/demo", map[string]string{
		"src/test/java/pkg/demo/Demo.java":     "package demo;\n\npublic class Demo {}\n",
		"src/test/java/pkg/demo/DemoTest.java": "package demo;\n\nimport com.example.OnlyByTest;\n\npublic class DemoTest {}\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "Demo.java" {
		t.Errorf("library srcs = %q, want Demo.java", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]); len(got.Names) != 0 {
		t.Errorf("library imports = %+v, want empty", got.Names)
	}
	test := result.Gen[1]
	if got := strings.Join(test.AttrStrings("srcs"), ","); got != "DemoTest.java" {
		t.Errorf("test srcs = %q, want DemoTest.java", got)
	}
	if got := test.AttrString("test_class"); got != "demo.DemoTest" {
		t.Errorf("test_class = %q, want demo.DemoTest", got)
	}
	if got := strings.Join(test.AttrStrings("deps"), ","); got != ":demo" {
		t.Errorf("test deps = %q, want :demo", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[1]); strings.Join(got.Names, ",") != "com.example.OnlyByTest" {
		t.Errorf("test imports = %+v, want [com.example.OnlyByTest]", got.Names)
	}
}

func TestMainSourceSetNamesDoNotMakeTests(t *testing.T) {
	for name, c := range map[string]struct {
		pkg, body string
		rules     int
	}{
		"main set helper":      {"src/main/java/demo", "public class FixtureTests {}\n", 1},
		"platform set helper":  {"src/commonMain/java/demo", "public class FixtureTests {}\n", 1},
		"main set with a case": {"src/main/java/demo", "import org.junit.Test;\npublic class FixtureTests { @Test public void runs() {} }\n", 2},
		"outside a source set": {"src/demo/pkg", "public class FixtureTests {}\n", 2},
	} {
		t.Run(name, func(t *testing.T) {
			result := fixture.GenerateAt(t, NewLanguage(), c.pkg, map[string]string{
				c.pkg + "/Demo.java":         "public class Demo {}\n",
				c.pkg + "/FixtureTests.java": c.body,
			}, []string{"Demo.java", "FixtureTests.java"})
			if len(result.Gen) != c.rules {
				t.Fatalf("generated %d rules, want %d", len(result.Gen), c.rules)
			}
		})
	}
}

func TestGenerateTestOnlyDir(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "src/test/java/pkg/demo", map[string]string{
		"src/test/java/pkg/demo/DemoTest.java": "public class DemoTest {}\n",
	}, []string{"DemoTest.java"})
	if len(result.Gen) != 1 || len(result.Imports) != 1 {
		t.Fatalf("generated %d rules and %d import sets, want 1 each", len(result.Gen), len(result.Imports))
	}
	test := result.Gen[0]
	if test.Kind() != TestKind || test.Name() != "demo_test" {
		t.Fatalf("test = %s(%s), want java_test(demo_test)", test.Kind(), test.Name())
	}
	if test.Attr("deps") != nil {
		t.Errorf("test deps = %v, want none without a library", test.AttrStrings("deps"))
	}
	if got := test.AttrString("test_class"); got != "DemoTest" {
		t.Errorf("test_class = %q, want the bare DemoTest", got)
	}
}

func TestGenerateBenchmarkRule(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "src/test/java/pkg/demo", map[string]string{
		"src/test/java/pkg/demo/Demo.java":     "package demo;\n\npublic class Demo {}\n",
		"src/test/java/pkg/demo/SumBench.java": "package demo;\n\nimport org.openjdk.jmh.annotations.Benchmark;\nimport com.example.Widget;\n\npublic class SumBench {\n  @Benchmark\n  public int sum() { return 1; }\n}\n",
	}, []string{"Demo.java", "SumBench.java"})
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want the library and the benchmark", len(result.Gen))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "Demo.java" {
		t.Errorf("library srcs = %q, want Demo.java", got)
	}
	bench := result.Gen[1]
	if bench.Kind() != "java_bench" || bench.Name() != "sum_bench" || bench.Attr("test_class") != nil {
		t.Fatalf("bench = %s(%s), want java_bench(sum_bench) without a test_class", bench.Kind(), bench.Name())
	}
	if got := common.MustAs[common.ImportSet](result.Imports[1]); strings.Join(got.Names, ",") != "com.example.Widget" {
		t.Errorf("bench imports = %+v, want only com.example.Widget", got.Names)
	}
}

func TestGenerateAdoptedBenchmarkDropsJMH(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "src/test/java/pkg/demo/Sum.java", "package demo;\n\nimport org.openjdk.jmh.annotations.Benchmark;\nimport com.example.Widget;\n\npublic class Sum {\n  @Benchmark\n  public int sum() { return 1; }\n}\n")
	existing := rule.EmptyFile("BUILD.bazel", "")
	for _, name := range []string{"sum_bench", "sum_bench_inner"} {
		bench := rule.NewRule("java_bench", name)
		bench.SetAttr("srcs", []string{"Sum.java"})
		bench.Insert(existing)
	}
	existing.Sync()
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "src", "test", "java", "pkg", "demo"),
		Rel:          "src/test/java/pkg/demo",
		RegularFiles: []string{"Sum.java"},
		File:         existing,
	})
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want both benchmarks adopted", len(result.Gen))
	}
	for i, r := range result.Gen {
		if got := common.MustAs[common.ImportSet](result.Imports[i]); strings.Join(got.Names, ",") != "com.example.Widget" {
			t.Errorf("%s imports = %+v, want only com.example.Widget", r.Name(), got.Names)
		}
	}
}

func TestGenerateTestImplicitJUnit(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "src/test/java/pkg/demo", map[string]string{
		"src/test/java/pkg/demo/DemoTest.java": "package demo;\n\nimport static org.junit.Assert.assertEquals;\nimport org.junit.Test;\nimport org.junit.jupiter.api.Assertions;\n\npublic class DemoTest {}\n",
	}, []string{"DemoTest.java"})
	if len(result.Imports) != 1 {
		t.Fatalf("import sets = %d, want 1", len(result.Imports))
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]); strings.Join(got.Names, ",") != "org.junit.jupiter.api.Assertions" {
		t.Errorf("test imports = %+v, want only the jupiter import", got.Names)
	}
}

func TestGenerateTestKeepsHandwrittenOwner(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "src/test/java/pkg/demo/Demo.java", "package demo;\n\npublic class Demo {}\n")
	fixture.Write(t, root, "src/test/java/pkg/demo/DemoTest.java", "package demo;\n\npublic class DemoTest {}\n")
	existing := rule.EmptyFile("BUILD.bazel", "")
	suite := rule.NewRule(TestKind, "suite")
	suite.SetAttr("srcs", []string{"DemoTest.java"})
	suite.Insert(existing)
	existing.Sync()
	lang := NewLanguage()
	result := lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "src", "test", "java", "pkg", "demo"),
		Rel:          "src/test/java/pkg/demo",
		RegularFiles: []string{"Demo.java", "DemoTest.java"},
		File:         existing,
	})
	created := fixture.Created(t, lang, existing, result)
	if len(created) != 1 || created[0].Kind() != LibraryKind {
		t.Fatalf("generated %d rules, want only the library", len(created))
	}
	if len(result.Empty) != 0 {
		t.Errorf("swept %d rules, want the handwritten suite kept", len(result.Empty))
	}
}

func TestGenerateTestKeepsTheTestThatRunsALibraryClass(t *testing.T) {
	const library = "java_library(\n    name = \"tests\",\n    srcs = [\"DemoTest.java\"],\n)\n"
	const runner = "\njava_test(\n    name = \"suite\",\n    test_class = \"demo.DemoTest\",\n    runtime_deps = [\":tests\"],\n)\n"
	sources := map[string]string{"DemoTest.java": "package demo;\n\npublic class DemoTest {}\n"}
	fixture.RerunAt(t, NewLanguage, "src/test/java/pkg/demo", library+runner,
		fixture.Step{Write: sources, Want: map[string]string{"demo_test": "", "suite.runtime_deps": `[":tests"]`}},
		fixture.Step{Replace: "demo.DemoTest", New: "demo.Other", Want: map[string]string{"demo_test.srcs": `["DemoTest.java"]`}})
}

func TestGenerateTestMainAllowed(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "src/test/java/pkg/demo", map[string]string{
		"src/test/java/pkg/demo/Demo.java":     "package demo;\n\npublic class Demo {}\n",
		"src/test/java/pkg/demo/DemoTest.java": "package demo;\n\npublic class DemoTest {\n  public static void main(String[] args) {}\n}\n",
	}, []string{"Demo.java", "DemoTest.java"})
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want 2", len(result.Gen))
	}
}

func TestGenerateMainKeepsHandwrittenBinary(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "src/test/java/pkg/demo/Demo.java", "package demo;\n\npublic class Demo {}\n")
	fixture.Write(t, root, "src/test/java/pkg/demo/Main.java", "package demo;\n\npublic class Main {\n  public static void main(String[] args) {}\n}\n")
	existing := rule.EmptyFile("BUILD.bazel", "")
	bin := rule.NewRule("java_binary", "cli")
	bin.SetAttr("srcs", []string{"Main.java"})
	bin.Insert(existing)
	existing.Sync()
	lang := NewLanguage()
	result := lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "src", "test", "java", "pkg", "demo"),
		Rel:          "src/test/java/pkg/demo",
		RegularFiles: []string{"Demo.java", "Main.java"},
		File:         existing,
	})
	created := fixture.Created(t, lang, existing, result)
	if len(created) != 1 || created[0].Kind() != LibraryKind {
		t.Fatalf("generated %d rules, want only the library", len(created))
	}
	if got := created[0].AttrStrings("srcs"); strings.Join(got, ",") != "Demo.java" {
		t.Errorf("srcs = %v, want only Demo.java", got)
	}
	if len(result.Empty) != 0 {
		t.Errorf("swept %d rules, want the handwritten binary kept", len(result.Empty))
	}
}

func TestGenerateMainFollowsSources(t *testing.T) {
	const body = " {\n  public static void main(String[] args) {}\n}\n"
	fixture.RerunAt(t, NewLanguage, "src/test/java/pkg/demo", "",
		fixture.Step{Write: map[string]string{"Main.java": "package demo;\nclass Main" + body}, Want: map[string]string{"demo.srcs": `["Main.java"]`, "Main": BinaryKind, "Main.main_class": `"demo.Main"`, "Main.runtime_deps": `[":demo"]`, "Main.srcs": ""}},
		fixture.Step{Write: map[string]string{"Tool.java": "package demo;\nclass Tool" + body}, Want: map[string]string{"demo.srcs": `["Main.java","Tool.java"]`, "Tool.main_class": `"demo.Tool"`, "Main": BinaryKind}},
		fixture.Step{Write: map[string]string{"Main.java": "package moved;\nclass Main" + body, "Tool.java": "package moved;\nclass Tool" + body}, Want: map[string]string{"Main.main_class": `"moved.Main"`, "Tool.main_class": `"moved.Tool"`}},
		fixture.Step{Replace: `main_class = "moved.Main"`, New: `main_class = "moved.Launcher"`, Want: map[string]string{"Main.main_class": `"moved.Launcher"`, "Main_bin": ""}},
		fixture.Step{Write: map[string]string{"Tool.java": "package moved;\nclass Tool extends Main {}\n"}, Want: map[string]string{"Tool": BinaryKind}},
		fixture.Step{Remove: []string{"Main.java", "Tool.java"}, Want: map[string]string{"demo": "", "Tool": "", "Main": BinaryKind}},
	)
}

func TestGenerateMainMovesBetweenClasses(t *testing.T) {
	const (
		main   = "  public static void main(String[] args) {}\n"
		outer  = "package demo;\nclass Tool {\n" + main + "}\n"
		nested = "package demo;\nclass Tool {\n  static class Cli {\n" + main + "  }\n}\n"
		both   = "package demo;\nclass Tool {\n" + main + "  static class Cli {\n" + main + "  }\n}\n"
	)
	fixture.RerunAt(t, NewLanguage, "src/test/java/pkg/demo", "",
		fixture.Step{Write: map[string]string{"Tool.java": nested}, Want: map[string]string{"Tool.main_class": `"demo.Tool$Cli"`}},
		fixture.Step{Write: map[string]string{"Tool.java": both}, Want: map[string]string{"Tool.main_class": `"demo.Tool$Cli"`}},
		fixture.Step{Write: map[string]string{"Tool.java": outer}, Want: map[string]string{"Tool.main_class": `"demo.Tool"`}},
		fixture.Step{Write: map[string]string{"Tool.java": nested}, Want: map[string]string{"Tool.main_class": `"demo.Tool$Cli"`, "Tool_bin": ""}},
	)
}

func TestGenerateMainInClassWithOtherName(t *testing.T) {
	const bar = "package demo;\nclass Bar {\n  public static void main(String[] args) {}\n}\n"
	created := fixture.Step{Write: map[string]string{"Foo.java": bar}, Want: map[string]string{"Foo.main_class": `"demo.Bar"`, "demo.srcs": `["Foo.java"]`}}
	for name, step := range map[string]fixture.Step{
		"file deleted": {Remove: []string{"Foo.java"}, Write: map[string]string{"Keep.java": "package demo;\nclass Keep {}\n"}, Want: map[string]string{"demo.srcs": `["Keep.java"]`, "Foo": BinaryKind}},
		"file renamed": {Remove: []string{"Foo.java"}, Write: map[string]string{"Bar.java": bar}, Want: map[string]string{"demo.srcs": `["Bar.java"]`, "Foo.main_class": `"demo.Bar"`, "Bar": ""}},
	} {
		t.Run(name, func(t *testing.T) { fixture.RerunAt(t, NewLanguage, "src/test/java/pkg/demo", "", created, step) })
	}
}

func TestGenerateMainKeepsBinaryOfRenamedSource(t *testing.T) {
	const foo = "package demo;\nclass Foo {\n  public static void main(String[] args) {}\n}\n"
	fixture.RerunAt(t, NewLanguage, "src/test/java/pkg/demo", "",
		fixture.Step{Write: map[string]string{"Foo.java": foo}, Want: map[string]string{"Foo.main_class": `"demo.Foo"`}},
		fixture.Step{Remove: []string{"Foo.java"}, Write: map[string]string{"Baz.java": foo}, Want: map[string]string{"demo.srcs": `["Baz.java"]`, "Foo.main_class": `"demo.Foo"`, "Baz": ""}},
	)
}

func TestGenerateMainKeepsHandwrittenClassBinary(t *testing.T) {
	const main = "package demo;\nclass Main {\n  public static void main(String[] args) {}\n}\n"
	for _, tc := range []struct{ name, build, binary string }{
		{"renamed", "java_binary(\n    name = \"cli\",\n    main_class = \"demo.Main\",\n    runtime_deps = [\":demo\"],\n)\n", "cli"},
		{"own runtime", "java_binary(\n    name = \"Main\",\n    main_class = \"demo.Main\",\n    runtime_deps = [\n        \":demo\",\n        \"//third_party:tracing\",\n    ],\n)\n", "Main"},
		{"own flags", "java_binary(\n    name = \"Main\",\n    jvm_flags = [\"-Xmx64m\"],\n    main_class = \"demo.Main\",\n    runtime_deps = [\":demo\"],\n)\n", "Main"},
		{"another language", "kotlin_binary(\n    name = \"cli\",\n    main_class = \"demo.Main\",\n    runtime_deps = [\":demo\"],\n)\n", "cli"},
		{"another language with a computed class", "scala_binary(\n    name = \"Main\",\n    main_class = MAIN,\n    runtime_deps = [\":demo\"],\n)\n", "Main"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			kind, _, _ := strings.Cut(tc.build, "(")
			want := map[string]string{"demo.srcs": `["Main.java"]`, "Main": "", "Main_bin": ""}
			want[tc.binary] = kind
			merged := fixture.RerunAt(t, NewLanguage, "src/test/java/pkg/demo", tc.build,
				fixture.Step{Write: map[string]string{"Main.java": main}, Want: want},
				fixture.Step{Write: map[string]string{"Other.java": "package demo;\nclass Other {}\n"}, Remove: []string{"Main.java"}, Want: map[string]string{"demo.srcs": `["Other.java"]`, tc.binary: kind}},
			)
			if got := string(merged.Format()); !strings.Contains(got, tc.build) {
				t.Errorf("the handwritten binary changed in\n%s", got)
			}
			if len(merged.Rules) != 2 {
				t.Errorf("%d rules, want the library and the handwritten binary in\n%s", len(merged.Rules), merged.Format())
			}
		})
	}
}

func TestGenerateMainReportsPackageError(t *testing.T) {
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/Main.java": "package a;\npackage b;\nclass Main {\n  public static void main(String[] args) {}\n}\n",
	}, []string{"Main.java"})
	fixture.WantRefusal(t, got, "java: pkg/demo: parse package Main.java:")
}

func TestGenerateMixedPackagesFail(t *testing.T) {
	regular := []string{"A.java", "B.java"}
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/A.java": "package alpha;\n\npublic class A {}\n",
		"pkg/demo/B.java": "package beta;\n\npublic class B {}\n",
	}, regular)
	fixture.WantRefusal(t, got, "java: pkg/demo: mixed packages alpha, beta in one directory;")
}

func TestImportsIndexLibrarySources(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(LibraryKind, "demo")
	lib.SetAttr("srcs", []string{"Demo.java", "Helper.java", "DemoTest.java", "notes.txt"})
	imports := lang.Imports(&config.Config{}, lib, nil)
	if len(imports) != 3 || imports[0].Lang != languageName || imports[0].Imp != "Demo" || imports[1].Imp != "Helper" || imports[2].Imp != "DemoTest" {
		t.Errorf("imports = %+v, want Demo+Helper+DemoTest identities", imports)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule("filegroup", "demo"), nil); got != nil {
		t.Errorf("other-kind imports = %+v, want nil", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(LibraryKind, "empty"), nil); got != nil {
		t.Errorf("srcless imports = %+v, want nil", got)
	}
}

func TestResolveSkipsStdlibImports(t *testing.T) {
	lang := newSingleLang()
	fixture.ResolveImports(t, lang, LibraryKind, "", nil, "java.util.List")
	if lang.Failed() {
		t.Fatal("a stdlib import was reported")
	}
}

func TestResolveExternalNamespaceUsesMappingAndFailsWhenUnmapped(t *testing.T) {
	setup := func(directives string) (*common.SingleLang, *config.Config, *resolve.RuleIndex) {
		lang := newSingleLang()
		lang.Before(context.Background())
		cfg := fixture.ResolverConfig(t, fixture.DirectivesFile(t, directives).Directives)
		return lang, cfg, resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil })
	}
	imports := common.WrapImportSet([]string{"javax.inject.Inject"})
	from := label.New("", "app", "app")

	lang, cfg, index := setup("# gazelle:resolve java javax.inject @maven//:javax_inject_javax_inject\n")
	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, imports, from)
	if lang.Failed() {
		t.Fatal("a mapped external import was reported")
	}
	if got := r.AttrStrings("deps"); len(got) != 1 || got[0] != "@maven//:javax_inject_javax_inject" {
		t.Fatalf("deps = %v", got)
	}

	for _, directives := range []string{"", "# gazelle:resolve java Inject @maven//:javax_inject_javax_inject\n", "# gazelle:resolve java javax @maven//:javax_inject_javax_inject\n"} {
		lang, cfg, index = setup(directives)
		r = rule.NewRule(LibraryKind, "app")
		lang.Resolve(cfg, index, nil, r, imports, from)
		if !lang.Failed() || len(r.AttrStrings("deps")) != 0 {
			t.Fatalf("%q: an unresolved external import was not reported (deps %v)", directives, r.AttrStrings("deps"))
		}
	}
}

func TestResolveStaticImportUsesDeclaringType(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "util/Widget.java", "package com.example;\npublic class Widget { public static int create() { return 1; } }\n")
	fixture.Write(t, root, "other/create.java", "package other;\npublic class create {}\n")
	lang := newSingleLang()
	lang.Before(context.Background())
	cfg := fixture.ResolverConfig(t, nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	for _, pkg := range []string{"util", "other"} {
		r := rule.NewRule(LibraryKind, pkg)
		src := "Widget.java"
		if pkg == "other" {
			src = "create.java"
		}
		r.SetAttr("srcs", []string{src})
		f, err := rule.LoadData(filepath.Join(root, pkg, "BUILD.bazel"), pkg, nil)
		if err != nil {
			t.Fatal(err)
		}
		index.AddRule(cfg, r, f)
	}
	index.Finish()
	r := rule.NewRule(LibraryKind, "consumer")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"com.example.Widget"}), label.New("", "consumer", "consumer"))
	if lang.Failed() {
		t.Fatal("static import was not resolved")
	}
	if got := r.AttrStrings("deps"); len(got) != 1 || got[0] != "//util" {
		t.Fatalf("deps = %v", got)
	}

	r = rule.NewRule(LibraryKind, "consumer")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"com.missing.Widget"}), label.New("", "consumer", "consumer"))
	if !lang.Failed() {
		t.Fatal("an unresolved declaring type was not reported")
	}
	if got := r.AttrStrings("deps"); len(got) != 0 {
		t.Fatalf("deps = %v", got)
	}
}

func TestResolveQualifiedImportPrefersPackage(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "a/Util.java", "package com.a;\npublic class Util {}\n")
	fixture.Write(t, root, "b/Util.java", "package com.b;\npublic class Util {}\nclass Helper {}\n")
	fixture.Write(t, root, "nested/Outer.java", "package com.a;\npublic class Outer { public static class Inner {} }\n")
	lang := newSingleLang()
	lang.Before(context.Background())
	cfg := fixture.ResolverConfig(t, fixture.DirectivesFile(t, "# gazelle:resolve java com.x @maven//:javax_inject_javax_inject\n").Directives)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	for pkg, src := range map[string]string{"a": "Util.java", "b": "Util.java", "nested": "Outer.java"} {
		r := rule.NewRule(LibraryKind, pkg)
		r.SetAttr("srcs", []string{src})
		f, err := rule.LoadData(filepath.Join(root, pkg, "BUILD.bazel"), pkg, nil)
		if err != nil {
			t.Fatal(err)
		}
		index.AddRule(cfg, r, f)
	}
	index.Finish()
	from := label.New("", "consumer", "consumer")
	for _, tc := range []struct {
		imp  string
		want string
	}{
		{"com.a.Util", "//a"},
		{"com.b.Util", "//b"},
		{"com.a.Outer.Inner", "//nested"},
		{"com.b.Helper", "//b"},
		{"com.b.*", "//b"},
		{"com.a.Outer.*", "//nested"},
		{"com.x.Inject", "@maven//:javax_inject_javax_inject"},
	} {
		r := rule.NewRule(LibraryKind, "consumer")
		lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{tc.imp}), from)
		if got := r.AttrStrings("deps"); len(got) != 1 || got[0] != tc.want {
			t.Errorf("%s: deps = %v, want %s", tc.imp, got, tc.want)
		}
	}
	if lang.Failed() {
		t.Fatal("a qualified import was reported")
	}
	for _, imp := range []string{"Util", "com.a.Missing", "com.x.sub.Inject"} {
		fresh := newSingleLang()
		fresh.Before(context.Background())
		r := rule.NewRule(LibraryKind, "consumer")
		fresh.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{imp}), from)
		if !fresh.Failed() || len(r.AttrStrings("deps")) != 0 {
			t.Errorf("%s: not reported (deps %v)", imp, r.AttrStrings("deps"))
		}
	}
}

func TestGenerateRootPackage(t *testing.T) {
	fixture.CheckRootLibrary(t, NewLanguage(), LibraryKind, map[string]string{"Lib.java": "package lib;\n\npublic class Lib {}\n"}, "Lib.java")
}

func TestResolveQualifiedExternalImport(t *testing.T) {
	for _, tc := range []struct {
		name       string
		directives string
		want       []string
		failed     bool
	}{
		{"mapped", "# gazelle:resolve java javax.inject.Inject @maven//:javax_inject_javax_inject\n", []string{"@maven//:javax_inject_javax_inject"}, false},
		{"unmapped", "", nil, true},
	} {
		lang := newSingleLang()
		lang.Before(context.Background())
		cfg := fixture.ResolverConfig(t, fixture.DirectivesFile(t, tc.directives).Directives)
		index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil })
		r := rule.NewRule(LibraryKind, "app")
		lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"javax.inject.Inject"}), label.New("", "app", "app"))
		if lang.Failed() != tc.failed {
			t.Errorf("%s: failed = %v, want %v", tc.name, lang.Failed(), tc.failed)
		}
		if got := r.AttrStrings("deps"); strings.Join(got, ",") != strings.Join(tc.want, ",") {
			t.Errorf("%s: deps = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestResolveMavenInstall(t *testing.T) {
	fixture.CheckMavenInstall(t, NewLanguage, LibraryKind)
}

func TestTestTargetName(t *testing.T) {
	for in, want := range map[string]string{
		"GreetTest.java":         "greet_test",
		"InvoiceReaderTest.java": "invoice_reader_test",
		"HTTPClientTest.java":    "http_client_test",
	} {
		if got, err := TestTargetName(in); err != nil || got != want {
			t.Errorf("TestTargetName(%q) = %q, %v; want %q", in, got, err, want)
		}
	}
}

func TestIsTestImplicit(t *testing.T) {
	for _, imp := range []string{"org.junit.Test", "org.junit.Assert", "org.junit.runner.RunWith"} {
		if !IsTestImplicit(imp) {
			t.Errorf("IsTestImplicit(%q) = false, want true", imp)
		}
	}
	for _, imp := range []string{"org.junit.jupiter.api.Test", "org.junit.platform.suite.api.Suite", "org.junitx.Foo", "com.example.Test"} {
		if IsTestImplicit(imp) {
			t.Errorf("IsTestImplicit(%q) = true, want false", imp)
		}
	}
	got := Parse([]byte("import static org.junit.Assert.assertEquals;\nimport org.junit.Test;\n")).Imports
	for _, imp := range got {
		if !IsTestImplicit(imp) {
			t.Errorf("parsed JUnit 4 import %q is not implicit", imp)
		}
	}
}

func TestResolveMultiplatformSourceSets(t *testing.T) {
	srcs := make(map[string]string)
	for _, set := range []string{"jvmMain", "nonJvmMain"} {
		srcs["lib/src/"+set+"/java/Buffer.java"] = "package com.acme;\n\npublic class Buffer {}\n"
	}
	lang := newSingleLang()
	r := fixture.ResolveImports(t, lang, LibraryKind, "", srcs, "com.acme.Buffer")
	if deps := r.AttrStrings("deps"); lang.Failed() || !slices.Equal(deps, []string{"//lib/src/jvmMain/java"}) {
		t.Fatalf("deps = %v, errors = %v", deps, lang.Errors())
	}
}

func TestProgramsAndTestsRunWithTheRuntimeBundlesOfTheCatalog(t *testing.T) {
	const (
		lock    = `{"packages": {"com.h2database:h2": ["org.h2"]}}`
		catalog = `[libraries]
h2 = "com.h2database:h2:2.3.232"
launcher = { module = "org.junit.platform:junit-platform-launcher", version = "1.12.0" }

[bundles]
runtime = ["h2"]
testRuntime = ["launcher"]
`
		main = "package demo;\nclass Main {\n  public static void main(String[] args) {}\n}\n"
		test = "package demo;\nimport org.junit.Test;\npublic class MainTest {}\n"
	)
	fixture.RerunAt(t, NewLanguage, "src/test/java/pkg/demo", "",
		fixture.Step{
			Write: map[string]string{"maven_install.json": lock, "gradle/libs.versions.toml": catalog, "Main.java": main, "MainTest.java": test},
			Notices: []string{
				`java_binary "Main" in src/test/java/pkg/demo/BUILD.bazel: added @maven//:com_h2database_h2 to runtime_deps from the runtime and testRuntime bundles of the version catalog`,
				`java_test "main_test" in src/test/java/pkg/demo/BUILD.bazel: added @maven//:com_h2database_h2, @maven//:org_junit_platform_junit_platform_launcher to runtime_deps and deps from the runtime and testRuntime bundles of the version catalog`,
			},
			Resolved: `java_library(
    name = "demo",
    srcs = ["Main.java"],
    visibility = ["//visibility:public"],
)

java_binary(
    name = "Main",
    main_class = "demo.Main",
    runtime_deps = [
        ":demo",
        "@maven//:com_h2database_h2",
    ],
)

java_test(
    name = "main_test",
    srcs = ["MainTest.java"],
    test_class = "demo.MainTest",
    runtime_deps = [
        "@maven//:com_h2database_h2",
        "@maven//:org_junit_platform_junit_platform_launcher",
    ],
    deps = [
        ":demo",
        "@maven//:com_h2database_h2",
        "@maven//:org_junit_platform_junit_platform_launcher",
    ],
)
`,
		},
	)
}

func TestGenerateKeepsALibraryThatLeftTheRuntimeBundle(t *testing.T) {
	const catalog = `[libraries]
h2 = "com.h2database:h2:2.3.232"
postgresql = "org.postgresql:postgresql:42.7.7"

[bundles]
runtime = ["postgresql"]
`
	lock := `{"artifacts": {"com.h2database:h2": {"version": "2.3.232", "shasums": {"jar": "a"}}, "org.postgresql:postgresql": {"version": "42.7.7", "shasums": {"jar": "b"}}}, "packages": {}}`
	written := `java_library(
    name = "demo",
    srcs = ["Main.java"],
    visibility = ["//visibility:public"],
)

java_binary(
    name = "Main",
    main_class = "demo.Main",
    runtime_deps = [
        ":demo",
        "@maven//:com_h2database_h2",
    ],
)
`
	fixture.RerunAt(t, NewLanguage, "src/test/java/pkg/demo", written, fixture.Step{
		Write: map[string]string{"maven_install.json": lock, "gradle/libs.versions.toml": catalog, "Main.java": "package demo;\nclass Main {\n  public static void main(String[] args) {}\n}\n"},
		Notices: []string{
			`java_binary "Main" in src/test/java/pkg/demo/BUILD.bazel: added @maven//:org_postgresql_postgresql to runtime_deps from the runtime and testRuntime bundles of the version catalog`,
		},
		Resolved: `java_library(
    name = "demo",
    srcs = ["Main.java"],
    visibility = ["//visibility:public"],
)

java_binary(
    name = "Main",
    main_class = "demo.Main",
    runtime_deps = [
        ":demo",
        "@maven//:com_h2database_h2",
        "@maven//:org_postgresql_postgresql",
    ],
)
`,
	})
	fixture.RerunAt(t, NewLanguage, "src/test/java/pkg/demo", written, fixture.Step{
		Write: map[string]string{"maven_install.json": `{"artifacts": {"org.postgresql:postgresql": {"version": "42.7.7", "shasums": {"jar": "b"}}}, "packages": {}}`, "gradle/libs.versions.toml": catalog, "Main.java": "package demo;\nclass Main {\n  public static void main(String[] args) {}\n}\n"},
		Notices: []string{
			`java_binary "Main" in src/test/java/pkg/demo/BUILD.bazel: added @maven//:org_postgresql_postgresql to runtime_deps from the runtime and testRuntime bundles of the version catalog`,
		},
		Refused: []string{`java_binary "Main" in src/test/java/pkg/demo/BUILD.bazel: runtime_deps has @maven//:com_h2database_h2, which the maven lock file does not have; delete the line, or add the library back to the version catalog`},
	})
}

func TestSourcesRunTheAnnotationProcessorsOfTheCatalog(t *testing.T) {
	const (
		lock    = `{"packages": {}, "services": {"org.kit:inject": {"javax.annotation.processing.Processor": ["org.kit.Beans"]}}}`
		catalog = `[libraries]
inject = "org.kit:inject:1"
serde = "org.kit:serde:1"

[bundles]
annotationProcessor = ["inject", "serde"]
testAnnotationProcessor = ["inject"]
`
		main = "package demo;\nclass Main {}\n"
		test = "package demo;\nimport org.junit.Test;\npublic class MainTest {}\n"
	)
	fixture.RerunAt(t, NewLanguage, "src/test/java/pkg/demo", `java_library(
    name = "demo",
    srcs = ["Main.java"],
    plugins = ["//tools:own"],
    visibility = ["//visibility:public"],
)
`, fixture.Step{
		Write: map[string]string{"maven_install.json": lock, "gradle/libs.versions.toml": catalog, "Main.java": main, "MainTest.java": test},
		Notices: []string{
			`java_library "demo" in src/test/java/pkg/demo/BUILD.bazel: added :annotation_processors, @maven//:org_kit_inject__java_plugin__org_kit_Beans to plugins from the annotationProcessor and testAnnotationProcessor bundles of the version catalog`,
			`java_test "main_test" in src/test/java/pkg/demo/BUILD.bazel: added @maven//:org_kit_inject__java_plugin__org_kit_Beans to plugins from the annotationProcessor and testAnnotationProcessor bundles of the version catalog`,
		},
		Resolved: `java_library(
    name = "demo",
    srcs = ["Main.java"],
    plugins = [
        "//tools:own",
        ":annotation_processors",
        "@maven//:org_kit_inject__java_plugin__org_kit_Beans",
    ],
    visibility = ["//visibility:public"],
)

java_test(
    name = "main_test",
    srcs = ["MainTest.java"],
    plugins = ["@maven//:org_kit_inject__java_plugin__org_kit_Beans"],
    test_class = "demo.MainTest",
    deps = [":demo"],
)
`,
	})
}

func TestSpringProgramsAndTestsGetTheLibrariesTheFrameworkScans(t *testing.T) {
	const (
		application = "package shop;\nimport org.springframework.boot.autoconfigure.SpringBootApplication;\n@SpringBootApplication\npublic class Shop {\n  public static void main(String[] args) {}\n}\n"
		plain       = "package shop;\npublic class Shop {\n  public static void main(String[] args) {}\n}\n"
		web         = "package shop.web;\npublic class Hello {}\n"
		springTest  = "package shop;\nimport org.junit.Test;\nimport org.springframework.boot.test.context.SpringBootTest;\n@SpringBootTest\npublic class ShopTest {}\n"
		unitTest    = "package shop;\nimport org.junit.Test;\npublic class ShopTest {}\n"
	)
	for _, tc := range []struct {
		name, main, test string
		binary, tests    []string
	}{
		{
			name: "a Spring Boot application", main: application, test: springTest,
			binary: []string{"//src/main/java/shop/web", ":shop"},
			tests:  []string{"//src/main/java/shop", "//src/main/java/shop/web"},
		},
		{name: "a test that starts no application context", main: application, test: unitTest, binary: []string{"//src/main/java/shop/web", ":shop"}},
		{name: "a program that is not a Spring Boot application", main: plain, test: springTest, binary: []string{":shop"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{
				"src/main/java/shop/web/Hello.java": web,
				"src/main/java/shop/Shop.java":      tc.main,
				"src/test/java/shop/ShopTest.java":  tc.test,
			}
			args := fixture.Args(t, "src/main/java/shop/web", files, []string{"Hello.java"})
			args.Config.Exts = map[string]any{}
			common.CacheDirs(args.Config)
			lang := NewLanguage()
			runtimeDeps := func(rel, name, kind string) []string {
				args.Rel, args.Dir, args.RegularFiles = rel, filepath.Join(args.Config.RepoRoot, filepath.FromSlash(rel)), []string{name}
				for _, r := range lang.GenerateRules(args).Gen {
					if r.Kind() == kind {
						return r.AttrStrings("runtime_deps")
					}
				}
				return nil
			}
			runtimeDeps("src/main/java/shop/web", "Hello.java", BinaryKind)
			if got := runtimeDeps("src/main/java/shop", "Shop.java", BinaryKind); !slices.Equal(got, tc.binary) {
				t.Errorf("binary runtime_deps = %q, want %q", got, tc.binary)
			}
			if got := runtimeDeps("src/test/java/shop", "ShopTest.java", TestKind); !slices.Equal(got, tc.tests) {
				t.Errorf("test runtime_deps = %q, want %q", got, tc.tests)
			}
			common.TakeDepNotices()
		})
	}
}

func TestKtorTestsGetTheLibrariesTheApplicationConfigLoads(t *testing.T) {
	const (
		ktorTest = "package shop;\nimport io.ktor.server.testing.ApplicationTestBuilder;\nimport org.junit.Test;\npublic class ShopTest {}\n"
		unitTest = "package shop;\nimport org.junit.Test;\npublic class ShopTest {}\n"
	)
	for _, tc := range []struct {
		name, config, test string
		tests              []string
	}{
		{name: "a test with a config that names modules", config: "application.yaml", test: ktorTest, tests: []string{"//src/main/java/shop"}},
		{name: "a test with a HOCON config", config: "application.conf", test: ktorTest, tests: []string{"//src/main/java/shop"}},
		{name: "a test that starts no application", config: "application.yaml", test: unitTest},
		{name: "a project without an application config", config: "logback.xml", test: ktorTest},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{
				"src/main/java/shop/Shop.java":     "package shop;\npublic class Shop {}\n",
				"src/test/java/shop/ShopTest.java": tc.test,
				"src/main/resources/" + tc.config:  "",
			}
			args := fixture.Args(t, "src/main/java/shop", files, []string{"Shop.java"})
			args.Config.Exts = map[string]any{}
			common.CacheDirs(args.Config)
			lang := NewLanguage()
			lang.GenerateRules(args)
			args.Rel, args.Dir, args.RegularFiles = "src/test/java/shop", filepath.Join(args.Config.RepoRoot, filepath.FromSlash("src/test/java/shop")), []string{"ShopTest.java"}
			var got []string
			for _, r := range lang.GenerateRules(args).Gen {
				if r.Kind() == TestKind {
					got = r.AttrStrings("runtime_deps")
				}
			}
			if !slices.Equal(got, tc.tests) {
				t.Errorf("test runtime_deps = %q, want %q", got, tc.tests)
			}
			common.TakeDepNotices()
		})
	}
}

func TestSpringScanArgumentsNameThePackagesToScan(t *testing.T) {
	const head = "package shop.app;\nimport shop.data.Entity;\n"
	for _, tc := range []struct {
		name, annotation string
		want             []string
	}{
		{name: "base packages", annotation: `@SpringBootApplication(scanBasePackages = {"shop.web", "shop.data"})`, want: []string{"shop.data", "shop.web"}},
		{name: "a package class that is imported", annotation: `@SpringBootApplication(scanBasePackageClasses = Entity.class)`, want: []string{"shop.data"}},
		{name: "a component scan value", annotation: `@ComponentScan("shop.web")`, want: []string{"shop.web"}},
		{name: "an exclude filter", annotation: `@ComponentScan(excludeFilters = @Filter(pattern = "shop.web"))`},
		{name: "another argument", annotation: `@SpringBootApplication(scanBasePackages = "shop.web", exclude = Entity.class)`, want: []string{"shop.web"}},
		{name: "another annotation", annotation: `@Qualifier("shop.web")`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := Parse([]byte(head + tc.annotation + "\npublic class Shop {}\n")).Scans; !slices.Equal(got, tc.want) {
				t.Errorf("Scans = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestUnimportedRClassDependsOnAndroidResources(t *testing.T) {
	written := `load("@rules_dx//android:defs.bzl", "android_resources")

android_resources(
    name = "resources",
    custom_package = "demo",
    manifest = "AndroidManifest.xml",
    resource_files = [],
)
`
	source := "package demo;\n\nclass Screen {\n  int title() {\n    return R.string.app_name;\n  }\n}\n"
	fixture.CheckMergedDepsAt(t, NewLanguage, "pkg/src/main/java/demo", map[string]string{"Screen.java": source}, written, `[":resources"]`)
}
