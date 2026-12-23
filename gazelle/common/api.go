package common

import (
	"maps"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

type SourceAPI struct {
	Exposed map[string]map[string][]string
	Uses    map[string]map[string]bool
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

func (l *SingleLang) apiImports(c *config.Config, r *rule.Rule, pkg string, names []string) []string {
	if len(l.exposed) == 0 {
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
	return slices.Sorted(maps.Keys(extra))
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
	for _, listed := range r.AttrStrings(l.spec.ImportAttr) {
		src, local := LocalSource(pkg, listed)
		if !local || !l.spec.IsImportSource(src) {
			continue
		}
		uses, err := l.sourceUses(filepath.Join(c.RepoRoot, filepath.FromSlash(pkg), src))
		if err != nil {
			l.FailRead(pkg, src, err)
		}
		for class, members := range uses {
			out[class] = mergeSets(out[class], members)
		}
	}
	return out
}

func (l *SingleLang) sourceUses(path string) (map[string]map[string]bool, error) {
	if uses, ok := l.uses[path]; ok {
		return uses, nil
	}
	_, api, err := l.spec.Source(path)
	if err != nil {
		return nil, err
	}
	l.recordUses(path, api)
	return api.Uses, nil
}

func (l *SingleLang) recordUses(path string, api SourceAPI) {
	if l.uses == nil {
		l.uses = make(map[string]map[string]map[string]bool)
	}
	l.uses[path] = api.Uses
}

func (l *SingleLang) indexSource(path string) ([]string, error) {
	ids, api, err := l.spec.Source(path)
	if err != nil {
		return nil, err
	}
	if api.Uses != nil {
		l.recordUses(path, api)
	}
	if len(api.Exposed) > 0 {
		if l.exposed == nil {
			l.exposed = make(exposedAPI)
		}
		l.exposed.merge(api.Exposed)
	}
	return ids, nil
}
