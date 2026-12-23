package fixture

import (
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func CheckBindings(t *testing.T, newLanguage func() language.Language, kind, src string, files map[string]string) {
	t.Helper()
	public := []string{"//visibility:public"}
	for _, tc := range []struct {
		name       string
		marked     bool
		edit       func(library *rule.Rule, bindings []*rule.Rule)
		testonly   bool
		visibility []string
	}{
		{"marked fixture", true, func(library *rule.Rule, bindings []*rule.Rule) {
			for _, r := range append(bindings, library) {
				r.Delete()
			}
		}, true, public},
		{"handwritten library", true, func(*rule.Rule, []*rule.Rule) {}, false, public},
		{"handwritten testonly library", false, func(library *rule.Rule, _ []*rule.Rule) {
			library.SetName("handwritten")
			library.SetAttr("testonly", true)
		}, true, public},
		{"handwritten bindings", false, func(_ *rule.Rule, bindings []*rule.Rule) {
			for _, r := range bindings {
				r.SetAttr("testonly", true)
				r.SetAttr("visibility", []string{"//app:__pkg__"})
			}
		}, true, []string{"//app:__pkg__"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := Args(t, "tests/demo", files, []string{src})
			split := func(file *rule.File) (library *rule.Rule, bindings []*rule.Rule) {
				for _, r := range file.Rules {
					if r.Kind() == kind {
						library = r
					} else {
						bindings = append(bindings, r)
					}
				}
				if library == nil || len(bindings) == 0 {
					t.Fatalf("no %s with bindings in\n%s", kind, file.Format())
				}
				return library, bindings
			}
			file := Merge(t, newLanguage, args, "")
			tc.edit(split(file))
			common.SetFixtureTestonly(args.Config, tc.marked)
			_, bindings := split(Merge(t, newLanguage, args, string(file.Format())))
			for _, r := range bindings {
				if r.AttrBool("testonly") != tc.testonly || !slices.Equal(r.AttrStrings("visibility"), tc.visibility) {
					t.Errorf("%s: testonly = %t, visibility = %q, want %t and %q", r.Name(), r.AttrBool("testonly"), r.AttrStrings("visibility"), tc.testonly, tc.visibility)
				}
			}
		})
	}
}
