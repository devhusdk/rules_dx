package common

import (
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const definitionSuffix = "#definition"

type ImportOrigin struct {
	Packages []string
	Rooted   bool
	Through  string
}

func MergeOrigins(origins []ImportOrigin, more ...ImportOrigin) []ImportOrigin {
	for _, origin := range more {
		if !slices.ContainsFunc(origins, func(o ImportOrigin) bool {
			return o.Rooted == origin.Rooted && o.Through == origin.Through && slices.Equal(o.Packages, origin.Packages)
		}) {
			origins = append(origins, origin)
		}
	}
	return origins
}

type failedImport struct {
	name      string
	hint      string
	providers string
}

func explained(c *config.Config, ix *resolve.RuleIndex, spec ResolveSpec, name string, failed map[string]bool) bool {
	origins := spec.Origins[name]
	return len(origins) > 0 && !slices.ContainsFunc(origins, func(origin ImportOrigin) bool {
		return origin.Through == "" || !failed[origin.Through] && !insideDefinition(c, ix, spec.LanguageName, origin)
	})
}

func insideDefinition(c *config.Config, ix *resolve.RuleIndex, lang string, origin ImportOrigin) bool {
	for name := origin.Through; name != ""; name = name[:max(strings.LastIndexByte(name, '.'), 0)] {
		if isJVMClass(name) || slices.ContainsFunc(append([]string{""}, origin.Packages...), func(pkg string) bool {
			imp := resolve.ImportSpec{Lang: lang, Imp: JoinDot(pkg, name) + definitionSuffix}
			return len(ix.FindRulesByImportWithConfig(c, imp, lang)) > 0
		}) {
			return true
		}
	}
	return false
}
