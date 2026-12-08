package common

import (
	"path/filepath"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

// APISpec describes how a language finds types a callee exposes in its signatures.
type APISpec struct {
	// Exposed maps each class to its members and the imported types their signatures name.
	Exposed func(content []byte) map[string]map[string][]string
	// Used returns the identifiers a source mentions.
	Used func(content []byte) map[string]bool
}

type exposedAPI map[string]map[string][]string

func (e exposedAPI) merge(found map[string]map[string][]string) {
	for class, members := range found {
		if e[class] == nil {
			e[class] = make(map[string][]string)
		}
		for member, types := range members {
			e[class][member] = UnionStrings(e[class][member], types)
		}
	}
}

// classes returns the exposed classes an import brings into scope.
func (e exposedAPI) classes(name string) []string {
	if pkg, ok := strings.CutSuffix(name, ".*"); ok {
		var out []string
		for class := range e {
			if dot := strings.LastIndex(class, "."); dot > 0 && class[:dot] == pkg {
				out = append(out, class)
			}
		}
		return out
	}
	if _, ok := e[name]; ok {
		return []string{name}
	}
	return nil
}

// apiImports returns the types a rule's sources reach through members of the classes
// they import, so the rule keeps the deps that compile those calls.
func (l *SingleLang) apiImports(c *config.Config, r *rule.Rule, pkg string, names []string) []string {
	if l.spec.API == nil || len(l.exposed) == 0 {
		return nil
	}
	have := make(map[string]bool, len(names))
	for _, name := range names {
		have[name] = true
	}
	var used map[string]bool
	extra := make(map[string]bool)
	for _, name := range names {
		for _, class := range l.exposed.classes(name) {
			if used == nil {
				used = l.usedNames(c, r, pkg)
			}
			for member, types := range l.exposed[class] {
				if !used[member] {
					continue
				}
				for _, t := range types {
					if !have[t] {
						extra[t] = true
					}
				}
			}
		}
	}
	out := make([]string, 0, len(extra))
	for t := range extra {
		out = append(out, t)
	}
	sort.Strings(out)
	return out
}

func (l *SingleLang) usedNames(c *config.Config, r *rule.Rule, pkg string) map[string]bool {
	used := make(map[string]bool)
	for _, src := range r.AttrStrings(l.spec.ImportAttr) {
		if !l.spec.IsImportSource(src) {
			continue
		}
		content, err := ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(pkg), src))
		if err != nil {
			continue
		}
		for name := range l.spec.API.Used(content) {
			used[name] = true
		}
	}
	return used
}

// indexAPI records the exposed signatures of a library's non-test sources.
func (l *SingleLang) indexAPI(r *rule.Rule, dir string, isSource func(string) bool) {
	if l.spec.API == nil {
		return
	}
	for _, src := range r.AttrStrings(l.spec.ImportAttr) {
		if !isSource(src) || l.spec.IsTestSource != nil && l.spec.IsTestSource(src) {
			continue
		}
		content, err := ReadSource(filepath.Join(dir, src))
		if err != nil {
			continue
		}
		if l.exposed == nil {
			l.exposed = make(exposedAPI)
		}
		l.exposed.merge(l.spec.API.Exposed(content))
	}
}
