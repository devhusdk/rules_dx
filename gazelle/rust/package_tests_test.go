package rust

import (
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func testRoots(result language.GenerateResult) []string {
	var roots []string
	for _, r := range result.Gen {
		if r.Kind() == testKind {
			roots = append(roots, r.Name()+"="+r.AttrString("crate_root"))
		}
	}
	return roots
}

func ruleWithSrcs(kind, name string, srcs ...string) *rule.Rule {
	r := rule.NewRule(kind, name)
	r.SetAttr("srcs", srcs)
	return r
}

func TestPackageTestOwners(t *testing.T) {
	cases := map[string]struct {
		files    map[string]string
		existing []*rule.Rule
		want     []string
	}{
		"the unit test of the crate has the name": {
			files: map[string]string{"src/lib.rs": "#[test]\nfn a() {}\n", "demo_test.rs": ""},
			want:  []string{"demo_unit_test=", "demo_test=demo_test.rs"},
		},
		"a hand-written library compiles the file": {
			files:    map[string]string{"a_test.rs": ""},
			existing: []*rule.Rule{ruleWithSrcs(libraryKind, "a", "a_test.rs")},
		},
		"a macro call owns a file that does not load": {
			files:    map[string]string{"a_test.rs": "mod absent;\n"},
			existing: []*rule.Rule{ruleWithSrcs("wrapper_test", "a", ":a_test.rs")},
		},
		"a file group also names the file of a test": {
			files:    map[string]string{"a_test.rs": ""},
			existing: []*rule.Rule{ruleWithSrcs("filegroup", "files", "a_test.rs"), ruleWithSrcs(testKind, "other", "a_test.rs")},
			want:     []string{"other=a_test.rs"},
		},
		"a test whose module declaration is gone": {
			files:    map[string]string{"a_test.rs": "", "b_test.rs": ""},
			existing: []*rule.Rule{ruleWithSrcs(testKind, "a_test", "a_test.rs", "b_test.rs")},
			want:     []string{"a_test=a_test.rs", "b_test=b_test.rs"},
		},
		"a test shares a source with the library": {
			files: map[string]string{"src/lib.rs": "mod shared;\n", "src/shared.rs": "", "a_test.rs": "#[path = \"src/shared.rs\"]\nmod shared;\n"},
			want:  []string{"a_test=a_test.rs"},
		},
	}
	for name, c := range cases {
		t.Run(name, func(t *testing.T) {
			files := make(map[string]string, len(c.files))
			for file, content := range c.files {
				files["crates/demo/"+file] = content
			}
			if got := testRoots(generateExisting(t, files, c.existing)); !slices.Equal(got, c.want) {
				t.Errorf("tests = %v, want %v", got, c.want)
			}
		})
	}
}

func TestPackageTestWithoutItsModuleFails(t *testing.T) {
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(fixture.Args(t, "crates/demo", map[string]string{"crates/demo/a_test.rs": "mod absent;\n"}, nil)))
	if len(result.Gen) != 0 || len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "orphan module `absent`") {
		t.Errorf("errors = %v, rules = %v", l.errors, result.Gen)
	}
}
