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
	With        []label.Label
	Package     string
}

func ModuleNames(root string) []string { return []string{root, path.Join(root, "index")} }

func namesFile(names []string) bool { return len(names) > 1 }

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
		if self, ok := selfImportOf(c, name.root); ok {
			if found, foundOK := s.inManifest(c, self.manifest, self.files); foundOK {
				return found
			}
		}
		if sub, ok := subpathImportOf(c, name.root+name.ext); ok {
			if found, foundOK := s.inManifest(c, sub.manifest, sub.files); foundOK {
				return found
			}
			if len(sub.packages) > 0 {
				return JSLookup{Matched: name.root, Package: sub.packages[0], With: []label.Label{sub.manifest}}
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

func (s moduleSearch) inManifest(c *config.Config, manifest label.Label, files []string) (JSLookup, bool) {
	for _, file := range files {
		ref := aliasRef(file, s.exts)
		if found, ok := s.find(ref, ModuleNames(ref.root)); ok {
			found.With = append(found.With, manifest)
			return found, true
		}
		if s.isAsset(c, file) {
			return JSLookup{Matched: file, Asset: true}, true
		}
	}
	return JSLookup{}, false
}

func aliasCandidates(c *config.Config, spec string) []string {
	out := tsPathsFor(c).Candidates(spec)
	if sub, ok := subpathImportOf(c, spec); ok {
		out = append(out, sub.files...)
	}
	return out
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
		typeOnly := ref.TypeOnly
		found := moduleSearch{
			exts:   JSModuleExts,
			mapped: func(name string) (JSLookup, bool) { return findMapped(c, lang, lang, name) },
			find: func(ref moduleRef, names []string) (JSLookup, bool) {
				if found, ok := findComponent(c, ix, ref); ok {
					return found, true
				}
				scripts := []string{lang}
				if namesFile(names) {
					scripts = append(scripts, otherScripts(lang)...)
				}
				want := webFileWant{ext: ref.ext, typed: lang == "typescript", typeOnly: typeOnly}
				return findScript(c, ix, scripts, names, want)
			},
		}.run(c, moduleRef{root: ref.Root, ext: ref.ModuleExt}, ref.Relative)
		for _, script := range append([]string{lang}, otherScripts(lang)...) {
			if !found.resolved() && found.Hint == "" {
				found.Hint = programHint(c, ix, script, ref)
			}
		}
		if !found.HasOverride && len(found.Matches) == 0 && found.Hint == "" && ref.Ext == ".json" {
			found.Hint = dataHint(c, found.Matched)
		}
		return found
	}
}

func dataHint(c *config.Config, file string) string {
	if !IsFile(c, file) {
		return ""
	}
	return "add " + path.Base(file) + " to the srcs of a javascript_library in //" + strings.TrimPrefix(path.Dir(file), ".")
}

func findComponent(c *config.Config, ix *resolve.RuleIndex, ref moduleRef) (JSLookup, bool) {
	ext := path.Ext(ref.root)
	if !slices.Contains(componentExts, ext) {
		return JSLookup{}, false
	}
	component := strings.TrimPrefix(ext, ".")
	return findModule(c, ix, component, component, []string{strings.TrimSuffix(ref.root, ext)})
}

func otherScripts(lang string) []string {
	return slices.DeleteFunc(slices.Clone(ScriptLanguages), func(script string) bool { return script == lang })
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
	index := make(map[refKey]int)
	for _, ref := range refs {
		key := refKey{ref.Root, ref.ModuleExt, ref.Relative}
		if i, ok := index[key]; ok {
			out[i].Optional = out[i].Optional && ref.Optional
			out[i].TypeOnly = out[i].TypeOnly && ref.TypeOnly
			if out[i].Ext == "" {
				out[i].Ext = ref.Ext
			}
			continue
		}
		if !ref.Relative && IsNodeBuiltin(ref.Root) {
			continue
		}
		index[key] = len(out)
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
