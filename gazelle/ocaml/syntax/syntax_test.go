package syntax

import (
	"slices"
	"testing"
)

func TestInterfaceModulesListsTheTopLevel(t *testing.T) {
	got := InterfaceModules([]byte("module B : sig module Deep : sig end end\nval x : int\nmodule A (X : S) : T\nmodule type S = sig end\n"))
	if want := []string{"A", "B"}; !slices.Equal(got, want) {
		t.Errorf("modules = %q, want %q", got, want)
	}
}
