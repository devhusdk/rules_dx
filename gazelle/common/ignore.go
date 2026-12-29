package common

import (
	"flag"
	"fmt"
	"reflect"
	"slices"
	"sort"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/rule"
)

type IgnoreEntry struct {
	Value  string
	Path   string
	UsedBy []string
}

func (e *IgnoreEntry) MarkUsed(rel string) {
	e.UsedBy = InsertSorted(e.UsedBy, rel)
}

func (e *IgnoreEntry) Used() bool { return len(e.UsedBy) > 0 }

func InsertSorted(list []string, value string) []string {
	i := sort.SearchStrings(list, value)
	if i < len(list) && list[i] == value {
		return list
	}
	list = append(list, "")
	copy(list[i+1:], list[i:])
	list[i] = value
	return list
}

type IgnoreConfig struct {
	Ignores []*IgnoreEntry
}

func (c *IgnoreConfig) IgnoreEntries() []*IgnoreEntry {
	if c == nil {
		return nil
	}
	return c.Ignores
}

type IgnoreSource interface {
	IgnoreEntries() []*IgnoreEntry
}

func InheritedIgnores(c *config.Config, languageName string) []*IgnoreEntry {
	if c == nil {
		return nil
	}
	raw, ok := c.Exts[languageName]
	if !ok || raw == nil {
		return nil
	}
	source, ok := raw.(IgnoreSource)
	if !ok {
		return nil
	}
	if value := reflect.ValueOf(source); value.Kind() == reflect.Ptr && value.IsNil() {
		return nil
	}
	return source.IgnoreEntries()
}

func MergeIgnores(inherited, declared []*IgnoreEntry) []*IgnoreEntry {
	return append(slices.Clip(inherited), declared...)
}

func DeclaredIgnores(languageName, rel string, f *rule.File) ([]*IgnoreEntry, []string) {
	if f == nil {
		return nil, nil
	}
	var declared []*IgnoreEntry
	var errs []string
	for _, directive := range f.Directives {
		if directive.Key != "dx_ignore_import" {
			continue
		}
		fields := strings.Fields(directive.Value)
		if len(fields) == 0 || fields[0] != languageName {
			continue
		}
		if len(fields) != 2 {
			errs = append(errs, fmt.Sprintf("%s: //%s: malformed # gazelle:dx_ignore_import %s",
				languageName, rel, directive.Value))
			continue
		}
		value := fields[1]
		declared = append(declared, &IgnoreEntry{Value: value, Path: rel})
	}
	return declared, errs
}

func MatchingIgnore(c *config.Config, languageName, name string) *IgnoreEntry {
	ignores := InheritedIgnores(c, languageName)
	for _, entry := range slices.Backward(ignores) {
		if entry != nil && entry.Value == name {
			return entry
		}
	}
	return nil
}

type GeneratedRels struct {
	m       map[string]bool
	partial bool
}

func (g *GeneratedRels) ReadFlags(fs *flag.FlagSet) {
	if recursive := fs.Lookup("r"); recursive != nil {
		g.partial = recursive.Value.String() == "false"
	}
}

func (g *GeneratedRels) Reset() {
	g.m = nil
}

func (g *GeneratedRels) Add(rel string) {
	if g.m == nil {
		g.m = map[string]bool{}
	}
	g.m[rel] = true
}

func (g GeneratedRels) Has(rel string) bool {
	return g.m[rel]
}

func StaleIgnores(languageName string, declared []*IgnoreEntry, generated GeneratedRels) []GenerationError {
	if generated.partial {
		return nil
	}
	var errs []GenerationError
	for _, ignore := range declared {
		if ignore == nil || ignore.Used() || !generated.Has(ignore.Path) {
			continue
		}
		errs = append(errs, GenerationError{
			Language: languageName,
			Package:  InPackage(ignore.Path),
			Message: fmt.Sprintf("%s: //%s: stale # gazelle:dx_ignore_import %s %s matches no literal reference",
				languageName, ignore.Path, languageName, ignore.Value),
		})
	}
	return errs
}

func UsedIgnores(c *config.Config, languageName string) []IgnoredImport {
	return usedImports(languageName, InheritedIgnores(c, languageName))
}

func usedImports(languageName string, entries []*IgnoreEntry) []IgnoredImport {
	index := map[[2]string]int{}
	var out []IgnoredImport
	for _, ig := range entries {
		if ig == nil || !ig.Used() {
			continue
		}
		key := [2]string{ig.Path, ig.Value}
		if i, ok := index[key]; ok {
			out[i].UsedBy = mergeSorted(out[i].UsedBy, ig.UsedBy)
			continue
		}
		index[key] = len(out)
		out = append(out, IgnoredImport{Path: ig.Path, Language: languageName, Value: ig.Value, UsedBy: mergeSorted(nil, ig.UsedBy)})
	}
	return out
}

func mergeSorted(dst, src []string) []string {
	for _, rel := range src {
		dst = InsertSorted(dst, rel)
	}
	return dst
}
