package haskell

import (
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/linktest"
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
		"Native.hsc":   "module Native where\n#include <math.h>\n",
		"Notes.lhs":    "Notes.\n\n> module Notes where\n",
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
	if got, want := res.Gen[0].AttrStrings("srcs"), []string{"Greet.hs", "Native.hsc", "Notes.lhs", "Util.hs"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("srcs = %v, want %v", got, want)
	}
}

func TestGenerateSkipsTheCabalSetup(t *testing.T) {
	const setup = "import Distribution.Simple\n\nmain :: IO ()\nmain = defaultMain\n"
	const greet = "module Greet where\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  map[string]string
	}{
		{"beside a package", map[string]string{"Setup.hs": setup, "greet.cabal": "", "Greet.hs": greet}, map[string]string{"demo.srcs": `["Greet.hs"]`, "Setup": ""}},
		{"only a package", map[string]string{"Setup.hs": setup, "greet.cabal": ""}, map[string]string{"demo": "", "Setup": ""}},
		{"an hpack package", map[string]string{"Setup.hs": setup, "package.yaml": "", "Greet.hs": greet}, map[string]string{"demo.srcs": `["Greet.hs"]`, "Setup": ""}},
		{"a custom hpack setup", map[string]string{"Setup.hs": "import qualified Distribution.Simple.Setup as Setup\n\nmain :: IO ()\nmain = pure ()\n", "package.yaml": ""}, map[string]string{"demo": "", "Setup": ""}},
		{"a declared Main beside a package", map[string]string{"Setup.hs": "module Main (main) where\n\nmain :: IO ()\nmain = pure ()\n", "greet.cabal": ""}, map[string]string{"demo": "", "Setup": ""}},
		{"a module named Setup beside a package", map[string]string{"Setup.hs": "module Setup where\n", "greet.cabal": "", "Greet.hs": greet}, map[string]string{"demo.srcs": `["Greet.hs","Setup.hs"]`}},
		{"no package", map[string]string{"Setup.hs": "module Setup where\n", "Greet.hs": greet}, map[string]string{"demo.srcs": `["Greet.hs","Setup.hs"]`}},
		{"other name", map[string]string{"SetupGreet.hs": "module SetupGreet where\n", "greet.cabal": ""}, map[string]string{"demo.srcs": `["SetupGreet.hs"]`}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, "", fixture.Step{Write: tc.files, Want: tc.want})
		})
	}
}

func TestGenerateMain(t *testing.T) {
	const main = "module App where\n\nmain :: IO ()\nmain = pure ()\n"
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"App.hs": main, "Greet.hs": "module Greet where\n"}, Want: map[string]string{"demo.srcs": `["Greet.hs"]`, "App": BinaryKind, "App.srcs": `["App.hs"]`, "App.deps": "", "App.main_function": `"App.main"`}},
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

func TestRenamedDirectoryKeepsLibraryName(t *testing.T) {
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
	lang := NewLanguage()
	res := lang.GenerateRules(language.GenerateArgs{
		Config: &config.Config{RepoRoot: root}, Dir: dir, Rel: "pkg/bar", File: file, RegularFiles: []string{"Foo.hs"},
	})
	if created := fixture.Created(t, lang, file, res); len(created) != 0 || len(res.Empty) != 0 {
		t.Fatalf("created %v and removed %v, want the foo library to keep Foo.hs", created, res.Empty)
	}
}

func TestImportsReportUnreadableSource(t *testing.T) {
	fixture.CheckUnreadableSource(t, NewLanguage, LibraryKind, "srcs", "Greet.hs")
}

func TestGenerateMainImportedBySibling(t *testing.T) {
	const main = "module App where\n\nmain :: IO ()\nmain = pure ()\n"
	for _, tc := range []struct {
		file, srcs string
		skipped    []string
	}{
		{"Usage.hs", `["App.hs","Usage.hs"]`, nil},
		{"AppTest.hs", `["App.hs"]`, []string{"pkg/demo/AppTest.hs declares no main, so no haskell_test runs it: import it from a test program"}},
	} {
		t.Run(tc.file, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, "",
				fixture.Step{Write: map[string]string{"App.hs": main, tc.file: "module " + strings.TrimSuffix(tc.file, ".hs") + " where\n\nimport App\n"}, Want: map[string]string{"demo.srcs": tc.srcs, "App.srcs": `["App.hs"]`, "App.main_function": `"App.main"`}, Skipped: tc.skipped},
			)
		})
	}
}

func TestImportsResolveThroughTheLockAndTheBootPackages(t *testing.T) {
	for repo, apparentName := range fixture.RulesDxNames() {
		fixture.CheckLockedImports(t, NewLanguage(), fixture.LockedImports{
			ApparentName: apparentName,
			Kind:         LibraryKind,
			Lock:         common.LockName(ecosystem),
			Content: `{"ecosystem": "cabal", "packages": [
				{"name": "aeson", "provides": ["Data.Aeson"]},
				{"name": "text", "provides": ["Data.Text"]}]}`,
			Imports: common.WrapImportSet([]string{"Control.Monad.State", "Data.Aeson", "Data.List", "Data.Map", "Data.Text"}),
			Deps:    strings.ReplaceAll("@REPO//haskell/lib:base,@REPO//haskell/lib:containers,@REPO//haskell/lib:mtl,@hackage//:aeson,@hackage//:text", "REPO", repo),
		})
	}
}

func TestGenerateFailsOnACabalFileItCannotRead(t *testing.T) {
	args := fixture.Args(t, "pkg/demo", map[string]string{"pkg/demo/Greet.hs": "module Greet where\n"}, []string{"Greet.hs", "greet.cabal"})
	linktest.Link(t, "missing", filepath.Join(args.Dir, "greet.cabal"))
	lang := NewLanguage()
	result := lang.GenerateRules(args)
	errors := common.MustAs[interface{ Errors() []string }](lang).Errors()
	if len(result.Gen) != 0 || len(errors) != 1 || !strings.Contains(errors[0], "greet.cabal") {
		t.Errorf("rules = %d, errors = %q", len(result.Gen), errors)
	}
}

func TestABrokenHaskellFileElsewhereDoesNotFailThisPackage(t *testing.T) {
	args := fixture.Args(t, "pkg/demo", map[string]string{
		"pkg/demo/GreetSpec.hs": "module GreetSpec (spec) where\n",
		"pkg/demo/Greet.hs":     "module Greet where\n",
		"other/Ok.hs":           "module Ok where\n",
	}, []string{"Greet.hs", "GreetSpec.hs"})
	other := filepath.Join(args.Config.RepoRoot, "other")
	for link, target := range map[string]string{".#Foo.hs": "user@host.1", "Gone.hs": "missing", "Loop.hs": "Loop.hs"} {
		linktest.Link(t, target, filepath.Join(other, link))
	}
	lang := NewLanguage()
	result := lang.GenerateRules(args)
	errors := common.MustAs[interface{ Errors() []string }](lang).Errors()
	if len(result.Gen) == 0 || len(errors) != 0 {
		t.Errorf("rules = %d, errors = %q", len(result.Gen), errors)
	}
}

func TestCabalBuildOutputDoesNotStandInForAPathsModule(t *testing.T) {
	files := map[string]string{
		"app.cabal":                        "name: app\n",
		"Main.hs":                          "import Paths_app\n\nmain :: IO ()\nmain = pure ()\n",
		"dist-newstyle/build/Paths_app.hs": "module Paths_app where\n",
	}
	result := fixture.GenerateAt(t, NewLanguage(), "", files, []string{"Main.hs", "app.cabal"})
	if !slices.ContainsFunc(result.Gen, func(r *rule.Rule) bool { return r.Kind() == CabalPathsKind }) {
		t.Errorf("no %s rule in %v", CabalPathsKind, result.Gen)
	}
}

func TestAPackageNamedByNoImportOfItsOwnGetsNoPathsRule(t *testing.T) {
	files := map[string]string{
		"app.cabal":          "name: app\n",
		"Main.hs":            "import Paths_app\n\nmain :: IO ()\nmain = pure ()\n",
		"fixture/app.cabal":  "name: app\n",
		"fixture/src/Lib.hs": "module Lib where\n",
	}
	result := fixture.GenerateAt(t, NewLanguage(), "fixture", files, []string{"app.cabal"})
	if slices.ContainsFunc(result.Gen, func(r *rule.Rule) bool { return r.Kind() == CabalPathsKind }) {
		t.Errorf("unwanted %s rule in %v", CabalPathsKind, result.Gen)
	}
}
