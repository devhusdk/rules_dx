package haskell

import (
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestMisplacedTestsAreRefused(t *testing.T) {
	const main = "module Main where\n\nmain :: IO ()\nmain = pure ()\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  []string
	}{
		{"spec at the package root", map[string]string{"SlugSpec.hs": main}, []string{"haskell: pkg/demo: pkg/demo/SlugSpec.hs is a test, and it belongs under test/ or tests/: mkdir -p pkg/demo/test && git mv pkg/demo/SlugSpec.hs pkg/demo/test/SlugSpec.hs"}},
		{"written rule", map[string]string{"SlugTests.hs": main, "BUILD.bazel": "haskell_test(\n    name = \"slug\",\n    srcs = [\"SlugTests.hs\"],\n)\n"}, []string{"haskell: pkg/demo: pkg/demo/SlugTests.hs is a test, and it belongs under test/ or tests/: mkdir -p pkg/demo/test && git mv pkg/demo/SlugTests.hs pkg/demo/test/SlugTests.hs"}},
		{"written program", map[string]string{"SlugTest.hs": main, "BUILD.bazel": "haskell_binary(\n    name = \"slug\",\n    srcs = [\"SlugTest.hs\"],\n)\n"}, nil},
		{"inline spec without main", map[string]string{"SlugSpec.hs": "module SlugSpec where\n"}, nil},
		{"declared by a test-suite", map[string]string{"demo.cabal": "test-suite t\n  type: exitcode-stdio-1.0\n  main-is: SlugSpec.hs\n", "SlugSpec.hs": main}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang := NewLanguage()
			args := fixture.Args(t, "pkg/demo", nil, nil)
			for name, content := range tc.files {
				fixture.Write(t, args.Dir, name, content)
				if name != "BUILD.bazel" && !strings.Contains(name, "/") && !strings.HasSuffix(name, ".cabal") {
					args.RegularFiles = append(args.RegularFiles, name)
				}
			}
			if build := tc.files["BUILD.bazel"]; build != "" {
				file, err := rule.LoadData("BUILD.bazel", args.Rel, []byte(build))
				if err != nil {
					t.Fatal(err)
				}
				args.File = file
			}
			lang.GenerateRules(args)
			fixture.WantRefusals(t, lang, tc.want)
		})
	}
}

func TestTestMoveKeepsTheModulePath(t *testing.T) {
	for _, tc := range []struct {
		file, module, want string
	}{
		{"pkg/SlugSpec.hs", "SlugSpec", "pkg/test/SlugSpec.hs"},
		{"pkg/src/Demo/SlugSpec.hs", "Demo.SlugSpec", "pkg/test/Demo/SlugSpec.hs"},
		{"pkg/Demo/SlugSpec.hs", "Demo.SlugSpec", "pkg/test/Demo/SlugSpec.hs"},
		{"pkg/lib/Main.hs", "Main", "pkg/test/Main.hs"},
		{"SlugSpec.hs", "", "test/SlugSpec.hs"},
	} {
		if got := testMove(tc.file, tc.module); got != tc.want {
			t.Errorf("testMove(%q, %q) = %q, want %q", tc.file, tc.module, got, tc.want)
		}
	}
}
