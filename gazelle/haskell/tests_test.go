package haskell

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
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

func TestGenerateNamesATestFileThatNothingRuns(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{
			Write:   map[string]string{"SlugSpec.hs": "module SlugSpec where\n"},
			Want:    map[string]string{"SlugSpec": ""},
			Skipped: []string{"pkg/demo/SlugSpec.hs declares no main, so no haskell_test runs it: import it from a test program"},
		},
	)
}
