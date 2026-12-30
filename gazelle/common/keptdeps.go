package common

import (
	"os"
	"path/filepath"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	bzl "github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common/broken"
)

const keptDepsAttr = "_kept_deps"

var dependencyAttrs = []string{"deps", "runtime_deps", "exports"}

type keptDeps struct {
	attrs map[string]bzl.Expr
	whole bool
}

func HoldDepsOfBrokenSources(args language.GenerateArgs, generated []*rule.Rule) {
	graph := buildGraphOf(args.Config)
	listed := generated
	if args.File != nil {
		listed = slices.Concat(generated, args.File.Rules)
	}
	if slices.ContainsFunc(args.RegularFiles, func(file string) bool { return isBroken(args.Dir, file) }) ||
		slices.ContainsFunc(listed, func(r *rule.Rule) bool { return listsBroken(args, r) }) {
		if graph.broken == nil {
			graph.broken = make(map[string]bool)
		}
		graph.broken[args.Rel] = true
	}
	if args.File == nil {
		return
	}
	for _, r := range generated {
		old := ExistingNamed(args.File, r.Name())
		if old == nil {
			continue
		}
		kept := keptDeps{attrs: make(map[string]bzl.Expr), whole: graph.broken[args.Rel]}
		for _, attr := range dependencyAttrs {
			if expr := old.Attr(attr); expr != nil {
				kept.attrs[attr] = expr
			}
		}
		r.SetPrivateAttr(keptDepsAttr, kept)
	}
}

func ExistingNamed(file *rule.File, name string) *rule.Rule {
	at := slices.IndexFunc(file.Rules, func(r *rule.Rule) bool { return r.Name() == name })
	if at < 0 {
		return nil
	}
	return file.Rules[at]
}

func listsBroken(args language.GenerateArgs, r *rule.Rule) bool {
	return slices.ContainsFunc(sourceAttrs, func(attr string) bool {
		return slices.ContainsFunc(LocalSources(args.File, r, attr), func(src string) bool { return isBroken(args.Dir, src) })
	})
}

func isBroken(dir, file string) bool {
	if !broken.Any() {
		return false
	}
	content, err := os.ReadFile(filepath.Join(dir, filepath.FromSlash(file)))
	return err == nil && brokenContent(content)
}

func brokenContent(content []byte) bool {
	return broken.Is(content) || broken.Is(StripBOM(content))
}

func KeepDeps(c *config.Config, from label.Label, r *rule.Rule) {
	kept, ok := r.PrivateAttr(keptDepsAttr).(keptDeps)
	graph := buildGraphOf(c)
	_, adopted := adoptionOf(r)
	if !ok || adopted || !kept.whole && len(graph.broken) == 0 {
		return
	}
	for attr, old := range kept.attrs {
		before, plainBefore := stringList(old)
		now, plainNow := stringList(r.Attr(attr))
		if !plainBefore || r.Attr(attr) != nil && !plainNow {
			if kept.whole {
				r.SetAttr(attr, old)
			}
			continue
		}
		have := make(map[label.Label]bool)
		for _, dep := range now {
			have[absolute(from, dep)] = true
		}
		added := false
		for _, dep := range before {
			to := absolute(from, dep)
			inBroken := to.Repo == from.Repo && graph.broken[to.Pkg]
			if !have[to] && (kept.whole || inBroken) && !graph.removed[inRepo(to)] {
				now = append(now, dep)
				added = true
			}
		}
		if added {
			slices.Sort(now)
			r.SetAttr(attr, now)
		}
	}
}

func absolute(from label.Label, dep string) label.Label {
	parsed, err := label.Parse(dep)
	if err != nil {
		return label.Label{Name: dep}
	}
	return parsed.Abs(from.Repo, from.Pkg)
}

func stringList(expr bzl.Expr) ([]string, bool) {
	list, ok := expr.(*bzl.ListExpr)
	if !ok {
		return nil, false
	}
	var out []string
	for _, item := range list.List {
		text, isString := item.(*bzl.StringExpr)
		if !isString {
			return nil, false
		}
		out = append(out, text.Value)
	}
	return out, true
}
