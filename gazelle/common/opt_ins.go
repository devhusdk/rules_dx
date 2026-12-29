package common

import (
	"slices"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"
	"github.com/bazelbuild/buildtools/build"
)

const optInAttr = "opt_in"

func addOptIns(args language.GenerateArgs, r *rule.Rule, markers []string) {
	if len(markers) == 0 {
		return
	}
	old := writtenRule(args, r)
	if old == nil || old.Attr(optInAttr) == nil {
		r.SetAttr(optInAttr, markers)
		return
	}
	list, literal := old.Attr(optInAttr).(*build.ListExpr)
	if !literal || old.ShouldKeep() || KeptAttr(old, optInAttr) {
		return
	}
	written := old.AttrStrings(optInAttr)
	for _, marker := range markers {
		if !slices.Contains(written, marker) {
			list.List = append(list.List, rule.ExprFromValue(marker))
		}
	}
	old.SetAttr(optInAttr, list)
}
