package common

import (
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const (
	associatesAttr = "associates"
	associableKey  = "dx_associable"
)

type associable struct {
	staying, written []label.Label
	byHand           bool
}

func listsOwnModule(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
	list, literal := value.(*build.ListExpr)
	if !literal || slices.ContainsFunc(list.List, computedItem) {
		return false
	}
	from := label.New(args.Config.RepoName, args.Rel, r.Name())
	return !slices.ContainsFunc(ListedStrings(list), func(dep string) bool { return !seesInternals(from, CanonicalLabel(from, dep)) })
}

func seesInternals(from, dep label.Label) bool {
	return testsOwnModule(from, dep) || variantOfOwnModule(from, dep)
}

func rememberAssociable(args language.GenerateArgs, gen []*rule.Rule) {
	graph := buildGraphOf(args.Config)
	for _, r := range gen {
		graph.kinds[label.New("", args.Rel, r.Name())] = r.Kind()
	}
	for r, old := range regenerated(args.File, gen) {
		from := label.New(args.Config.RepoName, args.Rel, r.Name())
		state := associable{staying: canonicalLabels(from, stayingDeps(args.File, old.Attr("deps")))}
		if written := old.Attr(associatesAttr); written != nil && (KeptAttr(old, associatesAttr) || !listsOwnModule(args, old, written)) {
			state.byHand, state.written = true, canonicalLabels(from, ExprSources(args.File, written))
			r.SetAttr(associatesAttr, writtenExpr{written})
		}
		r.SetPrivateAttr(associableKey, state)
	}
}

func stayingDeps(file *rule.File, deps build.Expr) []string {
	list, selects, ok := splitSelects(deps)
	if !ok || slices.ContainsFunc(list.List, computedItem) {
		return ExprSources(file, deps)
	}
	var staying []string
	for _, item := range list.List {
		if rule.ShouldKeep(item) {
			staying = append(staying, ExprSources(file, item)...)
		}
	}
	for _, sel := range selects {
		staying = append(staying, ExprSources(file, sel)...)
	}
	return staying
}

func (g *buildGraph) splitAssociates(r *rule.Rule, from label.Label, libraryKind string, deps []string) (associates, others []string) {
	state := As[associable](r.PrivateAttr(associableKey))
	foreign := func(actual label.Label) bool { return g.kinds[actual] != libraryKind || !seesInternals(from, actual) }
	for _, dep := range deps {
		target := CanonicalLabel(from, dep)
		switch {
		case slices.Contains(state.written, target):
		case state.byHand || slices.Contains(state.staying, target) || slices.ContainsFunc(g.actual(target), foreign):
			others = append(others, dep)
		default:
			associates = append(associates, dep)
		}
	}
	return associates, others
}
