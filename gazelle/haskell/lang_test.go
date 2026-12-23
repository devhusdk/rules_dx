package haskell

import (
	"os"
	"path/filepath"
	"reflect"
	"sort"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestGenerateLibrary(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "greet")
	files := map[string]string{
		"Greet.hs":     "module Greet where\nimport Data.List\nimport Util\nimport Data.Aeson\n",
		"Util.hs":      "module Util where\n",
		"GreetSpec.hs": "module GreetSpec where\n",
	}
	regular := treetest.Write(t, dir, files)
	lang := NewLanguage()
	res := lang.GenerateRules(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root}, Dir: dir, Rel: "pkg/greet", RegularFiles: regular,
	})
	if len(res.Gen) != 1 || res.Gen[0].Kind() != LibraryKind || res.Gen[0].Name() != "greet" {
		t.Fatalf("unexpected rules: %v", res.Gen)
	}
	if got, want := res.Gen[0].AttrStrings("srcs"), []string{"Greet.hs", "Util.hs"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("srcs = %v, want %v", got, want)
	}
}

func TestGenerateMain(t *testing.T) {
	const main = "module App where\n\nmain :: IO ()\nmain = pure ()\n"
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"App.hs": main, "Greet.hs": "module Greet where\n"}, Want: map[string]string{"demo.srcs": `["Greet.hs"]`, "App": BinaryKind, "App.srcs": `["App.hs"]`, "App.deps": `[":demo"]`, "App.main_function": `"App.main"`}},
		fixture.Step{Write: map[string]string{"App.hs": strings.Replace(main, "module App", "module Renamed", 1)}, Want: map[string]string{"App.main_function": `"Renamed.main"`}},
		fixture.Step{Replace: `"Renamed.main"`, New: `"Renamed.run"`, Want: map[string]string{"App.main_function": `"Renamed.run"`}},
		fixture.Step{Write: map[string]string{"App.hs": strings.Replace(main, "module App", "module Main", 1)}, Replace: `"Renamed.run"`, New: `"Renamed.main"`, Want: map[string]string{"App.srcs": `["App.hs"]`, "App.main_function": ""}},
		fixture.Step{Remove: []string{"App.hs"}, Want: map[string]string{"demo": LibraryKind, "App": ""}},
	)
}

func TestImportsUseDeclaredModule(t *testing.T) {
	dir := t.TempDir()
	if err := os.MkdirAll(filepath.Join(dir, "Lib"), 0o755); err != nil {
		t.Fatal(err)
	}
	for name, content := range map[string]string{
		"Lib/Utils.hs": "module Lib.Utils where\n",
		"Lib/Bare.hs":  "x = 1\n",
	} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	f := rule.EmptyFile(filepath.Join(dir, "BUILD.bazel"), "")
	r := rule.NewRule(LibraryKind, "lib")
	r.SetAttr("srcs", []string{"Lib/Utils.hs", "Lib/Bare.hs"})
	var got []string
	for _, spec := range NewLanguage().Imports(nil, r, f) {
		got = append(got, spec.Imp)
	}
	sort.Strings(got)
	if want := []string{"Bare", "Lib.Utils"}; !reflect.DeepEqual(got, want) {
		t.Errorf("imports = %v, want %v", got, want)
	}
}

func TestRenamedDirectoryStillGeneratesLibrary(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "bar")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "Foo.hs"), []byte("module Foo where\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	file, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), "pkg/bar",
		[]byte("haskell_library(name = \"foo\", srcs = [\"Foo.hs\"])\n"))
	if err != nil {
		t.Fatal(err)
	}
	res := NewLanguage().GenerateRules(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root}, Dir: dir, Rel: "pkg/bar", File: file, RegularFiles: []string{"Foo.hs"},
	})
	if len(res.Gen) != 1 || res.Gen[0].Name() != "bar" {
		t.Fatalf("generated %v, want the bar library", res.Gen)
	}
	if got, want := res.Gen[0].AttrStrings("srcs"), []string{"Foo.hs"}; !reflect.DeepEqual(got, want) {
		t.Errorf("srcs = %v, want %v", got, want)
	}
}

func TestImportsReportUnreadableSource(t *testing.T) {
	fixture.CheckUnreadableSource(t, NewLanguage, LibraryKind, "srcs", "Greet.hs")
}

func TestGenerateMainImportedBySibling(t *testing.T) {
	const main = "module App where\n\nmain :: IO ()\nmain = pure ()\n"
	for _, tc := range []struct{ file, srcs string }{
		{"Usage.hs", `["App.hs","Usage.hs"]`},
		{"AppTest.hs", `["App.hs"]`},
	} {
		t.Run(tc.file, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, "",
				fixture.Step{Write: map[string]string{"App.hs": main, tc.file: "module " + strings.TrimSuffix(tc.file, ".hs") + " where\n\nimport App\n"}, Want: map[string]string{"demo.srcs": tc.srcs, "App.srcs": `["App.hs"]`, "App.main_function": `"App.main"`}},
			)
		})
	}
}
