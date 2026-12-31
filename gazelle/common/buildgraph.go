package common

import (
	"fmt"
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const buildGraphKey = "dx_build_graph"

var textAttrs = []string{
	"args", "copts", "crate_features", "crate_name", "defines", "deprecation", "edition", "env", "env_inherit", "include_prefix",
	"includes", friendsAttr, "local_defines", "main_class", "main_function", "module_name", "name", "rustc_env", "rustc_flags",
	"strip_include_prefix", "tags", "target_frameworks", "test_class", "version", "visibility",
}

var reexports = map[string]string{"alias": "actual"}

func RegisterReexport(kind, attr string) { reexports[kind] = attr }

type buildGraph struct {
	packages map[string]bool
	edges    map[label.Label][]label.Label
	aliases  map[label.Label][]label.Label
	kinds    map[label.Label]string
	removed  map[label.Label]bool
	withheld map[label.Label]bool
	broken   map[string]bool
	unnamed  map[label.Label]bool
	groups   map[label.Label]func() []string
	imported map[label.Label][]label.Label
	pending  []func(ix *resolve.RuleIndex)
	drops    []func(ix *resolve.RuleIndex)
	dropping bool
}

func newBuildGraph() *buildGraph {
	return &buildGraph{
		packages: make(map[string]bool),
		edges:    make(map[label.Label][]label.Label),
		aliases:  make(map[label.Label][]label.Label),
		kinds:    make(map[label.Label]string),
		unnamed:  make(map[label.Label]bool),
		withheld: make(map[label.Label]bool),
		groups:   make(map[label.Label]func() []string),
		imported: make(map[label.Label][]label.Label),
	}
}

func buildGraphOf(c *config.Config) *buildGraph {
	if g, ok := c.Exts[buildGraphKey].(*buildGraph); ok {
		return g
	}
	return newBuildGraph()
}

func (g *buildGraph) isWrittenTSConfig(dep label.Label) bool {
	target := inRepo(dep)
	seen := map[label.Label]bool{}
	for !seen[target] && len(g.aliases[target]) == 1 {
		seen[target] = true
		target = inRepo(g.aliases[target][0])
	}
	return target.Name != "tsconfig" && slices.Contains(tsConfigKinds, g.kinds[target])
}

var tsConfigKinds = []string{"ts_config", "typescript_config"}

func KeepUnnamed(c *config.Config, target label.Label) {
	g := buildGraphOf(c)
	c.Exts[buildGraphKey] = g
	g.unnamed[inRepo(target)] = true
}

func ConfigureBuildGraph(c *config.Config, rel string, f *rule.File) {
	g := buildGraphOf(c)
	c.Exts[buildGraphKey] = g
	if f == nil || g.packages[rel] {
		return
	}
	g.packages[rel] = true
	defer UnmapKinds(c, f, registeredKinds())()
	for _, r := range f.Rules {
		from := label.New(c.RepoName, rel, r.Name())
		g.kinds[inRepo(from)] = r.Kind()
		for _, attr := range r.AttrKeys() {
			g.add(from, attrLabels(f, r, attr))
		}
		if r.Kind() == "filegroup" {
			g.groups[inRepo(from)] = func() []string { return LocalSources(f, r, "srcs") }
		}
		if attr := reexports[r.Kind()]; attr != "" {
			for _, actual := range attrLabels(f, r, attr) {
				g.aliases[inRepo(from)] = append(g.aliases[inRepo(from)], CanonicalLabel(from, actual))
			}
		}
	}
}

func BeforeResolving(c *config.Config, run func(ix *resolve.RuleIndex)) {
	g := buildGraphOf(c)
	g.pending = append(g.pending, run)
}

func (g *buildGraph) runPending(ix *resolve.RuleIndex) {
	pending := slices.Concat(g.pending, g.drops)
	g.pending, g.drops = nil, nil
	for _, run := range pending {
		run(ix)
	}
}

func resolveAll(args language.GenerateArgs, gen []*rule.Rule, imports []any, resolveRule ResolveFunc) func(ix *resolve.RuleIndex) {
	kinds := make([]string, len(gen))
	for i, r := range gen {
		kinds[i] = r.Kind()
	}
	return func(ix *resolve.RuleIndex) {
		for i, r := range gen {
			resolveRule(args.Config, ix, nil, withKind(r, kinds[i]), imports[i], label.New(args.Config.RepoName, args.Rel, r.Name()))
		}
	}
}

func ResolveFirst(args language.GenerateArgs, kinds map[string]rule.KindInfo, result language.GenerateResult, resolveRule ResolveFunc) {
	if len(result.Gen) == 0 {
		return
	}
	forgetRegenerated(args, kinds, result.Gen)
	g := buildGraphOf(args.Config)
	for _, r := range result.Gen {
		g.kinds[label.New("", args.Rel, r.Name())] = r.Kind()
	}
	BeforeResolving(args.Config, resolveAll(args, result.Gen, result.Imports, resolveRule))
}

func RecordImports(args language.GenerateArgs, result language.GenerateResult, specFor func(c *config.Config, r *rule.Rule, raw any, from label.Label) ResolveSpec) {
	BeforeResolving(args.Config, resolveAll(args, result.Gen, result.Imports, func(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
		spec := specFor(c, r, raw, from)
		refs, ok := unwrapRefs(raw, spec)
		if !ok || r.Kind() != spec.WantKind {
			return
		}
		spec.silence()
		g := buildGraphOf(c)
		g.kinds[inRepo(from)] = r.Kind()
		g.imported[inRepo(from)] = slices.Collect(maps.Keys(ImportedDeps(c, ix, r, refs, from, spec)))
	}))
}

func ReachedPackages(c *config.Config, from label.Label, through []string) (packages []label.Label, settled bool) {
	g := buildGraphOf(c)
	if g.dropping {
		return nil, false
	}
	start := inRepo(from)
	passed := make(map[label.Label]bool)
	open := slices.Clone(g.edges[start])
	for len(open) > 0 {
		next := open[len(open)-1]
		open = open[:len(open)-1]
		if passed[next] || next == start {
			continue
		}
		passed[next] = true
		if next.Repo != "" {
			packages = append(packages, next)
		} else if kind := g.kinds[next]; reexports[kind] != "" || slices.Contains(through, kind) {
			open = append(append(open, g.edges[next]...), g.imported[next]...)
		}
	}
	slices.SortFunc(packages, func(a, b label.Label) int { return strings.Compare(a.String(), b.String()) })
	return packages, true
}

func RecordDeps(c *config.Config, from label.Label, deps []label.Label) {
	g := buildGraphOf(c)
	g.edges[inRepo(from)] = append(g.edges[inRepo(from)], deps...)
}

func TargetKinds(c *config.Config, from label.Label, dep string) []string {
	g := buildGraphOf(c)
	var kinds []string
	for _, target := range g.actual(CanonicalLabel(from, dep)) {
		if kind, known := g.kinds[target]; known {
			kinds = append(kinds, kind)
		}
	}
	return kinds
}

func inRepo(from label.Label) label.Label { return label.New("", from.Pkg, from.Name) }

func attrLabels(f *rule.File, r *rule.Rule, attr string) []string {
	if slices.Contains(textAttrs, attr) {
		return nil
	}
	kind := registeredKinds()[r.Kind()]
	bare := r.Kind() == "alias" || kind.ResolveAttrs[attr] || attr == depsAttr(kind)
	items, single := ReadItems(f, r.Attr(attr))
	var out []string
	for _, item := range items {
		sibling := func(other *rule.Rule) bool { return other.Name() == item.Value }
		if bare || isLabel(item.Value) || slices.ContainsFunc(f.Rules, sibling) {
			out = append(out, item.Value)
		}
	}
	for _, expr := range single {
		if s, ok := expr.(*build.StringExpr); ok && (bare || isLabel(s.Value)) {
			out = append(out, s.Value)
		}
	}
	return out
}

func isLabel(value string) bool {
	return slices.ContainsFunc([]string{":", "//", "@"}, func(prefix string) bool { return strings.HasPrefix(value, prefix) })
}

func (g *buildGraph) add(from label.Label, deps []string) {
	node := inRepo(from)
	for _, dep := range deps {
		g.edges[node] = append(g.edges[node], CanonicalLabel(from, dep))
	}
}

func (g *buildGraph) remove(from label.Label, deps []string) {
	node := inRepo(from)
	for _, dep := range deps {
		if i := slices.Index(g.edges[node], CanonicalLabel(from, dep)); i >= 0 {
			g.edges[node] = slices.Delete(g.edges[node], i, i+1)
		}
	}
}

func forgetRegenerated(args language.GenerateArgs, kinds map[string]rule.KindInfo, gen []*rule.Rule) {
	for r, old := range regenerated(args.File, gen) {
		for attr := range kinds[r.Kind()].ResolveAttrs {
			list, _, ok := splitSelects(old.Attr(attr))
			if !ok || KeptAttr(old, attr) || slices.ContainsFunc(list.List, computedItem) {
				continue
			}
			var replaced []string
			for _, item := range list.List {
				if s, literal := item.(*build.StringExpr); literal && !rule.ShouldKeep(s) {
					replaced = append(replaced, s.Value)
				}
			}
			buildGraphOf(args.Config).remove(label.New(args.Config.RepoName, args.Rel, r.Name()), replaced)
		}
	}
}

func (g *buildGraph) actual(target label.Label) []label.Label {
	var out []label.Label
	seen := make(map[label.Label]bool)
	open := []label.Label{target}
	for len(open) > 0 {
		next := open[0]
		open = open[1:]
		if seen[next] {
			continue
		}
		seen[next] = true
		if targets := g.aliases[next]; len(targets) > 0 {
			open = append(open, targets...)
		} else {
			out = append(out, next)
		}
	}
	return out
}

func (g *buildGraph) writtenReexport(depended, targets []label.Label) (label.Label, bool) {
	covers := slices.DeleteFunc(slices.Clone(depended), func(dep label.Label) bool {
		return len(g.aliases[dep]) == 0 || !slices.ContainsFunc(g.actual(dep), func(actual label.Label) bool { return slices.Contains(targets, actual) })
	})
	if len(covers) == 0 {
		return label.NoLabel, false
	}
	return slices.MinFunc(covers, func(a, b label.Label) int { return strings.Compare(a.String(), b.String()) }), true
}

func (g *buildGraph) builtFrom(target label.Label, file string) bool {
	return slices.ContainsFunc(g.reachable(map[label.Label]bool{target: true}), func(l label.Label) bool {
		sources := g.groups[l]
		return sources != nil && slices.ContainsFunc(sources(), func(src string) bool {
			return strings.HasSuffix("/"+path.Join(l.Pkg, src), "/"+file)
		})
	})
}

func (g *buildGraph) actuals(from label.Label, deps []string) map[label.Label]bool {
	out := make(map[label.Label]bool)
	for _, dep := range deps {
		for _, target := range g.actual(CanonicalLabel(from, dep)) {
			out[target] = true
		}
	}
	return out
}

func (g *buildGraph) reaches(start, end label.Label, passed map[label.Label]bool) bool {
	open := []label.Label{start}
	for len(open) > 0 {
		next := open[len(open)-1]
		open = open[:len(open)-1]
		if next == end {
			return true
		}
		if !passed[next] {
			passed[next] = true
			open = append(open, g.edges[next]...)
		}
	}
	return false
}

func (g *buildGraph) reachable(starts map[label.Label]bool) []label.Label {
	var out []label.Label
	passed := make(map[label.Label]bool)
	open := slices.SortedFunc(maps.Keys(starts), func(a, b label.Label) int { return strings.Compare(b.String(), a.String()) })
	for len(open) > 0 {
		next := inRepo(open[len(open)-1])
		external := open[len(open)-1].Repo != ""
		open = open[:len(open)-1]
		if external || passed[next] {
			continue
		}
		passed[next] = true
		out = append(out, next)
		open = append(open, g.edges[next]...)
	}
	return out
}

type CycleBorrower func(members []label.Label) bool

func (g *buildGraph) cycleThrough(start, self label.Label) (members, outside []label.Label) {
	order := func(a, b label.Label) int { return strings.Compare(a.String(), b.String()) }
	for _, node := range g.reachable(map[label.Label]bool{start: true}) {
		if node != self && g.reaches(node, self, map[label.Label]bool{}) {
			members = append(members, node)
		}
	}
	for _, member := range members {
		for _, dep := range g.edges[member] {
			if !slices.Contains(outside, dep) && !g.reaches(dep, self, map[label.Label]bool{}) {
				outside = append(outside, dep)
			}
		}
	}
	slices.SortFunc(members, order)
	slices.SortFunc(outside, order)
	return members, outside
}

func (g *buildGraph) withoutCycles(c *config.Config, from label.Label, deps []string, borrow CycleBorrower) []string {
	self := inRepo(from)
	passed := make(map[label.Label]bool)
	var borrowed []label.Label
	kept := slices.DeleteFunc(slices.Clone(deps), func(dep string) bool {
		target := CanonicalLabel(from, dep)
		if !slices.ContainsFunc(g.actual(target), func(l label.Label) bool { return l != self }) {
			return true
		}
		if !g.reaches(target, self, passed) {
			return false
		}
		passed = make(map[label.Label]bool)
		if borrow != nil {
			if members, outside := g.cycleThrough(inRepo(target), self); borrow(members) {
				borrowed = append(borrowed, outside...)
				return true
			}
		}
		depNotices.add(BuildNotice{Path: BuildFilePath(c, from.Pkg), Message: fmt.Sprintf(
			"%[1]s needs %[2]s, but %[2]s already depends on %[1]s, so dx did not add it: Bazel allows no dependency cycle; put the sources of both in one target, or move what both need to a third",
			self, target,
		)})
		return true
	})
	for _, dep := range borrowed {
		if written := dep.Rel(from.Repo, from.Pkg).String(); !slices.ContainsFunc(kept, func(held string) bool { return CanonicalLabel(from, held) == CanonicalLabel(from, written) }) {
			kept = append(kept, written)
		}
	}
	slices.Sort(kept)
	g.add(from, kept)
	return kept
}

func ImportClosure(c *config.Config, start []label.Label) []label.Label {
	g := buildGraphOf(c)
	seen := make(map[label.Label]bool)
	var reached []label.Label
	for open := slices.Clone(start); len(open) > 0; {
		next := open[0]
		open = open[1:]
		if next.Repo != "" || seen[next] {
			continue
		}
		seen[next] = true
		reached = append(reached, next)
		below := slices.Concat(g.imported[next], g.edges[next])
		slices.SortFunc(below, func(a, b label.Label) int { return strings.Compare(a.String(), b.String()) })
		open = append(open, below...)
	}
	return reached
}

func MarkRemoved(args language.GenerateArgs, kinds map[string]rule.KindInfo, empty, generated []*rule.Rule) {
	if args.File == nil || args.Config == nil {
		return
	}
	emptied := make(map[string]bool)
	for _, r := range empty {
		emptied[r.Name()] = true
	}
	for _, r := range generated {
		delete(emptied, r.Name())
	}
	graph := buildGraphOf(args.Config)
	defer OriginalKinds(args, kinds)()
	for _, r := range args.File.Rules {
		if !emptied[r.Name()] || r.ShouldKeep() || outlivesEmpty(r, kinds[r.Kind()]) {
			continue
		}
		if graph.removed == nil {
			graph.removed = make(map[label.Label]bool)
		}
		graph.removed[inRepo(label.New(args.Config.RepoName, args.Rel, r.Name()))] = true
	}
}

func outlivesEmpty(r *rule.Rule, info rule.KindInfo) bool {
	for attr := range info.NonEmptyAttrs {
		if r.Attr(attr) != nil && (!info.MergeableAttrs[attr] || keepsValue(r, attr)) {
			return true
		}
	}
	return false
}

func IsRemovedTarget(c *config.Config, from label.Label, dep string) bool {
	return buildGraphOf(c).removed[inRepo(CanonicalLabel(from, dep))]
}

func IsWithheldTarget(c *config.Config, target label.Label) bool {
	return buildGraphOf(c).withheld[inRepo(target)]
}

func (g *buildGraph) removedDeps(from label.Label, old build.Expr) []string {
	var removed []string
	for _, part := range Addends(old) {
		list, ok := part.(*build.ListExpr)
		if !ok {
			continue
		}
		for _, item := range list.List {
			s, literal := item.(*build.StringExpr)
			if literal && !rule.ShouldKeep(s) && g.removed[inRepo(CanonicalLabel(from, s.Value))] {
				removed = append(removed, s.Value)
			}
		}
	}
	return removed
}
