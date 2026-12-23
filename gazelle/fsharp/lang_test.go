package fsharp

import (
	"context"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/merger"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func newLang() *common.SingleLang {
	l := NewLanguage().(*common.SingleLang)
	l.Before(context.Background())
	return l
}

func takeErrors(l *common.SingleLang) []string {
	l.AfterResolvingDeps(context.Background())
	return common.Messages(common.Errors.Take())
}

func TestGeneratePackageLevelLibrary(t *testing.T) {
	regular := []string{"Demo.fs", "Helper.fs", "notes.txt"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/Demo.fs":   "namespace Demo\n\nopen Acme.Widget\n\ntype Demo = class end\n",
		"pkg/demo/Helper.fs": "namespace Demo\n\nopen System.Collections.Generic\n\ntype Helper = class end\n",
		"pkg/demo/notes.txt": "not a source\n",
	}, regular)
	if len(result.Gen) != 1 || len(result.Imports) != 1 {
		t.Fatalf("generated %d rules and %d import sets, want 1 each", len(result.Gen), len(result.Imports))
	}
	lib := result.Gen[0]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Fatalf("library = %s(%s), want fsharp_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "Demo.fs,Helper.fs" {
		t.Errorf("library srcs = %q, want Demo.fs,Helper.fs", got)
	}
	got, _ := common.UnwrapImportSet(result.Imports[0])
	if strings.Join(got, ",") != "Acme.Widget" {
		t.Errorf("library imports = %+v, want [Acme.Widget]", got)
	}
}

func generatedSrcs(t *testing.T, files map[string]string) string {
	t.Helper()
	var regular []string
	for name := range files {
		regular = append(regular, strings.TrimPrefix(name, "pkg/demo/"))
	}
	sort.Strings(regular)
	result := fixture.Generate(t, NewLanguage(), files, regular)
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	return strings.Join(result.Gen[0].AttrStrings("srcs"), ",")
}

func TestGenerateDependencyOrder(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/Demo.fs":   "module Demo\n\nlet greet name = \"hello \" + name + Helper.suffix\n",
		"pkg/demo/Helper.fs": "module Helper\n\nlet suffix = \"\"\n",
	})
	if got != "Helper.fs,Demo.fs" {
		t.Errorf("library srcs = %q, want Helper.fs,Demo.fs (dependency first)", got)
	}
}

func TestGenerateChainOrder(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/A.fs": "namespace Demo\n\ntype A =\n    static member Value() = B.Value() + \"a\"\n",
		"pkg/demo/B.fs": "namespace Demo\n\ntype B =\n    static member Value() = C.Value() + \"b\"\n",
		"pkg/demo/C.fs": "namespace Demo\n\ntype C =\n    static member Value() = \"c\"\n",
	})
	if got != "C.fs,B.fs,A.fs" {
		t.Errorf("library srcs = %q, want C.fs,B.fs,A.fs (chain dependency order)", got)
	}
}

func TestGenerateCycleFails(t *testing.T) {
	regular := []string{"A.fs", "B.fs"}
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/A.fs": "namespace Demo\n\ntype A = { b: B option }\n",
		"pkg/demo/B.fs": "namespace Demo\n\ntype B = { a: A option }\n",
	}, regular)
	fixture.WantRefusal(t, got, "fsharp: pkg/demo: cyclic F# compile order among A.fs, B.fs, first edge A.fs -> B.fs (B);")
}

func TestGenerateNestedModule(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/Core.fs": "namespace Demo\n\nmodule Utils =\n    let twice x = x * 2\n\ntype Core = { size: int }\n",
		"pkg/demo/App.fs":  "namespace Demo\n\nmodule App =\n    let run () = Utils.twice 21\n",
	})
	if got != "Core.fs,App.fs" {
		t.Errorf("library srcs = %q, want Core.fs,App.fs", got)
	}
}

func TestGenerateModulePerFile(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/Alpha.fs":  "module Alpha\n\nlet run () = Format.wrap Zeta.value\n",
		"pkg/demo/Zeta.fs":   "module Zeta\n\nlet value = 1\n",
		"pkg/demo/Format.fs": "module Format\n\nlet wrap x = string x\n",
	})
	if got != "Format.fs,Zeta.fs,Alpha.fs" {
		t.Errorf("library srcs = %q, want Format.fs,Zeta.fs,Alpha.fs", got)
	}
}

func TestGenerateDottedModulePerFile(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/App.fs":   "module Demo.App\n\nopen Demo.Types\n\nlet run (o: Order) = o.qty\n",
		"pkg/demo/Model.fs": "module Demo.Types\n\ntype Order = { qty: int }\n",
	})
	if got != "Model.fs,App.fs" {
		t.Errorf("library srcs = %q, want Model.fs,App.fs", got)
	}
}

func TestGenerateModuleRecNextToNamespace(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/Types.fs": "namespace Acme\n\ntype Order = { qty: int }\n",
		"pkg/demo/Demo.fs":  "module rec Acme.Demo\n\nlet run (o: Acme.Order) = o.qty\n",
	})
	if got != "Types.fs,Demo.fs" {
		t.Errorf("library srcs = %q, want Types.fs,Demo.fs", got)
	}
}

func TestGenerateUnqualifiedTypeRef(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/A.fs": "namespace Demo\n\ntype A = { b: Item }\n",
		"pkg/demo/B.fs": "namespace Demo\n\ntype Item = { size: int }\n",
	})
	if got != "B.fs,A.fs" {
		t.Errorf("library srcs = %q, want B.fs,A.fs", got)
	}
}

func TestGenerateSignaturePair(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/Demo.fs":    "module Demo\n\nlet greet name = name + Helper.suffix\n",
		"pkg/demo/Helper.fs":  "module Helper\n\nlet suffix = \"!\"\n",
		"pkg/demo/Helper.fsi": "module Helper\n\nval suffix: string\n",
	})
	if got != "Helper.fsi,Helper.fs,Demo.fs" {
		t.Errorf("library srcs = %q, want Helper.fsi,Helper.fs,Demo.fs", got)
	}
}

func TestGenerateLoneSignatureFails(t *testing.T) {
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/Demo.fs":    "module Demo\n\nlet x = 1\n",
		"pkg/demo/Helper.fsi": "module Helper\n\nval suffix: string\n",
	}, []string{"Demo.fs", "Helper.fsi"})
	fixture.WantRefusal(t, got, "fsharp: pkg/demo: Helper.fsi has no implementation Helper.fs")
}

func TestGenerateNamespaceAndSubmoduleOneGroup(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/Demo.fs":   "namespace Demo\n\ntype Greeter =\n    static member Greet() = Helper.suffix\n",
		"pkg/demo/Helper.fs": "module Demo.Helper\n\nlet suffix = \"!\"\n",
	})
	if got != "Helper.fs,Demo.fs" {
		t.Errorf("library srcs = %q, want Helper.fs,Demo.fs", got)
	}
}

func TestGenerateAmbiguousDeclaredNameIgnored(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/A.fs": "namespace Demo\n\ntype A = { s: Shared }\n",
		"pkg/demo/B.fs": "namespace Demo\n\ntype Shared = int\n",
		"pkg/demo/C.fs": "namespace Demo\n\ntype Shared = string\n",
	})
	if got != "A.fs,B.fs,C.fs" {
		t.Errorf("library srcs = %q, want A.fs,B.fs,C.fs", got)
	}
}

func orderedSources(sources []string, contents map[string][]byte) ([]string, error) {
	parsed := make(map[string]common.ParsedSource, len(contents))
	for src, content := range contents {
		parsed[src] = Parse(content)
	}
	return orderSourcesByDependency(sources, contents, parsed)
}

func TestOrderSourcesByDependencyUnit(t *testing.T) {
	ordered, err := orderedSources(
		[]string{"Demo.fs", "Helper.fs"},
		map[string][]byte{
			"Demo.fs":   []byte("module Demo\n\nlet x = Helper.suffix\n"),
			"Helper.fs": []byte("module Helper\n\nlet suffix = 1\n"),
		},
	)
	if err != nil || strings.Join(ordered, ",") != "Helper.fs,Demo.fs" {
		t.Errorf("orderSourcesByDependency = %v, %v; want Helper.fs,Demo.fs", ordered, err)
	}
	ordered, err = orderedSources(
		[]string{"Demo.fs", "Lib.fs"},
		map[string][]byte{
			"Demo.fs": []byte("namespace Demo\n\nopen Acme.Lib\n"),
			"Lib.fs":  []byte("namespace Acme\n"),
		},
	)
	if err != nil || strings.Join(ordered, ",") != "Lib.fs,Demo.fs" {
		t.Errorf("orderSourcesByDependency open = %v, %v; want Lib.fs,Demo.fs", ordered, err)
	}
	ordered, err = orderedSources(
		[]string{"App.fs", "Model.fs", "Root.fs"},
		map[string][]byte{
			"App.fs":   []byte("module Demo.App\n\nopen Demo.Types.Orders\n\nlet run (o: Order) = o.qty\n"),
			"Model.fs": []byte("module Demo.Types\n\nmodule Orders =\n    type Order = { qty: int }\n"),
			"Root.fs":  []byte("module Root\n\nopen Demo.Types\n\nlet zero: Orders.Order = { qty = 0 }\n"),
		},
	)
	if err != nil || strings.Join(ordered, ",") != "Model.fs,App.fs,Root.fs" {
		t.Errorf("orderSourcesByDependency dotted open = %v, %v; want Model.fs,App.fs,Root.fs", ordered, err)
	}
	if _, err := orderedSources(
		[]string{"A.fs", "B.fs"},
		map[string][]byte{
			"A.fs": []byte("module A\n\nlet x = B.y\n"),
			"B.fs": []byte("module B\n\nlet y = A.x\n"),
		},
	); err == nil || !strings.Contains(err.Error(), "first edge A.fs -> B.fs (B)") {
		t.Errorf("orderSourcesByDependency cycle = %v, want named edge", err)
	}
}

func TestFormattedLibraryKeepsCompileOrder(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/A.fs": "namespace Demo\n\ntype A =\n    static member Value() = B.Value() + \"a\"\n",
		"pkg/demo/B.fs": "namespace Demo\n\ntype B =\n    static member Value() = C.Value() + \"b\"\n",
		"pkg/demo/C.fs": "namespace Demo\n\ntype C =\n    static member Value() = \"c\"\n",
	}, []string{"A.fs", "B.fs", "C.fs"})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	f := rule.EmptyFile("BUILD.bazel", "pkg/demo")
	result.Gen[0].Insert(f)
	out := string(f.Format())
	cIdx := strings.Index(out, "\"C.fs\"")
	bIdx := strings.Index(out, "\"B.fs\"")
	aIdx := strings.Index(out, "\"A.fs\"")
	if cIdx < 0 || bIdx < 0 || aIdx < 0 || !(cIdx < bIdx && bIdx < aIdx) {
		t.Errorf("formatted order wrong, want C,B,A:\n%s", out)
	}
}

func TestGenerateTestSourcesBecomeTestRules(t *testing.T) {
	regular := []string{"Demo.fs", "DemoTest.fs"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/Demo.fs":     "namespace Demo\n\ntype Demo = class end\n",
		"pkg/demo/DemoTest.fs": "namespace Demo\n\nopen Acme.OnlyByTest\n\ntype DemoTest = class end\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "Demo.fs" {
		t.Errorf("library srcs = %q, want Demo.fs", got)
	}
	if got, _ := common.UnwrapImportSet(result.Imports[0]); len(got) != 0 {
		t.Errorf("library imports = %+v, want empty", got)
	}
	test := result.Gen[1]
	if test.Kind() != "fsharp_test" || test.Name() != "demo_test" {
		t.Errorf("test rule = %s(%s), want fsharp_test(demo_test)", test.Kind(), test.Name())
	}
	if got := strings.Join(test.AttrStrings("srcs"), ","); got != "DemoTest.fs" {
		t.Errorf("test srcs = %q, want DemoTest.fs", got)
	}
}

func TestGenerateMainFollowsSources(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"Demo.fs": "namespace Demo\n\ntype Demo = class end\n", "Main.fs": "namespace Demo\n\nmodule Main =\n  [<EntryPoint>]\n  let main _ = 0\n"}, Want: map[string]string{"demo.srcs": `["Demo.fs"]`, "Main": BinaryKind, "Main.srcs": `["Main.fs"]`, "Main.deps": `[":demo"]`}},
		fixture.Step{Write: map[string]string{"Main.fs": "module Other.Main\n\n[<EntryPointAttribute>]\nlet private run _ = 0\n"}, Want: map[string]string{"demo.srcs": `["Demo.fs"]`, "Main": BinaryKind}},
		fixture.Step{Remove: []string{"Main.fs"}, Want: map[string]string{"demo": LibraryKind, "Main": ""}},
	)
}

func TestGenerateMainRefusesInternalNames(t *testing.T) {
	for _, tc := range []struct{ name, main, other, want string }{
		{"module", "module Program\n\n[<EntryPoint>]\nlet main _ = Helper.run ()\n", "module internal Helper\n\nlet run () = 0\n", "Program.fs defines main and gets its own fsharp_binary, which cannot use the internal Helper of Other.fs; make Helper public,"},
		{"opened module", "module Program\n\nopen Acme.Helper\n\n[<EntryPoint>]\nlet main _ = run ()\n", "module internal Acme.Helper\n\nlet run () = 0\n", "cannot use the internal Helper of Other.fs"},
		{"type", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Item.Zero\n", "namespace Acme\n\ntype internal Item() =\n  static member Zero = 0\n", "cannot use the internal Item of Other.fs"},
		{"function", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Other.count ()\n", "module Acme.Other\n\nlet internal count () = 0\n", "cannot use the internal count of Other.fs; make count public,"},
		{"function in an interpolated string", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = String.length $\"{Other.count ()}\"\n", "module Acme.Other\n\nlet internal count () = 0\n", "cannot use the internal count of Other.fs"},
		{"inline function", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Other.count ()\n", "module Acme.Other\n\nlet inline internal count () = 0\n", "cannot use the internal count of Other.fs"},
		{"recursive function", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Other.count ()\n", "module Acme.Other\n\nlet rec internal first () = 0\nand internal count () = 0\n", "cannot use the internal count of Other.fs"},
		{"quoted function", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Other.``the count`` ()\n", "module Acme.Other\n\nlet internal ``the count`` () = 0\n", "cannot use the internal the count of Other.fs"},
		{"tuple", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Other.second\n", "module Acme.Other\n\nlet internal (first, second) = 0, 1\n", "cannot use the internal second of Other.fs"},
		{"active pattern", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = (match 1 with Odd -> 1 | _ -> 0)\n", "module Acme.Other\n\nlet internal (|Even|Odd|) n = if n % 2 = 0 then Even else Odd\n", "cannot use the internal Odd of Other.fs"},
		{"operator", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = 1 +! 2\n", "module Acme.Other\n\nlet internal (+!) a b = a + b\n", "cannot use the internal +! of Other.fs"},
		{"member", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = item.Reset()\n", "namespace Acme\n\ntype Item() =\n  member internal this.Reset() = 0\n", "cannot use the internal Reset of Other.fs"},
		{"static member", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Item.Zero\n", "namespace Acme\n\ntype Item() =\n  static member internal Zero = 0\n", "cannot use the internal Zero of Other.fs"},
		{"setter", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = (item.Size <- 1; 0)\n", "namespace Acme\n\ntype Item() =\n  member val Size = 0 with get, internal set\n", "cannot use the internal Size of Other.fs"},
		{"constructor", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Item() |> ignore; 0\n", "namespace Acme\n\ntype Item internal () =\n  member _.Size = 0\n", "cannot use the internal Item of Other.fs"},
		{"second constructor", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Item(1) |> ignore; 0\n", "namespace Acme\n\ntype Item() =\n  internal new(size: int) = Item()\n", "cannot use the internal Item of Other.fs"},
		{"indexer", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = item.[0]\n", "namespace Acme\n\ntype Box() =\n  member internal _.Item with get (i: int) = i\n", "cannot use the internal Item of Other.fs"},
		{"indented type", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Other.Item.Zero\n", "namespace Acme\n\nmodule Other =\n  type internal Item() =\n    static member Zero = 0\n", "cannot use the internal Item of Other.fs"},
		{"indented private type of the namespace", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = Item.Zero\n", "namespace Acme\n\n  type private Item() =\n    static member Zero = 0\n", "cannot use the internal Item of Other.fs"},
		{"union case", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = (let color = Red in 0)\n", "namespace Acme\n\ntype internal Color =\n  | Red\n  | Green\n", "cannot use the internal Red of Other.fs"},
		{"case of a hidden representation", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = (let color = Green in 0)\n", "namespace Acme\n\ntype Color = internal Red | Green\n", "cannot use the internal Green of Other.fs"},
		{"record field", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = (let item = { Size = 1 } in 0)\n", "namespace Acme\n\ntype internal Item = { Name: string; Size: int }\n", "cannot use the internal Size of Other.fs"},
		{"field of a hidden representation", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = (let item = { Size = 1 } in 0)\n", "namespace Acme\n\ntype Item =\n  internal\n    { Size: int }\n", "cannot use the internal Size of Other.fs"},
		{"module that opens itself", "module Program\n\nopen Acme\n\n[<EntryPoint>]\nlet main _ = count ()\n", "namespace Acme\n\n[<AutoOpen>]\nmodule internal Other =\n  let count () = 0\n", "Program.fs defines main and gets its own fsharp_binary, which cannot use the internal code of Other.fs, and Gazelle cannot tell whether it does; make the code public,"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := fixture.Refuse(t, NewLanguage(), map[string]string{"pkg/demo/Program.fs": tc.main, "pkg/demo/Other.fs": tc.other}, []string{"Other.fs", "Program.fs"})
			fixture.WantRefusal(t, got, tc.want)
		})
	}
}

func TestGenerateMainAcceptsSplit(t *testing.T) {
	const main = "module Demo.Program\n\nopen System.Text\nopen Acme\n\nlet run () = Other.count ()\n\n[<EntryPoint>]\nlet main _ = run ()\n"
	for name, other := range map[string]string{
		"unused internal function":         "module Acme.Other\n\nlet count () = 0\nlet internal reset (count: int) = 0\n",
		"private module that opens itself": "module Acme.Other\n\n[<AutoOpen>]\nmodule private Impl =\n  let zero = 0\n\nlet count () = zero\n",
		"private function":                 "module Acme.Other\n\nlet private run () = 0\nlet count () = run ()\n",
		"name in the header":               "namespace Acme\n\ntype internal Demo() = class end\n\nmodule Other =\n  let count () = 0\n",
		"name of a system module":          "namespace Acme\n\nmodule internal Text =\n  let size = 0\n\nmodule Other =\n  let count () = 0\n",
		"internal in a comment":            "module Acme.Other\n\n// let internal count\nlet count () = 0\n",
	} {
		t.Run(name, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, "",
				fixture.Step{Write: map[string]string{"Program.fs": main, "Other.fs": other}, Want: map[string]string{"demo.srcs": `["Other.fs"]`, "Program.deps": `[":demo"]`}},
			)
		})
	}
}

func TestGenerateMainAndTests(t *testing.T) {
	const run = "let run () = 0\n\n[<EntryPoint>]\nlet main _ = run ()\n"
	const uses = "the test AppTest.fs uses its "
	for _, tc := range []struct{ name, main, test, want string }{
		{"opened module", "module Acme.Program\n\n" + run, "module AppTest\n\nopen Acme.Program\n\nlet result = run ()\n", uses + "Program; move what the test needs to a file without a main"},
		{"module by name", "module Acme.Program\n\n" + run, "module Acme.AppTest\n\nlet result = Program.run ()\n", uses + "Program;"},
		{"module named after the file", run, "module AppTest\n\nlet result = Program.run ()\n", uses + "Program;"},
		{"type", "namespace Acme\n\ntype Options = { Size: int }\n\nmodule Program =\n  [<EntryPoint>]\n  let main _ = 0\n", "module AppTest\n\nopen Acme\n\nlet read (options: Options) = 0\n", uses + "Options;"},
		{"record field", "namespace Acme\n\ntype Options = { Size: int }\n\nmodule Program =\n  [<EntryPoint>]\n  let main _ = 0\n", "module AppTest\n\nopen Acme\n\nlet options = { Size = 1 }\n", uses + "Size;"},
		{"module that opens itself", "namespace Acme\n\n[<AutoOpen>]\nmodule Program =\n  [<EntryPoint>]\n  let main _ = 0\n", "module AppTest\n\nopen Acme\n\nlet result = main [||]\n", "[<AutoOpen>] hides whether the test AppTest.fs uses it; move what the test needs to a file without a main"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := fixture.Refuse(t, NewLanguage(), map[string]string{"pkg/demo/Program.fs": tc.main, "pkg/demo/AppTest.fs": tc.test}, []string{"AppTest.fs", "Program.fs"})
			fixture.WantRefusal(t, got, tc.want)
		})
	}
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"Program.fs": "module Program\n\n" + run, "AppTest.fs": "module AppTest\n\nlet result = 0\n"}, Want: map[string]string{"Program": BinaryKind, "app_test": TestKind}},
	)
}

func TestGenerateMixedPackagesFail(t *testing.T) {
	regular := []string{"A.fs", "B.fs"}
	got := fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/A.fs": "namespace Alpha\n\ntype A = class end\n",
		"pkg/demo/B.fs": "namespace Beta\n\ntype B = class end\n",
	}, regular)
	fixture.WantRefusal(t, got, "fsharp: pkg/demo: mixed packages Alpha, Beta in one directory;")
	got = fixture.Refuse(t, NewLanguage(), map[string]string{
		"pkg/demo/A.fs": "namespace Demo\n\ntype A = class end\n",
		"pkg/demo/B.fs": "module Helper\n\nlet b = 1\n",
	}, regular)
	fixture.WantRefusal(t, got, "fsharp: pkg/demo: mixed packages Demo, global in one directory;")
}

func TestImportsIndexNonTestSources(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(LibraryKind, "demo")
	lib.SetAttr("srcs", []string{"Demo.fs", "Helper.fsi", "Helper.fs", "DemoTest.fs", "notes.txt"})
	imports := lang.Imports(&config.Config{}, lib, nil)
	if len(imports) != 2 || imports[0].Lang != languageName || imports[0].Imp != "Demo" || imports[1].Imp != "Helper" {
		t.Errorf("imports = %+v, want Demo+Helper identities", imports)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule("filegroup", "demo"), nil); got != nil {
		t.Errorf("other-kind imports = %+v, want nil", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(LibraryKind, "empty"), nil); got != nil {
		t.Errorf("srcless imports = %+v, want nil", got)
	}
}

func resolverIndex(lang *common.SingleLang, entries ...struct {
	pkg  string
	name string
},
) *resolve.RuleIndex {
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		if _, ok := lang.Kinds()[r.Kind()]; ok {
			return lang
		}
		return nil
	})
	for _, entry := range entries {
		r := rule.NewRule(LibraryKind, entry.name)
		r.SetAttr("srcs", []string{entry.name + ".fs"})
		index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(entry.pkg, "BUILD.bazel"), entry.pkg))
	}
	index.Finish()
	return index
}

func TestResolveBranches(t *testing.T) {
	l := newLang()
	index := resolverIndex(l,
		struct{ pkg, name string }{"lib/b", "B"},
		struct{ pkg, name string }{"lib/a", "A"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	r := rule.NewRule(LibraryKind, "app")
	l.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"B", "A"}), label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib/a:A,//lib/b:B" {
		t.Errorf("resolved deps = %q", got)
	}

	otherKind := rule.NewRule("filegroup", "other")
	l.Resolve(cfg, index, nil, otherKind, common.WrapImportSet([]string{"A"}), label.New("", "app", "other"))
	if otherKind.Attr("deps") != nil {
		t.Errorf("non-library resolution emitted deps = %v", otherKind.AttrStrings("deps"))
	}

	std := rule.NewRule(LibraryKind, "uses_std")
	l.Resolve(cfg, index, nil, std, common.WrapImportSet([]string{"System.Collections.Generic"}), label.New("", "app", "uses_std"))
	if std.Attr("deps") != nil || l.Failed() {
		t.Errorf("stdlib resolution = %v, failed = %v", std.AttrStrings("deps"), l.Failed())
	}

	hand := rule.NewRule(LibraryKind, "hand")
	hand.SetAttr("deps", []string{":kept"})
	l.Resolve(cfg, index, nil, hand, common.WrapImportSet([]string{"A"}), label.New("", "app", "hand"))
	if got := strings.Join(hand.AttrStrings("deps"), ","); got != "//lib/a:A,:kept" {
		t.Errorf("merged deps = %q", got)
	}

	l.Resolve(cfg, index, nil, rule.NewRule(LibraryKind, "unknown"), common.WrapImportSet([]string{"Unknown"}), label.New("", "app", "unknown"))
	if errs := takeErrors(l); len(errs) != 1 || !strings.Contains(errs[0], "unresolved import") || !strings.Contains(errs[0], `or add "# gazelle:dx_ignore_import fsharp Unknown" to app/BUILD.bazel`) {
		t.Errorf("unresolved errors = %v", errs)
	}
	l.Resolve(cfg, index, nil, r, nil, label.New("", "app", "app"))
}

func TestOrderSourcesByDependencyMissingContent(t *testing.T) {
	ordered, err := orderedSources([]string{"A.fs"}, map[string][]byte{})
	if err != nil || strings.Join(ordered, ",") != "A.fs" {
		t.Errorf("orderSourcesByDependency = %v, %v; want A.fs", ordered, err)
	}
}

func TestResolveAmbiguousFails(t *testing.T) {
	l := newLang()
	index := resolverIndex(l,
		struct{ pkg, name string }{"lib/one", "Dup"},
		struct{ pkg, name string }{"lib/two", "Dup"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	l.Resolve(cfg, index, nil, rule.NewRule(LibraryKind, "app"), common.WrapImportSet([]string{"Dup"}), label.New("", "app", "app"))
	errs := takeErrors(l)
	if len(errs) != 1 || !strings.Contains(errs[0], "ambiguous import") {
		t.Errorf("ambiguous errors = %v", errs)
	}
	if len(errs) == 1 && !strings.Contains(errs[0], `; add "# gazelle:resolve fsharp Dup <label>" to app/BUILD.bazel`) {
		t.Errorf("ambiguous error = %q, want the resolve remedy", errs[0])
	}
}

func TestAspectHintsSurviveRegen(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"pkg/demo/Demo.fs":   "module Demo\n\nlet current () = ()\n",
		"pkg/demo/Helper.fs": "module Helper\n\nlet helper () = ()\n",
	} {
		fixture.Write(t, root, name, content)
	}
	build := `load("@rules_dx//fsharp:defs.bzl", "fsharp_library")

fsharp_library(
    name = "demo",
    srcs = [
        "Demo.fs",
        "Helper.fs",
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
		RegularFiles: []string{"Demo.fs", "Helper.fs"},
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
	fixture.CheckRootLibrary(t, NewLanguage(), LibraryKind, map[string]string{
		"Alpha.fs": "namespace Demo\n\ntype Alpha = class end\n",
		"Beta.fs":  "namespace Demo\n\ntype Beta = class end\n",
	}, "Alpha.fs,Beta.fs")
}

func TestResolveNuGetNamespaceUsesMappingAndFailsWhenUnmapped(t *testing.T) {
	parsed := Parse([]byte("open System.CommandLine\n")).Imports
	if len(parsed) != 1 {
		t.Fatalf("ParseImports = %v, want one import", parsed)
	}
	from := label.New("", "app", "app")

	l := newLang()
	cfg := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "fsharp fsharp " + parsed[0] + " //mapped:dep"}})
	r := rule.NewRule(LibraryKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, common.WrapImportSet(parsed), from)
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//mapped:dep" || l.Failed() {
		t.Fatalf("deps = %q errors = %v", got, takeErrors(l))
	}

	l = newLang()
	cfg = fixture.ResolverConfig(t, nil)
	l.Resolve(cfg, resolverIndex(l), nil, rule.NewRule(LibraryKind, "app"), common.WrapImportSet(parsed), from)
	if errs := takeErrors(l); len(errs) != 1 || !strings.Contains(errs[0], "unresolved import") {
		t.Fatalf("errors = %v, want unresolved import", errs)
	}
}

func TestGenerateOpenTypeOrder(t *testing.T) {
	got := generatedSrcs(t, map[string]string{
		"pkg/demo/Demo.fs": "namespace Acme.Core\n\nopen type Acme.Core.Math\n\ntype Demo = class end\n",
		"pkg/demo/Math.fs": "namespace Acme.Core\n\ntype Math =\n    static member Add(a: int, b: int) = a + b\n",
	})
	if got != "Math.fs,Demo.fs" {
		t.Errorf("library srcs = %q, want Math.fs,Demo.fs", got)
	}
}

func TestResolveNamespaceOpen(t *testing.T) {
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "Core.fs"), []byte("namespace Acme.Layouts\n\ntype Core = class end\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	l := newLang()
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		if _, ok := l.Kinds()[r.Kind()]; ok {
			return l
		}
		return nil
	})
	lib := rule.NewRule(LibraryKind, "layouts")
	lib.SetAttr("srcs", []string{"Core.fs"})
	index.AddRule(config.New(), lib, rule.EmptyFile(filepath.Join(dir, "BUILD.bazel"), "lib"))
	index.Finish()
	cfg := fixture.ResolverConfig(t, nil)
	for _, open := range []string{"Acme.Layouts", "Acme.Layouts.Missing", "Acme.Layouts.Core"} {
		r := rule.NewRule(TestKind, "app_test")
		l.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{open}), label.New("", "app", "app_test"))
		if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib:layouts" {
			t.Errorf("open %s deps = %q, want //lib:layouts", open, got)
		}
	}
	if l.Failed() {
		t.Errorf("unexpected failure: %v", takeErrors(l))
	}
}

func generateWithBuild(t *testing.T, files map[string]string, regular []string, build string) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	for name, content := range files {
		fixture.Write(t, root, name, content)
	}
	f, err := rule.LoadData(filepath.Join(root, "pkg/demo/BUILD.bazel"), "pkg/demo", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	return NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		File:         f,
		RegularFiles: regular,
	})
}

func TestGenerateSkipsExportedMain(t *testing.T) {
	result := generateWithBuild(t, map[string]string{
		"pkg/demo/BenchMain.fs": "module Demo.BenchMain\n\n[<EntryPoint>]\nlet main _ = 0\n",
	}, []string{"BenchMain.fs"}, "exports_files([\"BenchMain.fs\"])\n")
	if len(result.Gen) != 0 {
		t.Errorf("generated %d rules, want none for an exported main source", len(result.Gen))
	}
}

func TestGenerateSkipsSourceNamedByHandwrittenRule(t *testing.T) {
	result := generateWithBuild(t, map[string]string{
		"pkg/demo/Short.fs": "module Short\n\nlet Identity x = x\n",
		"pkg/demo/Demo.fs":  "module Demo\n\nlet d = 1\n",
	}, []string{"Demo.fs", "Short.fs"}, "[genrule(name = \"lint_\" + n, srcs = [\"Short.fs\"], outs = [n], cmd = \"\") for n in [\"a\"]]\n")
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "Demo.fs" {
		t.Errorf("library srcs = %q, want Demo.fs", got)
	}
}

func TestGenerateSkipsSourcesNamedByHandwrittenTest(t *testing.T) {
	result := generateWithBuild(t, map[string]string{
		"pkg/demo/Greeter.fs":         "module Greeter\n\nlet greet x = x\n",
		"pkg/demo/GreeterTest.fs":     "module GreeterTest\n\nlet t = Greeter.greet 1\n",
		"pkg/demo/XunitEntryPoint.fs": "module XunitEntryPoint\n\n[<EntryPoint>]\nlet main _ = 0\n",
	}, []string{"Greeter.fs", "GreeterTest.fs", "XunitEntryPoint.fs"}, "fsharp_test(name = \"greeter_test\", srcs = [\"GreeterTest.fs\", \"XunitEntryPoint.fs\"])\n")
	var libs []string
	for _, r := range result.Gen {
		if r.Kind() == LibraryKind {
			libs = append(libs, strings.Join(r.AttrStrings("srcs"), ","))
		}
	}
	if len(libs) != 1 || libs[0] != "Greeter.fs" {
		t.Errorf("library srcs = %q, want [Greeter.fs]", libs)
	}
}

func TestResolveLockedPackage(t *testing.T) {
	fixture.CheckLockedImports(t, NewLanguage(), fixture.LockedImports{
		Kind:    LibraryKind,
		Lock:    common.LockName("nuget"),
		Content: `{"ecosystem": "nuget", "groups": {"main": [{"name": "Newtonsoft.Json"}]}}`,
		Imports: common.WrapImportSet([]string{"Newtonsoft.Json.Linq"}),
		Deps:    "@nuget//newtonsoft.json",
	})
}
