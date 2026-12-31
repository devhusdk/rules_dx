package haskell

import (
	"reflect"
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func TestGenerateTests(t *testing.T) {
	const main = "module Main (main) where\n\nmain :: IO ()\nmain = pure ()\n"
	const suite = "test-suite spec\n  type: exitcode-stdio-1.0\n  main-is: Main.hs\n  ghc-options: -threaded\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  map[string]string
	}{
		{"a test-suite main", map[string]string{"demo.cabal": suite, "Main.hs": main}, map[string]string{"Main_test": TestKind, "Main_test.srcs": `["Main.hs"]`, "Main_test.ghcopts": `["-threaded"]`, "Main": ""}},
		{"a detailed test-suite", map[string]string{"demo.cabal": "test-suite spec\n  type: detailed-0.9\n  main-is: Main.hs\n", "Main.hs": main}, map[string]string{"Main": BinaryKind, "Main_test": ""}},
		{"an executable", map[string]string{"demo.cabal": "executable demo\n  main-is: Main.hs\n", "Main.hs": main}, map[string]string{"Main": BinaryKind, "Main_test": ""}},
		{"a test file with main", map[string]string{"SlugSpec.hs": "module SlugSpec where\n\nmain :: IO ()\nmain = pure ()\n"}, map[string]string{"SlugSpec": TestKind, "SlugSpec.srcs": `["SlugSpec.hs"]`, "SlugSpec.main_function": `"SlugSpec.main"`}},
		{"a test beside its library", map[string]string{"Slug.hs": "module Slug where\n", "SlugTest.hs": "import Slug\n\nmain :: IO ()\nmain = pure ()\n"}, map[string]string{"demo.srcs": `["Slug.hs"]`, "SlugTest.srcs": `["SlugTest.hs"]`, "SlugTest.deps": `[":demo"]`}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.RerunAt(t, NewLanguage, "test/demo", "", fixture.Step{Write: tc.files, Want: tc.want})
		})
	}
}

func TestAnHspecDiscoverDriverRunsItsSpecs(t *testing.T) {
	result := fixture.GenerateAt(t, NewLanguage(), "test", map[string]string{
		"test/Spec.hs":               "{-# OPTIONS_GHC -F -pgmF hspec-discover #-}\n",
		"test/Shop/CartSpec.hs":      "module Shop.CartSpec (spec) where\n\nimport Shop.Cart\nimport Test.Hspec\n",
		"test/Shop/Deep/SumSpec.hs":  "module Shop.Deep.SumSpec (spec) where\n\nimport Shop.CartSpec (spec)\nimport Test.Hspec\n",
		"test/fixtures/OtherSpec.hs": "module OtherSpec where\n",
	}, []string{"Spec.hs", "Shop/CartSpec.hs", "Shop/Deep/SumSpec.hs", "fixtures/OtherSpec.hs"})
	i := slices.IndexFunc(result.Gen, func(r *rule.Rule) bool { return r.Name() == "Spec" })
	if i < 0 {
		t.Fatalf("no Spec rule in %v", result.Gen)
	}
	got := result.Gen[i]
	for _, check := range []struct {
		attr      string
		got, want any
	}{
		{"srcs", got.AttrStrings("srcs"), []string{"Shop/CartSpec.hs", "Shop/Deep/SumSpec.hs", "Spec.hs"}},
		{"main_file", got.AttrString("main_file"), "Spec.hs"},
		{"tools", got.AttrStrings("tools"), []string{"@hackage//:hspec-discover-exe-hspec-discover"}},
		{"imports", result.Imports[i], common.WrapImportSet([]string{"Shop.Cart", "Test.Hspec", "Test.Hspec.Discover"})},
	} {
		if !reflect.DeepEqual(check.got, check.want) {
			t.Errorf("%s = %v, want %v", check.attr, check.got, check.want)
		}
	}
}

func TestGenerateNamesATestFileThatNothingRuns(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{
			Write:   map[string]string{"SlugSpec.hs": "module SlugSpec where\n"},
			Want:    map[string]string{"SlugSpec": ""},
			Skipped: []string{"pkg/demo/SlugSpec.hs declares no main, so no haskell_test runs it: import it from a test program"},
		},
	)
}
