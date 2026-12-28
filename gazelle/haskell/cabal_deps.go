package haskell

import (
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
)

const cabalExt = ".cabal"

var packageNameRe = regexp.MustCompile(`^[A-Za-z0-9-]+`)

func buildDepends(fields []cabalField) map[string]bool {
	names := make(map[string]bool)
	for _, field := range fields {
		if field.name != "build-depends" {
			continue
		}
		for entry := range strings.SplitSeq(field.value, ",") {
			if name := packageNameRe.FindString(strings.TrimSpace(entry)); name != "" {
				names[name] = true
			}
		}
	}
	return names
}

type cabalPackage struct {
	depends    map[string]bool
	components []cabalComponent
	err        error
}

func nearestPackage(c *config.Config, rel string) cabalPackage {
	for dir := range common.Ancestors(rel) {
		if common.HasFileWithExt(c, dir, cabalExt) {
			return common.Cached(c, "haskell_cabal_package", dir, func() cabalPackage {
				found := cabalPackage{depends: make(map[string]bool)}
				for _, file := range common.FilesWithExt(c, dir, cabalExt) {
					content, err := common.ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(dir), file))
					if err != nil {
						found.err = err
						return found
					}
					fields := cabalFields(string(content))
					for name := range buildDepends(fields) {
						found.depends[name] = true
					}
					found.components = append(found.components, cabalComponents(dir, fields)...)
				}
				return found
			})
		}
	}
	return cabalPackage{}
}

func preferDeclared(c *config.Config, rel string, found []label.Label) []label.Label {
	if len(found) < 2 {
		return found
	}
	names := nearestPackage(c, rel).depends
	declared := slices.DeleteFunc(slices.Clone(found), func(l label.Label) bool { return !names[l.Name] })
	if len(declared) == 0 {
		return found
	}
	return declared
}
