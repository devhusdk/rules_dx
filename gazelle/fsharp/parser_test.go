package fsharp

import (
	"reflect"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

func TestParseImportsSingleType(t *testing.T) {
	got := Parse([]byte("namespace Demo\n\nopen Acme.Widget\nopen System.Collections.Generic\n")).Imports
	want := []string{"Acme.Widget", "System.Collections.Generic"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsCommentsAndStringsInert(t *testing.T) {
	got := Parse([]byte("namespace Demo\n\n// open Acme.Commented\n(* open Acme.Blocked *)\nopen System.Text\n\nlet s = \"open Acme.Literal\"\n")).Imports
	want := []string{"System.Text"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsDedupedSorted(t *testing.T) {
	got := Parse([]byte("namespace Demo\n\nopen Acme.Zeta\nopen Acme.Alpha\nopen Acme.Zeta\n")).Imports
	want := []string{"Acme.Alpha", "Acme.Zeta"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParseImportsMultiLineLiteralsInert(t *testing.T) {
	for _, source := range []string{
		"module Demo\n\nlet s = \"\"\"\nopen Ghost.Phantom\n\"\"\"\n",
		"module Demo\n\nlet s = $\"\"\"\nopen Ghost.Phantom\n\"\"\"\n",
		"module Demo\n\n(*\nopen Ghost.Phantom\n*)\n",
		"module Demo\n\nlet s = \"\"\"\nopen Ghost.Phantom\n",
	} {
		if got := Parse([]byte(source)).Imports; len(got) != 0 {
			t.Errorf("inert %q: %v", source, got)
		}
	}
}

func TestParseImportsKeepsCodeAfterMultiLineLiteral(t *testing.T) {
	got := Parse([]byte("module Demo\n\nlet s = \"\"\"\nopen Ghost.Phantom\n\"\"\"\nlet run () = ()\n\nopen Acme.Widget\n")).Imports
	want := []string{"Acme.Widget"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestParsePackage(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"namespace", "namespace Acme.Demo\n\ntype Demo = class end\n", "Acme.Demo"},
		{"top module", "module Demo\n\nlet x = 1\n", GlobalPackage},
		{"dotted module", "module A.B.M\n\nlet x = 1\n", "A.B"},
		{"no declaration", "let x = 1\n", GlobalPackage},
		{"empty", "", GlobalPackage},
		{"nested module", "namespace Demo\n\nmodule Utils =\n    let x = 1\n", "Demo"},
		{"nested module first", "module Utils =\n    let x = 1\n", GlobalPackage},
		{"module rec", "module rec Acme.Demo\n", "Acme"},
		{"module rec let body", "module rec Acme.Demo\n\nlet x = 1\n", "Acme"},
		{"module internal rec let body", "module internal rec Acme.Demo\n\nlet x = 1\n", "Acme"},
		{"module rec type body", "module rec Acme.Demo\n\ntype A = { B: B }\nand B = { A: int }\n", "Acme"},
		{"module internal rec type body", "module internal rec Acme.Demo\n\ntype A = { B: B }\nand B = { A: int }\n", "Acme"},
		{"attribute module rec", "[<AutoOpen>]\nmodule rec Acme.Demo\n\nlet x = 1\n", "Acme"},
		{"single segment module rec", "module rec Demo\n\nlet x = 1\n", GlobalPackage},
		{"module internal", "module internal Acme.Demo\n", "Acme"},
		{"namespace rec", "namespace rec Acme\n", "Acme"},
		{"attribute line", "[<AutoOpen>]\nmodule Acme.Demo\n", "Acme"},
		{"inline attribute", "[<RequireQualifiedAccess>] module Acme.Demo\n", "Acme"},
		{"directive first", "#nowarn \"40\"\nnamespace Acme\n", "Acme"},
		{"comment first", "// header\n(* block *)\nnamespace Acme\n", "Acme"},
		{"two namespaces", "namespace A\ntype X = int\nnamespace B\n", "A"},
		{"namespace global", "namespace global\n\ntype X = int\n", GlobalPackage},
		{"crlf", "namespace Acme.Demo\r\n\r\ntype X = int\r\n", "Acme.Demo"},
		{"bom", "\xEF\xBB\xBFmodule Acme.Demo\n", "Acme"},
		{"open first", "open System\nlet x = 1\n", GlobalPackage},
	} {
		got, err := fixture.ParsedPackage(Parse([]byte(tc.src)))
		if err != nil || got != tc.want {
			t.Errorf("%s: package = %q, %v; want %q", tc.name, got, err, tc.want)
		}
	}
}

func TestParseDeclaredNames(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		want      []string
	}{
		{"generics", "namespace Demo\n\ntype Box<'T> = { value: 'T }\ntype Pair<'a, 'b>(a: 'a, b: 'b) = class end\n", []string{"Box", "Pair"}},
		{"and", "namespace Demo\n\ntype A =\n    | Leaf\n    | Node of B\nand B = { a: A }\n", []string{"A", "B"}},
		{"let rec and", "namespace Demo\n\nmodule M =\n    let rec f x = g x\n    and g x = f x\nlet rec h x = 0\nand k x = 0\n", []string{"M"}},
		{"access modifiers", "namespace Demo\n\ntype internal Hidden = int\ntype private Secret = int\nmodule internal Utils =\n    let x = 1\n", []string{"Hidden", "Secret", "Utils"}},
		{"struct attribute", "namespace Demo\n\n[<Struct>]\ntype Point = { x: int }\ntype [<Struct>] Size = { w: int }\n", []string{"Point", "Size"}},
		{"exception", "namespace Demo\n\nexception Boom of string\n", []string{"Boom"}},
		{"nested", "namespace Demo\n\nmodule Utils =\n    type Inner = int\n    module Deep =\n        let x = 1\n", []string{"Utils"}},
		{"top module", "module Acme.Helper\n\ntype Inner = int\nmodule Sub =\n    let x = 1\n", []string{"Helper"}},
		{"implicit module", "type Loose = int\n", nil},
		{"commented", "namespace Demo\n\n// type Ghost = int\n(* type Phantom = int *)\nlet s = \"\"\"\ntype Literal = int\n\"\"\"\n", nil},
	} {
		got := ParseDeclaredNames([]byte(tc.src))
		if len(got) == 0 && len(tc.want) == 0 {
			continue
		}
		if !reflect.DeepEqual(got, tc.want) {
			t.Errorf("%s: ParseDeclaredNames = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestParseReferencedNames(t *testing.T) {
	for _, tc := range []struct {
		name, src, pkg string
		want           []string
	}{
		{"dotted head", "namespace Demo\n\nlet x = Helper.suffix + Acme.Widget.Run()\n", "Demo", []string{"Acme", "Helper", "let", "x"}},
		{"own namespace stripped", "namespace Acme.Demo\n\nlet x = Acme.Demo.Helper.suffix\n", "Acme.Demo", []string{"Helper", "let", "x"}},
		{"global keeps head", "module Demo\n\nlet x = Helper.suffix\n", GlobalPackage, []string{"Helper", "let", "x"}},
		{"member access skipped", "namespace Demo\n\nlet y = (f ()).Name\n", "Demo", []string{"f", "let", "y"}},
		{"unqualified type", "namespace Demo\n\ntype A = { b: B }\n", "Demo", []string{"A", "B", "b", "type"}},
		{"comments and strings", "namespace Demo\n\n// Ghost.x\n(* Phantom.y *)\nlet s = \"Literal.z\"\nlet t = \"\"\"\nTriple.w\n\"\"\"\n", "Demo", []string{"let", "s", "t"}},
		{"type variables", "namespace Demo\n\nlet f (x: 'Helper) = x\nlet x' = 1\n", "Demo", []string{"f", "let", "x", "x'"}},
		{"header lines skipped", "namespace Demo\n\nopen Helper\nopen Acme.Widget\n", "Demo", nil},
		{"numbers", "namespace Demo\n\nlet n = 1e5 + 0x1F + 2.0\n", "Demo", []string{"let", "n"}},
		{"interpolation holes", "namespace Demo\n\nlet s = $\"{Helper.run x:N2} {{Ghost.y}}\"\n", "Demo", []string{"Helper", "let", "s", "x"}},
	} {
		got := ParseReferencedNames([]byte(tc.src), tc.pkg)
		if len(got) == 0 && len(tc.want) == 0 {
			continue
		}
		if !reflect.DeepEqual(got, tc.want) {
			t.Errorf("%s: ParseReferencedNames = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestParseFindsTestsAndTopLevelPrograms(t *testing.T) {
	for _, tc := range []struct {
		name, source string
		tests, main  bool
	}{
		{"xunit fact", "module T\n\nopen Xunit\n\n[<Fact>]\nlet a () = ()\n", true, false},
		{"attribute with arguments", "module T\n\n[<Xunit.Theory(Skip = \"x\")>]\nlet a () = ()\n", true, false},
		{"nunit test", "module T\n\n[<TestAttribute>]\nlet a () = ()\n", true, false},
		{"expecto list", "module T\n\nopen Expecto\n\n[<Tests>]\nlet a = testList \"a\" []\n", true, false},
		{"expecto runner", "module M\n\nopen Expecto\n\n[<EntryPoint>]\nlet main a = 0\n", true, true},
		{"expecto helper", "module H\n\nopen Expecto\n\nlet check a = ()\n", false, false},
		{"tests attribute without expecto", "module T\n\n[<Tests>]\nlet a = 1\n", false, false},
		{"library", "module T\n\n[<Literal>]\nlet a = 1\n", false, false},
		{"console template", "// hello\nprintfn \"Hello\"\n", false, true},
		{"only opens", "open System\n", false, false},
		{"empty", "", false, false},
		{"namespace after a directive", "#nowarn \"40\"\nnamespace N\ntype T = class end\n", false, false},
	} {
		if got := Parse([]byte(tc.source)); got.Tests != tc.tests || got.Main != tc.main {
			t.Errorf("%s: Tests = %v, Main = %v", tc.name, got.Tests, got.Main)
		}
	}
}

func TestDefinesMain(t *testing.T) {
	if !Parse([]byte("module Main\n\n[<EntryPoint>]\nlet main _ = 0\n")).Main {
		t.Error("DefinesMain missed an entry point")
	}
	for _, attribute := range []string{"EntryPointAttribute", "FSharp.Core.EntryPoint"} {
		if !Parse([]byte("module Main\n\n[<" + attribute + ">]\nlet run _ = 0\n")).Main {
			t.Errorf("DefinesMain missed [<%s>]", attribute)
		}
	}
	if Parse([]byte("module Demo\n\n// [<EntryPoint>]\nlet x = 1\n")).Main {
		t.Error("DefinesMain matched a commented entry point")
	}
	if Parse([]byte("module Demo\n\nlet x = 1\n")).Main {
		t.Error("DefinesMain matched a library source")
	}
}

func TestMultiplyOperatorIsNotComment(t *testing.T) {
	src := []byte("module App\nlet product xs = List.fold (*) 1 xs\nopen Acme.Core\n[<EntryPoint>]\nlet main _ = 0\n")
	got := Parse(src).Imports
	if !reflect.DeepEqual(got, []string{"Acme.Core"}) {
		t.Errorf("ParseImports = %v, want [Core]", got)
	}
	if !Parse(src).Main {
		t.Error("DefinesMain missed an entry point after (*)")
	}
}

func TestIsStdLib(t *testing.T) {
	for _, imp := range []string{"System.Collections.Generic", "System.Text", "System", "System.IO", "FSharp.Collections", "Microsoft.FSharp.Core", "BenchmarkDotNet.Attributes", "BenchmarkDotNet.Running"} {
		if !IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = false, want true", imp)
		}
	}
	for _, imp := range []string{"Acme.Widget", "Widget", "Microsoft.Extensions.Logging", "System.CommandLine", "FSharp.Compiler.Text", "FSharp.Data.Runtime", "BenchmarkDotNet", "BenchmarkDotNet.Other"} {
		if IsStdLib(imp) {
			t.Errorf("IsStdLib(%q) = true, want false", imp)
		}
	}
}

func TestLiteralAndTruncatedSourceRemainInert(t *testing.T) {
	for _, source := range []string{
		"\"escaped\\\" open Fake.String\"\n", "\"unterminated\n",
		"'x'", `'\''`, "'unterminated", "'unterminated\n",
	} {
		if got := Parse([]byte(source)).Imports; len(got) != 0 {
			t.Errorf("inert %q: %v", source, got)
		}
		if Parse([]byte(source)).Main {
			t.Errorf("unexpected entry point: %q", source)
		}
	}
	if got := normalizeImport(" "); got != "" {
		t.Fatalf("empty import: %q", got)
	}
}

func TestParseImportsTypeVariablesAndPrimes(t *testing.T) {
	source := "namespace Demo\n\nlet f (x: 'a) = x\nlet g<'T> (y: 'T) = y\nlet x' = 1\nlet z'' = 2\nlet c = '\"'\nopen Acme.Widget\n"
	got := Parse([]byte(source)).Imports
	want := []string{"Acme.Widget"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestDefinesMainAfterTypeVariables(t *testing.T) {
	source := "module Program\n\nlet f (x: 'a) = x\nlet x' = 1\n\n[<EntryPoint>]\nlet main argv = 0\n"
	if !Parse([]byte(source)).Main {
		t.Errorf("DefinesMain = false for %q", source)
	}
}

func TestTopModuleRec(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"let body", "module rec Acme.Demo\n\nlet x = 1\n", "Acme.Demo"},
		{"internal let body", "module internal rec Acme.Demo\n\nlet x = 1\n", "Acme.Demo"},
		{"type body", "module rec Acme.Demo\n\ntype A = { B: B }\nand B = { A: int }\n", "Acme.Demo"},
		{"internal type body", "module internal rec Acme.Demo\n\ntype A = { B: B }\nand B = { A: int }\n", "Acme.Demo"},
		{"attribute first", "[<AutoOpen>]\nmodule rec Acme.Demo\n\nlet x = 1\n", "Acme.Demo"},
		{"single segment", "module rec Demo\n\nlet x = 1\n", "Demo"},
	} {
		if got := parsedFacts(tc.src).topModule(); got != tc.want {
			t.Errorf("%s: topModule = %q, want %q", tc.name, got, tc.want)
		}
	}
}

func TestGrammarReadsRecAndOpenType(t *testing.T) {
	src := []byte("module rec Acme.Demo\n\nopen type System.Math\n\nlet x = 1\n")
	tree := treesitter.Parse(grammar(), src)
	defer tree.Release()
	if tree.HasError {
		t.Fatal("parse has errors")
	}
	module := tree.FirstChild(tree.Root, "named_module")
	if module == nil {
		t.Fatal("no named_module at the top of the tree")
	}
	if got := tree.Dotted(tree.FirstChild(module, "long_identifier")); got != "Acme.Demo" {
		t.Errorf("module name = %q, want Acme.Demo", got)
	}
	open := tree.FirstChild(module, "import_decl")
	if open == nil {
		t.Fatal("no import_decl in the module")
	}
	if got := tree.Dotted(tree.FirstChild(open, "long_identifier")); got != "System.Math" {
		t.Errorf("open type path = %q, want System.Math", got)
	}
}

func TestParseImportsOpenType(t *testing.T) {
	got := Parse([]byte("namespace Demo\n\nopen type Acme.Core.Math\nopen type System.Math\nopen System.Text\n")).Imports
	want := []string{"Acme.Core.Math", "System.Math", "System.Text"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
	got = parsedFacts("namespace Demo\n\nopen type System.Collections.Generic.List<int>\nopen type System.Math\n").localOpens()
	want = []string{"System.Collections.Generic.List", "System.Math"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("generic localOpens = %v, want %v", got, want)
	}
}

func TestParseGenericOpenTypeKeepsTheRestOfTheFile(t *testing.T) {
	src := "module Demo.App\n\nopen type Acme.Table<string, List<int>>\nopen Acme.Core\n\n[<EntryPoint>]\nlet main argv = 0\n"
	for _, source := range []string{src, "\xef\xbb\xbf" + src} {
		got := Parse([]byte(source))
		if want := []string{"Acme.Core", "Acme.Table"}; !reflect.DeepEqual(got.Imports, want) {
			t.Errorf("%q: Imports = %v, want %v", source, got.Imports, want)
		}
		if !got.Main {
			t.Errorf("%q: Main = false, want true", source)
		}
	}
}

func TestLocalOpensOpenType(t *testing.T) {
	got := parsedFacts("namespace Demo\n\nopen type Acme.Core.Math\n").localOpens()
	want := []string{"Acme.Core.Math"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("localOpens = %v, want %v", got, want)
	}
}

func TestParseReportsPackageMainAndImports(t *testing.T) {
	got := Parse([]byte("module Demo.App\n\nopen Acme.Widget\n\n[<EntryPoint>]\nlet main _ = 0\n"))
	if got.Package != "Demo" || got.PackageErr != nil || !got.Main || !reflect.DeepEqual(got.Imports, []string{"Acme.Widget"}) {
		t.Errorf("Parse = %+v", got)
	}
}

func parsedFacts(src string) sourceFacts { return common.MustAs[sourceFacts](Parse([]byte(src)).Facts) }
