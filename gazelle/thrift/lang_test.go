package thrift

import (
	"reflect"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestParseImports(t *testing.T) {
	got := ParseImports([]byte("include \"b.thrift\"\n// include \"skipped.thrift\"\n# include \"hash.thrift\"\ninclude 'a/c.thrift'\nstruct S {}\n"))
	want := []string{"a/c.thrift", "b.thrift"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestBindings(t *testing.T) {
	fixture.CheckBindings(t, NewLanguage, LibraryKind, "user.thrift", map[string]string{
		"MODULE.bazel":           "bazel_dep(name = \"rules_cc\")\nbazel_dep(name = \"rules_java\")\nbazel_dep(name = \"rules_rust\")\n",
		"tests/demo/user.thrift": "struct User {}\n",
	})
}
