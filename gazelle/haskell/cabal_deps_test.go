package haskell

import (
	"reflect"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestAModuleOfTwoPackagesComesFromTheOneTheCabalFileNames(t *testing.T) {
	both := []label.Label{label.New("hackage", "", "base64"), label.New("hackage", "", "base64-bytestring")}
	for _, tc := range []struct {
		name  string
		cabal string
		want  []label.Label
	}{
		{"one", "library\n  build-depends:\n      base\n    , base64-bytestring >= 1.0 && < 1.3\n  default-language: base64\n", both[1:]},
		{"leading commas", "library\n  Build-Depends: base,\n    -- base64-bytestring,\n    base64 ^>=1.0,\n    text\n", both[:1]},
		{"one per component", "library\n  build-depends: base\n\ntest-suite t\n  build-depends: base64\n", both[:1]},
		{"both", "library\n  build-depends: base64, base64-bytestring\n", both},
		{"neither", "library\n  build-depends: base\n", both},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "demo/demo.cabal", tc.cabal)
			fixture.Write(t, root, "demo/lib/Demo.hs", "module Demo where\n")
			c := &config.Config{RepoRoot: root, Exts: map[string]any{}}
			if got := preferDeclared(c, "demo/lib", both); !reflect.DeepEqual(got, tc.want) {
				t.Errorf("preferDeclared = %v, want %v", got, tc.want)
			}
		})
	}
}
