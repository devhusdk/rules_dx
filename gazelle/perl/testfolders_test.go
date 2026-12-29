package perl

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
		{"beside the sources", map[string]string{"slug.t": "1;\n"}, []string{"perl: pkg/demo: pkg/demo/slug.t is a test, and it belongs under t/ or xt/: mkdir -p pkg/demo/t && git mv pkg/demo/slug.t pkg/demo/t/slug.t"}},
		{"written rule", map[string]string{"slug.t": "1;\n", "BUILD.bazel": "perl_test(\n    name = \"slug\",\n    srcs = [\"slug.t\"],\n)\n"}, []string{"perl: pkg/demo: pkg/demo/slug.t is a test, and it belongs under t/ or xt/: mkdir -p pkg/demo/t && git mv pkg/demo/slug.t pkg/demo/t/slug.t"}},
		{"in place", map[string]string{"t/slug.t": "1;\n", "xt/author.t": "1;\n", "slug.pl": "1;\n"}, nil},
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

func TestTestFoldersByPath(t *testing.T) {
	for _, tc := range []struct {
		rel  string
		want string
	}{
		{"pkg/t/web", ""},
		{"pkg/xt", ""},
		{"pkg/lib/Demo", "mkdir -p pkg/t/Demo && git mv pkg/lib/Demo/a.t pkg/t/Demo/a.t"},
		{"pkg/tests", "mkdir -p pkg/tests/t && git mv pkg/tests/a.t pkg/tests/t/a.t"},
	} {
		lang := NewLanguage()
		args := fixture.Args(t, tc.rel, nil, []string{"a.t"})
		fixture.Write(t, args.Dir, "a.t", "1;\n")
		lang.GenerateRules(args)
		var want []string
		if tc.want != "" {
			want = []string{"perl: " + tc.rel + ": " + tc.rel + "/a.t is a test, and it belongs under t/ or xt/: " + tc.want}
		}
		fixture.WantRefusals(t, lang, want)
	}
}
