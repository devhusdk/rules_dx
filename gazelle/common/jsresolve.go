package common

import (
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

type JSLookup struct {
	Override    label.Label
	HasOverride bool
	Matches     []resolve.FindResult
	Matched     string
	Hint        string
	Asset       bool
}

func ModuleNames(root string) []string { return []string{root, path.Join(root, "index")} }

type moduleRef struct{ root, ext string }

type moduleSearch struct {
	exts   []string
	mapped func(name string) (JSLookup, bool)
	find   func(ref moduleRef, names []string) (JSLookup, bool)
}

func (s moduleSearch) run(c *config.Config, name moduleRef, local bool) JSLookup {
	if found, ok := s.mapped(name.root); ok {
		return found
	}
	if !local {
		for _, cand := range tsPathsFor(c).Candidates(name.root) {
			ref := aliasRef(cand, s.exts)
			if ref.root == "" {
				continue
			}
			if found, ok := s.find(ref, ModuleNames(ref.root)); ok {
				return found
			}
			if s.isAsset(c, cand) {
				return JSLookup{Matched: cand, Asset: true}
			}
		}
	}
	names := []string{name.root}
	if local {
		names = ModuleNames(name.root)
	}
	if found, ok := s.find(name, names); ok {
		return found
	}
	return JSLookup{Matched: name.root}
}

func (s moduleSearch) isAsset(c *config.Config, cand string) bool {
	file, _, _ := strings.Cut(cand, "?")
	ext := path.Ext(file)
	return ext != "" && !slices.Contains(s.exts, ext) && IsFile(c, file)
}

func findMapped(c *config.Config, indexedAs, lang, name string) (JSLookup, bool) {
	override, found := FindRuleWithOverride(c, resolve.ImportSpec{Lang: indexedAs, Imp: name}, lang)
	return JSLookup{Override: override, HasOverride: found, Matched: name}, found
}

func findModule(c *config.Config, ix *resolve.RuleIndex, indexedAs, lang string, names []string) (JSLookup, bool) {
	for _, name := range names {
		if found, ok := findMapped(c, indexedAs, lang, name); ok {
			return found, true
		}
		if matches := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: indexedAs, Imp: name}, lang); len(matches) > 0 {
			return JSLookup{Matches: matches, Matched: name}, true
		}
	}
	return JSLookup{}, false
}

func FindJSImport(c *config.Config, ix *resolve.RuleIndex, lang, name string, local bool) JSLookup {
	return findJSImportAs(c, ix, lang, lang, name, local)
}

func findJSImportAs(c *config.Config, ix *resolve.RuleIndex, indexedAs, lang, name string, local bool) JSLookup {
	return moduleSearch{
		exts:   JSModuleExts,
		mapped: func(name string) (JSLookup, bool) { return findMapped(c, indexedAs, lang, name) },
		find: func(_ moduleRef, names []string) (JSLookup, bool) {
			return findModule(c, ix, indexedAs, lang, names)
		},
	}.run(c, moduleRef{root: name}, local)
}

var declarationSuffixes = []string{".d.ts", ".d.mts", ".d.cts"}

func aliasRef(cand string, exts []string) moduleRef {
	for _, suffix := range declarationSuffixes {
		if trimmed, ok := strings.CutSuffix(cand, suffix); ok {
			cand = trimmed
			break
		}
	}
	root, _, moduleExt := relativeRef("", "/"+cand, exts)
	return moduleRef{root: root, ext: moduleExt}
}

func IsAssetSource(src string) bool {
	if src == "" || strings.HasPrefix(src, ":") || strings.HasPrefix(src, "//") || strings.HasPrefix(src, "@") {
		return false
	}
	return true
}

func JSFind(lang string) func(c *config.Config, ix *resolve.RuleIndex, ref ImportRef) JSLookup {
	return func(c *config.Config, ix *resolve.RuleIndex, ref ImportRef) JSLookup {
		found := FindJSImport(c, ix, lang, ref.Root, ref.Relative)
		if !found.resolved() {
			found.Hint = programHint(c, ix, lang, ref)
		}
		return found
	}
}

func (l JSLookup) resolved() bool { return l.HasOverride || l.Asset || len(l.Matches) > 0 }

func programHint(c *config.Config, ix *resolve.RuleIndex, lang string, ref ImportRef) string {
	for _, kind := range []string{lang + "_binary", lang + "_test"} {
		if programs := findJSImportAs(c, ix, kind, lang, ref.Root, ref.Relative).Matches; len(programs) > 0 {
			return "the file is in the srcs of " + kind + " " + JoinMatches(programs) + ", which nothing can import; move the imported code to a " + lang + "_library"
		}
	}
	return ""
}

func JSImportRefs(refs []ImportRef) []ImportRef {
	var out []ImportRef
	index := make(map[string]int)
	for _, ref := range refs {
		if i, ok := index[ref.Root]; ok {
			out[i].Relative = out[i].Relative || ref.Relative
			if out[i].Ext == "" {
				out[i].Ext = ref.Ext
			}
			continue
		}
		if !ref.Relative && IsNodeBuiltin(ref.Root) {
			continue
		}
		index[ref.Root] = len(out)
		out = append(out, ref)
	}
	SortRefs(out)
	return out
}

func ConfigureTSPathsExt(c *config.Config, rel string, _ *rule.File, rep Reporter) {
	if err := ConfigureTSPaths(c, rel); err != nil {
		rep.Fail(InPackage(rel), "%v", err)
	}
}
