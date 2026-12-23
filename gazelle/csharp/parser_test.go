package csharp

import (
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestParseImportsSingleType(t *testing.T) {
	got := Parse([]byte("namespace Demo;\n\nusing Acme.Widget;\nusing System.Collections.Generic;\n")).Imports
	want := []string{"Acme.Widget", "System.Collections.Generic"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsAliasAndStatic(t *testing.T) {
	got := Parse([]byte("namespace Demo;\n\nusing static System.Math;\nusing W = Acme.Widget;\n" +
		"using M = System.Collections.Generic.Dictionary<string, System.Text.StringBuilder>;\nusing B = Acme.Box<Acme.Item>;\n")).Imports
	want := []string{"Acme.Box", "Acme.Item", "Acme.Widget", "System", "System.Collections.Generic", "System.Text"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsQualifiedAndTypeTargets(t *testing.T) {
	for source, want := range map[string][]string{
		"using global::Acme.Core;\n":                                {"Acme.Core"},
		"using G = global::Acme.Core.Thing;\n":                      {"Acme.Core.Thing"},
		"extern alias Other;\nusing Other::Acme.Core;\n":            {"Acme.Core"},
		"using @Acme.@event;\n":                                     {"Acme.event"},
		"using Acme /* a */ . Core;\n":                              {"Acme.Core"},
		"using P = (Acme.First.X left, Acme.Second.Y[] right);\n":   {"Acme.First.X", "Acme.Second.Y"},
		"using unsafe R = Acme.Core.Raw*;\n":                        {"Acme.Core.Raw"},
		"using L = Acme.Box<Item, Acme.Pair<Acme.Item, string>>;\n": {"Acme.Box", "Acme.Item", "Acme.Pair"},
		"using I = int;\n":                                          nil,
	} {
		if got := Parse([]byte(source)).Imports; !slices.Equal(got, want) {
			t.Errorf("Parse(%q).Imports = %v, want %v", source, got, want)
		}
	}
}

func TestParseImportsCommentsAndStringsInert(t *testing.T) {
	got := Parse([]byte("namespace Demo;\n\n// using Acme.Commented;\n/* using Acme.Blocked; */\nusing System.Text;\n\nvar s = \"using Acme.Literal;\";\n")).Imports
	want := []string{"System.Text"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsDedupedSorted(t *testing.T) {
	got := Parse([]byte("namespace Demo;\n\nusing Acme.Zeta;\nusing Acme.Alpha;\nusing Acme.Zeta;\n")).Imports
	want := []string{"Acme.Alpha", "Acme.Zeta"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsMultiLineLiteralsInert(t *testing.T) {
	for _, source := range []string{
		"namespace Demo;\n\nclass C { string s = @\"\nusing Ghost.Phantom;\n\"; }\n",
		"namespace Demo;\n\nclass C { string s = $@\"\nusing Ghost.Phantom;\n\"; }\n",
		"namespace Demo;\n\nclass C { string s = \"\"\"\nusing Ghost.Phantom;\n\"\"\"; }\n",
		"namespace Demo;\n\nclass C { string s = @\"\nusing Ghost.Phantom;\n",
	} {
		if got := Parse([]byte(source)).Imports; len(got) != 0 {
			t.Errorf("inert %q: %v", source, got)
		}
	}
}

func TestParseImportsKeepsCodeAfterMultiLineLiteral(t *testing.T) {
	got := Parse([]byte("namespace Demo;\n\nclass C {\n  string s = @\"\nusing Ghost.Phantom;\n\";\n  void Run() { }\n}\n\nusing Acme.Widget;\n")).Imports
	want := []string{"Acme.Widget"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParsePackage(t *testing.T) {
	got, err := fixture.ParsedPackage(Parse([]byte("namespace Acme.Demo;\n\nclass Demo {}\n")))
	if err != nil || got != "Acme.Demo" {
		t.Errorf("package = %q, %v; want Acme.Demo", got, err)
	}
	if pkg, parsedErr := fixture.ParsedPackage(Parse([]byte("namespace Demo;\n\nclass Demo {}\n"))); parsedErr != nil || pkg != "Demo" {
		t.Errorf("package file-scoped = %q, %v; want Demo", pkg, parsedErr)
	}
	if pkg, parsedErr := fixture.ParsedPackage(Parse([]byte("class Demo {}\n"))); parsedErr != nil || pkg != "" {
		t.Errorf("package default = %q, %v; want empty", pkg, parsedErr)
	}
	if _, parsedErr := fixture.ParsedPackage(Parse([]byte("namespace A {}\nnamespace B {}\n"))); parsedErr == nil {
		t.Fatal("Parse succeeded on duplicate namespace declarations")
	}
}

func TestParsePackageReopenedAndEscapedNamespace(t *testing.T) {
	for source, want := range map[string]string{
		"namespace A.B { class C {} }\nnamespace A.B { class D {} }\n":   "A.B",
		"namespace A { namespace B { class C {} } }\nnamespace A.B {}\n": "A.B",
		"namespace @Acme.@class;\nclass C {}\n":                          "Acme.class",
	} {
		if got, err := fixture.ParsedPackage(Parse([]byte(source))); err != nil || got != want {
			t.Errorf("package of %q = %q, %v; want %q", source, got, err, want)
		}
	}
}

func TestParsePackageNestedNamespace(t *testing.T) {
	got, err := fixture.ParsedPackage(Parse([]byte("namespace A {\n  namespace B {\n    class C {}\n  }\n}\n")))
	if err != nil || got != "A.B" {
		t.Errorf("package nested = %q, %v; want A.B", got, err)
	}
	if _, parsedErr := fixture.ParsedPackage(Parse([]byte("namespace A { namespace B {} }\nnamespace C {}\n"))); parsedErr == nil {
		t.Fatal("Parse succeeded on a nested and a sibling namespace")
	}
	if _, parsedErr := fixture.ParsedPackage(Parse([]byte("namespace A {\n  class Y {}\n  namespace B {\n    class X {}\n  }\n}\n"))); parsedErr == nil {
		t.Fatal("Parse succeeded on types in both an outer and a nested namespace")
	}
	if _, parsedErr := fixture.ParsedPackage(Parse([]byte("namespace A {\n  namespace B {\n    class X {}\n  }\n  enum E {}\n}\n"))); parsedErr == nil {
		t.Fatal("Parse succeeded on an outer enum next to a nested namespace")
	}
}

func TestDefinesMain(t *testing.T) {
	if !Parse([]byte("namespace Demo;\n\nclass Main {\n  static void Main(string[] args) {}\n}\n")).Main {
		t.Error("DefinesMain missed a main function")
	}
	if Parse([]byte("namespace Demo;\n\nclass Demo {\n  // static void Main()\n}\n")).Main {
		t.Error("DefinesMain matched a commented main")
	}
	if Parse([]byte("namespace Demo;\n\nclass Demo {\n  void Hello() {}\n}\n")).Main {
		t.Error("DefinesMain matched a library source")
	}
}

func TestDefinesMainSignature(t *testing.T) {
	for member, want := range map[string]bool{
		"private static int Main() => 0;":                                        true,
		"public static async Task<int> Main(params string[] args) { return 0; }": true,
		"static System.Threading.Tasks.Task Main(String[]? args) => Run();":      true,
		"static void @Main(System.String[] @args) {}":                            true,
		"void Main() {}":                                false,
		"static void main() {}":                         false,
		"static void Main(int count) {}":                false,
		"static void Main(string[] args, int count) {}": false,
		"static string Main() => \"\";":                 false,
		"static void Main<T>() {}":                      false,
		"static extern void Main();":                    false,
	} {
		if got := Parse([]byte("class Program {\n  " + member + "\n}\n")).Main; got != want {
			t.Errorf("Main of %q = %v, want %v", member, got, want)
		}
	}
	if Parse([]byte("class Program<T> {\n  static void Main() {}\n}\n")).Main {
		t.Error("a main in a generic class counts, want it ignored")
	}
}

func TestDefinesMainTopLevelStatements(t *testing.T) {
	for _, src := range []string{
		"Console.WriteLine(\"hi\");\n",
		"using System;\n\nConsole.WriteLine(1);\n",
		"\xEF\xBB\xBF#nullable enable\nusing System;\nvar x = 1;\n",
		"global::System.Console.WriteLine();\n",
		"using var x = F();\n",
		"using (var x = F()) {}\n",
		"await using var x = F();\n",
		"[assembly: Foo]\nusing A = System.Text;\nextern alias X;\nglobal using static System.Math;\nint y = 2;\n",
		"return 1;\n",
	} {
		if !Parse([]byte(src)).Main {
			t.Errorf("DefinesMain missed top-level statements: %q", src)
		}
	}
	for _, src := range []string{
		"",
		"using System;\n",
		"namespace A { class B {} }\n",
		"using System;\nnamespace A;\nclass B {}\n",
		"[Serializable]\npublic class B {}\n",
		"[assembly: Foo([1])]\nrecord R(int X);\n",
		"#!/usr/bin/env x\n#nullable enable\ninternal sealed class C {}\n",
		"global using System;\nextern alias Z;\nusing static System.Math;\nenum E {}\n",
		"@class.Run();\n",
	} {
		want := src == "@class.Run();\n"
		if got := Parse([]byte(src)).Main; got != want {
			t.Errorf("Parse(%q).Main = %v, want %v", src, got, want)
		}
	}
}

func TestIsStdLib(t *testing.T) {
	for _, imp := range []string{"System.Collections.Generic", "System.Text", "System", "Microsoft.CSharp.RuntimeBinder"} {
		if !IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = false, want true", imp)
		}
	}
	for _, imp := range []string{"Acme.Widget", "Widget", "Microsoft.Extensions.Logging", "System.CommandLine", "System.IO.Abstractions"} {
		if IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = true, want false", imp)
		}
	}
}

func TestTruncatedLiteralsAndCommentsAreInert(t *testing.T) {
	for _, source := range []string{"/*\nusing Fake.Block;\n*/", "/*\nusing Fake.Unterminated;", "\"escaped\\\" using Fake.String;\"", "\"unterminated\n", "'x'", `'\''`, "'unterminated", "'unterminated\n"} {
		if got := Parse([]byte(source)).Imports; len(got) != 0 {
			t.Errorf("inert %q: %v", source, got)
		}
		if Parse([]byte(source)).Main {
			t.Errorf("unexpected entry point: %q", source)
		}
	}
	if _, err := fixture.ParsedPackage(Parse([]byte("namespace A {}\nnamespace B {}\n"))); err == nil || !strings.Contains(err.Error(), "duplicate namespace") {
		t.Fatalf("duplicate: %v", err)
	}
}

func TestParseImportsGlobalUsing(t *testing.T) {
	got := Parse([]byte("global using Acme.Lib;\nglobal using static Acme.Tools.T;\nglobal using G = Acme.Gen.Thing;\n\nnamespace Demo;\n")).Imports
	want := []string{"Acme.Gen.Thing", "Acme.Lib", "Acme.Tools.T"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestNamespaceIDs(t *testing.T) {
	dir := t.TempDir()
	ids := func(name string) []string {
		t.Helper()
		r := rule.NewRule(LibraryKind, "demo")
		r.SetAttr("srcs", []string{name})
		var got []string
		for _, spec := range NewLanguage().Imports(config.New(), r, &rule.File{Path: filepath.Join(dir, "BUILD.bazel")}) {
			got = append(got, spec.Imp)
		}
		return got
	}
	for _, tc := range []struct {
		name, content string
		want          []string
	}{
		{"Block.cs", "namespace Acme.Lib\n{\n  class Block {}\n}\n", []string{"Acme.Lib", "Acme.Lib.Block"}},
		{"Scoped.cs", "namespace Acme.Lib;\n\nclass Scoped {}\n", []string{"Acme.Lib", "Acme.Lib.Scoped"}},
		{"Bom.cs", "\xEF\xBB\xBFnamespace Acme.Bom;\n\nclass Bom {}\n", []string{"Acme.Bom", "Acme.Bom.Bom"}},
		{"Global.cs", "class Global {}\n", nil},
		{"Twice.cs", "namespace A {}\nnamespace B {}\n", nil},
	} {
		if err := os.WriteFile(filepath.Join(dir, tc.name), []byte(tc.content), 0o644); err != nil {
			t.Fatal(err)
		}
		if got := ids(tc.name); !reflect.DeepEqual(got, tc.want) {
			t.Errorf("Imports(%s) = %v, want %v", tc.name, got, tc.want)
		}
	}
	if got := ids("Missing.cs"); got != nil {
		t.Errorf("Imports(missing) = %v, want nil", got)
	}
}

func TestNamespaceCandidates(t *testing.T) {
	for _, tc := range []struct {
		in   string
		want []string
	}{
		{"A.B.C", []string{"A.B"}},
		{"A.B", []string{"A"}},
		{"A", nil},
		{"", nil},
	} {
		if got := namespaceCandidates(tc.in); !reflect.DeepEqual(got, tc.want) {
			t.Errorf("namespaceCandidates(%q) = %v, want %v", tc.in, got, tc.want)
		}
	}
}

func TestParseReportsPackageMainAndImports(t *testing.T) {
	got := Parse([]byte("namespace Demo;\n\nusing Acme.Widget;\n\nclass Program {\n  static void Main(string[] args) {}\n}\n"))
	if got.Package != "Demo" || got.PackageErr != nil || !got.Main || !reflect.DeepEqual(got.Imports, []string{"Acme.Widget"}) {
		t.Errorf("Parse = %+v", got)
	}
	if duplicate := Parse([]byte("namespace A {}\nnamespace B {}\n")); duplicate.PackageErr == nil || duplicate.Main {
		t.Errorf("Parse duplicate namespace = %+v, want a package error", duplicate)
	}
}
