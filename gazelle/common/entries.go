package common

import (
	"fmt"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/buildtools/build"
)

type EntryKind string

const (
	MissingEntry   EntryKind = "missing"
	FileEntry      EntryKind = "file"
	DirectoryEntry EntryKind = "directory"
	LabelEntry     EntryKind = "label"
	GeneratedEntry EntryKind = "generated"
	KeptEntry      EntryKind = "kept"
	ComputedEntry  EntryKind = "computed"
)

type EntryOwner func(entry string, kind EntryKind) bool

const mergedKey = "dx_merged_attrs"

var outputlessKinds = []string{"alias", "config_setting", "exports_files", "filegroup", "licenses", "package", "package_group", "test_suite"}

type Entries struct {
	args       language.GenerateArgs
	kinds      map[string]rule.KindInfo
	rules      map[string]*rule.Rule
	outputs    map[string]bool
	undeclared bool
}

func NewEntries(args language.GenerateArgs, kinds map[string]rule.KindInfo) *Entries {
	e := &Entries{args: args, kinds: kinds, rules: make(map[string]*rule.Rule)}
	if args.File == nil {
		return e
	}
	e.outputs = RuleOutputs(args.File.Rules...)
	e.undeclared = slices.ContainsFunc(args.File.File.Stmt, func(stmt build.Expr) bool {
		_, ok := stmt.(*build.Comprehension)
		return ok
	})
	for _, r := range args.File.Rules {
		e.rules[r.Name()] = r
		if _, own := kinds[r.Kind()]; !own && !slices.Contains(outputlessKinds, r.Kind()) && !declaresOutputs(r) {
			e.undeclared = true
		}
	}
	return e
}

func RuleOutputs(rules ...*rule.Rule) map[string]bool {
	outputs := make(map[string]bool)
	for _, r := range rules {
		for _, attr := range []string{"out", "outs"} {
			for _, out := range ExprSources(nil, r.Attr(attr)) {
				outputs[strings.TrimPrefix(out, ":")] = true
			}
		}
	}
	return outputs
}

func declaresOutputs(r *rule.Rule) bool {
	declared := false
	for _, attr := range []string{"out", "outs"} {
		switch expr := r.Attr(attr).(type) {
		case nil:
		case *build.StringExpr:
			declared = true
		case *build.ListExpr:
			if slices.ContainsFunc(expr.List, computedItem) {
				return false
			}
			declared = true
		default:
			return false
		}
	}
	return declared
}

func (e *Entries) Classify(item build.Expr) EntryKind {
	if rule.ShouldKeep(item) {
		return KeptEntry
	}
	entry, literal := item.(*build.StringExpr)
	if !literal {
		return ComputedEntry
	}
	return e.classify(entry.Value)
}

func (e *Entries) classify(entry string) EntryKind {
	name, local := e.localName(entry)
	switch {
	case !local:
		return LabelEntry
	case e.outputs[name]:
		return GeneratedEntry
	case e.rules[name] != nil:
		return LabelEntry
	}
	switch info, err := os.Stat(filepath.Join(e.args.Dir, filepath.FromSlash(name))); {
	case err == nil && info.IsDir():
		return DirectoryEntry
	case err == nil:
		return FileEntry
	case name != entry:
		return LabelEntry
	}
	return MissingEntry
}

func (e *Entries) localName(entry string) (string, bool) {
	l := absolute(e.args.Config, e.args.Rel, entry)
	return l.Name, l.Repo == "" && l.Pkg == e.args.Rel
}

func absolute(c *config.Config, pkg, entry string) label.Label {
	l, err := label.Parse(entry)
	if err != nil {
		return label.New("", pkg, entry)
	}
	if l = l.Abs("", pkg); l.Repo == "@" || c != nil && l.Repo == c.RepoName {
		return label.New("", l.Pkg, l.Name)
	}
	return l
}

func (e *Entries) handwritten(item build.Expr, owns EntryOwner) bool {
	switch kind := e.Classify(item); {
	case kind == KeptEntry, kind == ComputedEntry, kind == MissingEntry && e.undeclared:
		return true
	default:
		return !owns(item.(*build.StringExpr).Value, kind)
	}
}

func (e *Entries) generated(src string) bool {
	switch e.classify(src) {
	case GeneratedEntry:
		return true
	case LabelEntry:
		name, local := e.localName(src)
		r := e.rules[name]
		if !local || r == nil {
			return true
		}
		_, own := e.kinds[r.Kind()]
		return !own
	}
	return false
}

func (e *Entries) OnlyReads(r *rule.Rule, attr string, files []string) bool {
	list, ok := r.Attr(attr).(*build.ListExpr)
	return ok && !KeptAttr(r, attr) && !slices.ContainsFunc(list.List, func(item build.Expr) bool {
		if s, ok := item.(*build.StringExpr); ok {
			if name, local := e.localName(s.Value); local && slices.Contains(files, name) {
				return false
			}
		}
		kind := e.Classify(item)
		return kind != FileEntry && kind != MissingEntry
	})
}

func (e *Entries) contents(entry string) []string {
	name, local := e.localName(entry)
	r := e.rules[name]
	if !local || r == nil {
		return nil
	}
	contents := slices.Collect(maps.Keys(RuleOutputs(r)))
	if r.Kind() == "filegroup" {
		contents = append(contents, ExprSources(e.args.File, r.Attr("srcs"))...)
	}
	return contents
}

func (e *Entries) Existing(r *rule.Rule) *rule.Rule {
	if e.args.File == nil {
		return nil
	}
	old, err := merger.Match(e.args.File.Rules, r, e.kinds[r.Kind()], e.args.Config.AliasMap)
	if err != nil {
		return nil
	}
	return old
}

func (e *Entries) Merge(old build.Expr, files []string, owns EntryOwner) build.Expr {
	return e.merger(files, owns).Merge(old)
}

func (e *Entries) merger(files []string, owns EntryOwner) listMerger {
	return listMerger{config: e.args.Config, pkg: e.args.Rel, generated: rule.ExprFromValue(files), entries: e, owns: owns}
}

func (e *Entries) Set(r *rule.Rule, attr string, files []string, owns EntryOwner) {
	if len(files) == 0 {
		if old := e.Existing(r); old == nil || e.Merge(old.Attr(attr), files, owns) == nil {
			return
		}
	}
	r.SetAttr(attr, e.merger(files, owns))
	merged, _ := r.PrivateAttr(mergedKey).([]string)
	r.SetPrivateAttr(mergedKey, append(merged, attr))
}

func KeptAttr(r *rule.Rule, attr string) bool {
	comments := r.AttrComments(attr)
	return r.ShouldKeep() || comments != nil && rule.ShouldKeep(&build.Ident{Comments: *comments})
}

func (e *Entries) mayProvide(old *rule.Rule, attr string) bool {
	if old == nil || old.Attr(attr) == nil {
		return false
	}
	list, selects, ok := splitSelects(old.Attr(attr))
	return KeptAttr(old, attr) || !ok || len(selects) > 0 || slices.ContainsFunc(list.List, func(item build.Expr) bool {
		switch e.Classify(item) {
		case FileEntry, GeneratedEntry:
			return false
		case MissingEntry:
			return e.undeclared
		}
		return true
	})
}

func (e *Entries) SetFileRefs(r *rule.Rule, attr string, sourceExts []string, refs map[string][]string) error {
	byHand := fmt.Sprintf("write this %s by hand and add # gazelle:exclude", r.Kind())
	tracked := append(r.AttrStrings("srcs"), r.AttrString("main"))
	provided := e.mayProvide(e.Existing(r), attr)
	var files []string
	for _, src := range slices.Sorted(maps.Keys(refs)) {
		for _, raw := range refs[src] {
			ref := path.Clean(raw)
			switch {
			case strings.ContainsAny(ref, "/\\"):
				return fmt.Errorf("%s reads %q outside this directory; move it here or %s", src, raw, byHand)
			case slices.Contains(tracked, ref):
			case e.outputs[ref]:
				files = append(files, ref)
			case !slices.Contains(e.args.RegularFiles, ref):
				if !provided {
					return fmt.Errorf("%s reads %q, which is missing from this directory and is not an output of a rule here", src, raw)
				}
			case slices.Contains(sourceExts, filepath.Ext(ref)):
				return fmt.Errorf("%s imports %q, which generation leaves out of srcs; rename it or %s", src, raw, byHand)
			default:
				files = append(files, ref)
			}
		}
	}
	slices.Sort(files)
	e.Set(r, attr, slices.Compact(files), func(entry string, kind EntryKind) bool {
		return kind == MissingEntry || slices.Contains(tracked, entry)
	})
	return nil
}
