package common

import (
	"io/fs"
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/buildtools/build"
)

func dropOrphans(args language.GenerateArgs, result language.GenerateResult, kinds map[string]rule.KindInfo, written []*rule.Rule) language.GenerateResult {
	removed := make(map[string]bool)
	for _, empty := range result.Empty {
		if existing := ExistingRule(args.File, empty.Kind(), empty.Name()); existing != nil && !survivesEmpty(existing, kinds[existing.Kind()]) {
			removed[existing.Name()] = true
		}
	}
	for again := true; again; {
		again = false
		for _, want := range written {
			existing := ExistingRule(args.File, want.Kind(), want.Name())
			if existing == nil || removed[want.Name()] || ExistingRule(&rule.File{Rules: result.Gen}, want.Kind(), want.Name()) != nil || !SameAttrs(args.File, existing, want) {
				continue
			}
			refs := siblings(args, existing)
			orphan := slices.ContainsFunc(refs, func(name string) bool { return removed[name] })
			if !orphan && len(refs) == 0 && len(ruleSources(args.File, existing)) == 0 {
				orphan = !namedInFile(args.File, existing.Name(), removed) && !namedElsewhere(args, existing.Name())
			}
			if orphan {
				removed[want.Name()], again = true, true
				result.Empty = append(result.Empty, rule.NewRule(want.Kind(), want.Name()))
			}
		}
	}
	return result
}

func RemovedRules(args language.GenerateArgs) []*rule.Rule {
	if args.File == nil {
		return nil
	}
	kinds := registeredKinds()
	defer OriginalKinds(args, kinds)()
	var removed []*rule.Rule
	for _, empty := range args.OtherEmpty {
		existing := ExistingRule(args.File, empty.Kind(), empty.Name())
		if existing != nil && !existing.ShouldKeep() && !survivesEmpty(existing, kinds[existing.Kind()]) {
			removed = append(removed, existing)
		}
	}
	return removed
}

func MergedRules(args language.GenerateArgs) []*rule.Rule {
	if args.File == nil {
		return args.OtherGen
	}
	kinds := registeredKinds()
	defer OriginalKinds(args, kinds)()
	removed := RemovedRules(args)
	rules := slices.DeleteFunc(slices.Clone(args.File.Rules), func(r *rule.Rule) bool { return slices.Contains(removed, r) })
	for _, gen := range args.OtherGen {
		info := kinds[gen.Kind()]
		old, err := merger.Match(rules, gen, info, args.Config.AliasMap)
		if err != nil || old == nil {
			rules = append(rules, gen)
			continue
		}
		rules[slices.Index(rules, old)] = mergedRule(gen, old, info)
	}
	return rules
}

func mergedRule(gen, old *rule.Rule, info rule.KindInfo) *rule.Rule {
	if old.ShouldKeep() {
		return old
	}
	merged := rule.NewRule(old.Kind(), old.Name())
	for _, attr := range old.AttrKeys() {
		merged.SetAttr(attr, old.Attr(attr))
		*merged.AttrComments(attr) = *old.AttrComments(attr)
	}
	mergeable := maps.Clone(info.MergeableAttrs)
	maps.DeleteFunc(mergeable, func(attr string, _ bool) bool { return info.ResolveAttrs[attr] })
	rule.MergeRules(gen, merged, mergeable, "")
	return merged
}

func HasKeptAttr(r *rule.Rule) bool {
	return slices.ContainsFunc(r.AttrKeys(), func(attr string) bool { return keepsValue(r, attr) })
}

func survivesEmpty(r *rule.Rule, info rule.KindInfo) bool {
	for attr := range info.NonEmptyAttrs {
		if keepsValue(r, attr) {
			return true
		}
	}
	return false
}

func keepsValue(r *rule.Rule, attr string) bool {
	expr := r.Attr(attr)
	if expr == nil {
		return false
	}
	kept := KeptAttr(r, attr)
	build.Walk(expr, func(e build.Expr, _ []build.Expr) { kept = kept || rule.ShouldKeep(e) })
	return kept
}

func siblings(args language.GenerateArgs, r *rule.Rule) []string {
	var names []string
	for _, attr := range r.AttrKeys() {
		for _, value := range stringsIn(r.Attr(attr)) {
			if name, local := LocalSource(args.Rel, value); local && name != value {
				names = append(names, name)
			}
		}
	}
	return names
}

func stringsIn(expr build.Expr) []string {
	var values []string
	build.Walk(expr, func(e build.Expr, _ []build.Expr) {
		if s, ok := e.(*build.StringExpr); ok {
			values = append(values, s.Value)
		}
	})
	return values
}

func namedInFile(file *rule.File, name string, removed map[string]bool) bool {
	return slices.ContainsFunc(file.File.Stmt, func(stmt build.Expr) bool {
		if call, ok := stmt.(*build.CallExpr); ok {
			if own := (&build.Rule{Call: call}).Name(); own == name || removed[own] {
				return false
			}
		}
		return slices.ContainsFunc(stringsIn(stmt), func(value string) bool {
			return value == name || strings.Contains(value, ":"+name)
		})
	})
}

func Named(args language.GenerateArgs, name string) bool {
	return args.File != nil && namedInFile(args.File, name, nil) || namedElsewhere(args, name)
}

func namedElsewhere(args language.GenerateArgs, name string) bool {
	return Cached(args.Config, "named", args.Rel+":"+name, func() bool {
		named := false
		err := WalkDir(args.Config, "", func(rel string, d fs.DirEntry, err error) error {
			if err != nil {
				ReportUnread("gazelle", args.Rel, rel, err)
				named = true
				return nil
			}
			if d.IsDir() {
				if rel != "" && (strings.HasPrefix(d.Name(), ".") || d.Name() == "node_modules") {
					return fs.SkipDir
				}
				return nil
			}
			reference := name
			switch {
			case path.Ext(rel) == ".bzl":
			case slices.Contains(args.Config.ValidBuildFileNames, d.Name()) && strings.TrimSuffix(rel, d.Name()) != strings.TrimPrefix(args.Rel+"/", "/"):
				reference = "//" + args.Rel + ":" + name
			default:
				return nil
			}
			content, err := ReadOptional(absPath(args.Config, rel))
			if err != nil {
				ReportUnread("gazelle", args.Rel, rel, err)
			}
			if err != nil || strings.Contains(string(content), reference) {
				named = true
			}
			return nil
		})
		if err != nil {
			ReportUnread("gazelle", args.Rel, ".", err)
		}
		return named || err != nil
	})
}
