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
}

func nearestPackage(c *config.Config, rel string) cabalPackage {
	for dir := range common.Ancestors(rel) {
		if common.HasFileWithExt(c, dir, cabalExt) {
			return common.Cached(c, "haskell_cabal_package", dir, func() cabalPackage {
				found := cabalPackage{depends: make(map[string]bool)}
				files, err := filepath.Glob(filepath.Join(c.RepoRoot, filepath.FromSlash(dir), "*"+cabalExt))
				if err != nil {
					return found
				}
				for _, file := range files {
					if content, readErr := common.ReadSource(file); readErr == nil {
						fields := cabalFields(string(content))
						for name := range buildDepends(fields) {
							found.depends[name] = true
						}
						found.components = append(found.components, cabalComponents(dir, fields)...)
					}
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
