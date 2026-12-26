package pkg

import (
	"github.com/bazelbuild/rules_go/go/runfiles"
	"github.com/google/go-cmp/cmp"
)

func Same(a, b string) bool {
	first, err := runfiles.Rlocation(a)
	return err == nil && cmp.Equal(first, b)
}
