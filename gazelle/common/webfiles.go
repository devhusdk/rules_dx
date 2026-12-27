package common

import (
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const webFileIndex = "web_file"

var scriptFiles = map[string][]string{
	"":     {".ts", ".tsx", ".js", ".jsx", ".mts", ".cts", ".mjs", ".cjs"},
	".js":  {".ts", ".tsx", ".js", ".jsx"},
	".jsx": {".tsx", ".jsx"},
	".mjs": {".mts", ".mjs"},
	".cjs": {".cts", ".cjs"},
}

var declarationFiles = map[string][]string{
	"":     declarationSuffixes,
	".js":  {".d.ts"},
	".jsx": {".d.ts"},
	".mjs": {".d.mts"},
	".cjs": {".d.cts"},
}

func webFiles(r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if f == nil || r.Kind() != "javascript_library" && r.Kind() != "typescript_library" {
		return nil
	}
	var specs []resolve.ImportSpec
	for _, attr := range []string{"srcs", "declaration_srcs"} {
		for _, src := range LocalSources(f, r, attr) {
			if HasExt(src, JSModuleExts) {
				specs = append(specs, resolve.ImportSpec{Lang: webFileIndex, Imp: ModuleIdentity(f.Pkg, src)})
			}
		}
	}
	return specs
}

type webFileWant struct {
	ext             string
	typed, typeOnly bool
}

func (w webFileWant) scripts() []string {
	if files, ok := scriptFiles[w.ext]; ok {
		return files
	}
	return []string{w.ext}
}

func (w webFileWant) declarations() []string {
	switch w.ext {
	case ".ts", ".mts", ".cts":
		return []string{".d" + w.ext}
	}
	return declarationFiles[w.ext]
}

func findScript(c *config.Config, ix *resolve.RuleIndex, scripts, names []string, want webFileWant) (JSLookup, bool) {
	for _, name := range names {
		var matches []resolve.FindResult
		for _, script := range scripts {
			if found, ok := findMapped(c, script, script, name); ok {
				return found, true
			}
			matches = append(matches, ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: script, Imp: name}, script)...)
		}
		if len(matches) > 0 {
			return want.choose(matches, name, func(ext string) []resolve.FindResult {
				var holders []resolve.FindResult
				for _, script := range scripts {
					holders = append(holders, ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: webFileIndex, Imp: name + ext}, script)...)
				}
				return holders
			}), true
		}
	}
	return JSLookup{Matched: names[0]}, false
}

func (w webFileWant) choose(matches []resolve.FindResult, name string, holders func(ext string) []resolve.FindResult) JSLookup {
	found := JSLookup{Matches: matches, Matched: name}
	if len(matches) == 1 {
		return found
	}
	first := func(exts []string) (string, []resolve.FindResult) {
		for _, ext := range exts {
			if held := holders(ext); len(held) > 0 {
				return ext, held
			}
		}
		return "", nil
	}
	_, types := first(w.declarations())
	ext, script := first(slices.Concat(w.scripts(), scriptFiles[""]))
	switch {
	case len(script) == 0 && len(types) == 0:
	case len(script) == 0 || w.typed && w.typeOnly && len(types) > 0 && !compiledExt(ext):
		found.Matches = types
	default:
		found.Matches = script
		if w.typed && !compiledExt(ext) {
			found.With = matchedLabels(types)
		}
	}
	return found
}

func compiledExt(ext string) bool { return ranFile("a"+ext) != "a"+ext }
