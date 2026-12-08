package common

import (
	"path/filepath"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

// ClassAPISpec describes how a class language finds types a callee exposes in its signatures.
type ClassAPISpec struct {
	// Scan parses a library source once for its package and, per class, the imported types each public member's signature names.
	Scan func(content []byte) (pkg string, exposed map[string]map[string][]string, err error)
	// Uses maps each class a source reaches to the members it reaches on that class.
	Uses func(content []byte) map[string]map[string]bool
}

// APISpec describes how a language indexes exposed types and finds the members a caller reaches.
type APISpec struct {
	// Index reads a library source once and returns its qualified ids and the types its public members expose.
	Index func(path string) ([]string, map[string]map[string][]string)
	// Uses maps each class a source reaches to the members it reaches on that class.
	Uses func(content []byte) map[string]map[string]bool
}

func (s *ClassAPISpec) spec(packageIDs bool, identity func(string) string) *APISpec {
	return &APISpec{
		Uses: s.Uses,
		Index: func(path string) ([]string, map[string]map[string][]string) {
			content, err := ReadSource(path)
			if err != nil {
				return nil, nil
			}
			pkg, exposed, err := s.Scan(content)
			if err != nil {
				return nil, nil
			}
			if !packageIDs {
				return nil, exposed
			}
			return jvmIDs(path, pkg, identity), exposed
		},
	}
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
	var uses map[string]map[string]bool
	extra := make(map[string]bool)
	for _, name := range names {
		for _, class := range l.exposed.classes(name) {
			if uses == nil {
				uses = l.ruleUses(c, r, pkg)
			}
			reached := uses[class]
			// A wildcard import leaves the caller naming the class by its simple name.
			if class != name {
				reached = mergeSets(reached, uses[class[strings.LastIndex(class, ".")+1:]])
			}
			for member := range reached {
				for _, t := range l.exposed[class][member] {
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

func mergeSets(a, b map[string]bool) map[string]bool {
	if len(b) == 0 {
		return a
	}
	out := make(map[string]bool, len(a)+len(b))
	for k := range a {
		out[k] = true
	}
	for k := range b {
		out[k] = true
	}
	return out
}

func (l *SingleLang) ruleUses(c *config.Config, r *rule.Rule, pkg string) map[string]map[string]bool {
	out := make(map[string]map[string]bool)
	for _, src := range r.AttrStrings(l.spec.ImportAttr) {
		if !l.spec.IsImportSource(src) {
			continue
		}
		for class, members := range l.sourceUses(filepath.Join(c.RepoRoot, filepath.FromSlash(pkg), src)) {
			out[class] = mergeSets(out[class], members)
		}
	}
	return out
}

func (l *SingleLang) sourceUses(path string) map[string]map[string]bool {
	if uses, ok := l.uses[path]; ok {
		return uses
	}
	content, err := ReadSource(path)
	if err != nil {
		return nil
	}
	if l.uses == nil {
		l.uses = make(map[string]map[string]map[string]bool)
	}
	l.uses[path] = l.spec.API.Uses(content)
	return l.uses[path]
}

// indexSource records a library source's exposed signatures and returns its qualified ids.
func (l *SingleLang) indexSource(path string) []string {
	ids, exposed := l.spec.API.Index(path)
	if len(exposed) > 0 {
		if l.exposed == nil {
			l.exposed = make(exposedAPI)
		}
		l.exposed.merge(exposed)
	}
	return ids
}
