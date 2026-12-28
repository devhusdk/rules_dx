package common

import (
	"slices"
	"testing"
)

func TestEditorModuleNeedsOnlyItsTypes(t *testing.T) {
	for _, tc := range []struct {
		name, manifest, spec string
		required             bool
	}{
		{"types", `{"devDependencies": {"@types/vscode": "1"}}`, "vscode", false},
		{"no types", `{}`, "vscode", true},
		{"types and a package", `{"dependencies": {"vscode": "1"}, "devDependencies": {"@types/vscode": "1"}}`, "vscode", true},
		{"types of a package that runs", `{"devDependencies": {"@types/lodash": "1"}}`, "lodash", true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			c := buildCodeRepo(t, map[string]string{"package.json": tc.manifest})
			if errs := ConfigureExternal(c, "", nil); errs != nil {
				t.Fatal(errs)
			}
			for _, typed := range []bool{true, false} {
				refs := JSNaming{Typed: typed}.resolvable(c, []ImportRef{{Spec: tc.spec, Root: tc.spec}})
				i := slices.IndexFunc(refs, func(ref ImportRef) bool { return ref.Root == tc.spec })
				if i < 0 || refs[i].Optional == tc.required {
					t.Errorf("typed %v: refs = %+v, want required %v", typed, refs, tc.required)
				}
			}
		})
	}
}
