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

var (
	buildDependsRe = regexp.MustCompile(`(?i)^(\s*)build-depends\s*:(.*)$`)
	packageNameRe  = regexp.MustCompile(`^[A-Za-z0-9-]+`)
)

func buildDepends(content string) map[string]bool {
	var fields strings.Builder
	depth := -1
	for line := range strings.Lines(content) {
		line = strings.TrimRight(line, "\r\n")
		rest := strings.TrimLeft(line, " \t")
		if rest == "" || strings.HasPrefix(rest, "--") {
			continue
		}
		if m := buildDependsRe.FindStringSubmatch(line); m != nil {
			depth = len(m[1])
			fields.WriteString("," + m[2])
		} else if depth >= 0 && len(line)-len(rest) > depth {
			fields.WriteString(" " + rest)
		} else {
			depth = -1
		}
	}
	names := make(map[string]bool)
	for entry := range strings.SplitSeq(fields.String(), ",") {
		if name := packageNameRe.FindString(strings.TrimSpace(entry)); name != "" {
			names[name] = true
		}
	}
	return names
}

func declaredPackages(c *config.Config, rel string) map[string]bool {
	for dir := range common.Ancestors(rel) {
		if common.HasFileWithExt(c, dir, cabalExt) {
			return common.Cached(c, "haskell_build_depends", dir, func() map[string]bool {
				names := make(map[string]bool)
				files, err := filepath.Glob(filepath.Join(c.RepoRoot, filepath.FromSlash(dir), "*"+cabalExt))
				if err != nil {
					return names
				}
				for _, file := range files {
					if content, readErr := common.ReadSource(file); readErr == nil {
						for name := range buildDepends(string(content)) {
							names[name] = true
						}
					}
				}
				return names
			})
		}
	}
	return nil
}

func preferDeclared(c *config.Config, rel string, found []label.Label) []label.Label {
	if len(found) < 2 {
		return found
	}
	names := declaredPackages(c, rel)
	declared := slices.DeleteFunc(slices.Clone(found), func(l label.Label) bool { return !names[l.Name] })
	if len(declared) == 0 {
		return found
	}
	return declared
}
