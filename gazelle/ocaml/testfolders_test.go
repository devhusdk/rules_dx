package ocaml

import (
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestMisplacedTestsAreRefused(t *testing.T) {
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  []string
	}{
		{"test beside its library", map[string]string{"slug.ml": "", "slug_test.ml": ""}, []string{"ocaml: pkg/demo: pkg/demo/slug_test.ml is a test, and it belongs under test/ or tests/: mkdir -p pkg/demo/test && git mv pkg/demo/slug_test.ml pkg/demo/test/slug_test.ml"}},
		{"test with an interface", map[string]string{"slug_test.ml": "", "slug_test.mli": ""}, []string{"mkdir -p pkg/demo/test && git mv pkg/demo/slug_test.ml pkg/demo/test/slug_test.ml && git mv pkg/demo/slug_test.mli pkg/demo/test/slug_test.mli"}},
		{"written rule", map[string]string{"slug_test.ml": "", "BUILD.bazel": "ocaml_test(\n    name = \"slug\",\n    main = \"slug_test.ml\",\n)\n"}, []string{"ocaml: pkg/demo: pkg/demo/slug_test.ml is a test, and it belongs under test/ or tests/: mkdir -p pkg/demo/test && git mv pkg/demo/slug_test.ml pkg/demo/test/slug_test.ml"}},
		{"written module", map[string]string{"slug_test.ml": "", "BUILD.bazel": "ocaml_module(\n    name = \"helper\",\n    src = \"slug_test.ml\",\n)\n"}, nil},
		{"declared by dune", map[string]string{"dune": "(test (name slug_test))", "slug_test.ml": ""}, nil},
		{"module of a dune library", map[string]string{"dune": "(library (name demo))", "slug_test.ml": ""}, nil},
		{"inline tests in a module", map[string]string{"slug.ml": "let%test _ = true\n"}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang := NewLanguage()
			args := fixture.Args(t, "pkg/demo", nil, nil)
			for name, content := range tc.files {
				fixture.Write(t, args.Dir, name, content)
				if name != "BUILD.bazel" && !strings.Contains(name, "/") {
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

func TestTestMoveLeavesSourceFolders(t *testing.T) {
	for file, want := range map[string]string{"pkg/a_test.ml": "pkg/test/a_test.ml", "pkg/src/a_test.ml": "pkg/test/a_test.ml", "lib/a_test.ml": "test/a_test.ml"} {
		if got := testMove(file); got != want {
			t.Errorf("testMove(%q) = %q, want %q", file, got, want)
		}
	}
}
