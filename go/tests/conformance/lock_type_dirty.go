package locktypedirty

import "github.com/google/go-cmp/cmp"

func Same() int {
	return cmp.Equal("a", "b")
}
