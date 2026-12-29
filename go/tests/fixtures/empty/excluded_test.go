//go:build ignore

package empty

import "testing"

func TestExcluded(t *testing.T) {
	t.Fatal("a build constraint excludes this file")
}
