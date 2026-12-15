package common

import (
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/buildtools/build"
)

var sourceAttrs = []string{"srcs", "hdrs", "main", "crate_root"}

func ruleSources(r *rule.Rule) []string {
	var out []string
	for _, attr := range sourceAttrs {
		expr := r.Attr(attr)
		if expr == nil {
			continue
		}
		build.Walk(expr, func(x build.Expr, _ []build.Expr) {
			if s, ok := x.(*build.StringExpr); ok {
				out = append(out, s.Value)
			}
		})
	}
	return out
}

func ConsumesGenerated(file *rule.File, r *rule.Rule) bool {
	if file == nil {
		return false
	}
	produced := make(map[string]bool)
	for _, sibling := range file.Rules {
		if sibling == r {
			continue
		}
		produced[":"+sibling.Name()] = true
		for _, attr := range []string{"out", "outs"} {
			if expr := sibling.Attr(attr); expr != nil {
				build.Walk(expr, func(x build.Expr, _ []build.Expr) {
					if s, ok := x.(*build.StringExpr); ok {
						produced[strings.TrimPrefix(s.Value, ":")] = true
					}
				})
			}
		}
	}
	for _, src := range ruleSources(r) {
		if produced[src] {
			return true
		}
	}
	return false
}

// GenruleOutputs returns the outs of every genrule in file, so a generator can
// accept a source that reads a file the package generates instead of keeping.
func GenruleOutputs(file *rule.File) map[string]bool {
	outs := make(map[string]bool)
	if file == nil {
		return outs
	}
	for _, r := range file.Rules {
		if r.Kind() == "genrule" {
			for _, out := range r.AttrStrings("outs") {
				outs[out] = true
			}
		}
	}
	return outs
}
