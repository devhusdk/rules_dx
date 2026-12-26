package common

import (
	"fmt"
	"slices"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/buildtools/build"
)

func TestUnneededDepsCostNoGraphWalkWithoutMacros(t *testing.T) {
	from := label.New("", "pkg", "app")
	deps := []string{":dep0"}
	file := rule.EmptyFile("BUILD.bazel", "pkg")
	old := &build.ListExpr{List: []build.Expr{&build.StringExpr{Value: deps[0]}}}
	cost := func(depth int) float64 {
		graph := newBuildGraph()
		for i := range depth {
			graph.edges[label.New("", "pkg", fmt.Sprintf("dep%d", i))] = []label.Label{label.New("", "pkg", fmt.Sprintf("dep%d", i+1))}
		}
		spec := ResolveSpec{Attr: "deps", Reachable: func(label.Label) bool { return false }}
		return testing.AllocsPerRun(20, func() {
			if got := unneededDeps(graph, old, adoptedRule{file: file}, from, spec, deps, nil); !slices.Equal(got, deps) {
				t.Fatalf("unneeded deps = %q, want %q", got, deps)
			}
		})
	}
	if shallow, deep := cost(1), cost(1000); deep > shallow {
		t.Errorf("a graph of 1000 targets costs %v allocations, one of 1 target %v", deep, shallow)
	}
}
