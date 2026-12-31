package common

import (
	"cmp"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"syscall"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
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
	UnknownEntry   EntryKind = "unknown"
)

type EntryOwner func(entry string, kind EntryKind) bool

const mergedKey = "dx_merged_attrs"

type Entries struct {
	args        language.GenerateArgs
	kinds       map[string]rule.KindInfo
	index       func() ruleIndex
	mayBeOutput func(name string) bool
}

type ruleIndex struct {
	rules           map[string]*rule.Rule
	outputs         map[string]bool
	computedOutputs bool
}

func NewEntries(args language.GenerateArgs, kinds map[string]rule.KindInfo) *Entries {
	return &Entries{args: args, kinds: kinds, index: sync.OnceValue(func() ruleIndex { return indexRules(args.File) }), mayBeOutput: MayBeOutput(args, kinds)}
}

func indexRules(file *rule.File) ruleIndex {
	index := ruleIndex{rules: make(map[string]*rule.Rule)}
	if file == nil {
		return index
	}
	index.outputs = RuleOutputs(file.Rules...)
	for _, r := range file.Rules {
		index.rules[r.Name()] = r
		if computesOutputs(r) {
			index.computedOutputs = true
		}
	}
	return index
}

func RuleOutputs(rules ...*rule.Rule) map[string]bool {
	outputs := make(map[string]bool)
	for _, r := range rules {
		for _, attr := range []string{"out", "outs"} {
			value := r.Attr(attr)
			if value == nil {
				continue
			}
			for _, out := range ExprSources(nil, value) {
				outputs[strings.TrimPrefix(out, ":")] = true
			}
		}
	}
	return outputs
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
	case e.index().outputs[name]:
		return GeneratedEntry
	case e.index().rules[name] != nil:
		return LabelEntry
	}
	switch info, err := os.Stat(filepath.Join(e.args.Dir, filepath.FromSlash(name))); {
	case err == nil && info.IsDir():
		return DirectoryEntry
	case err == nil:
		return FileEntry
	case name != entry:
		return LabelEntry
	case !errors.Is(err, fs.ErrNotExist) && !errors.Is(err, syscall.ENOTDIR):
		return UnknownEntry
	}
	return MissingEntry
}

func (e *Entries) localName(entry string) (string, bool) {
	l := CanonicalLabel(e.from(), entry)
	return l.Name, l.Relative || l.Repo == "" && l.Pkg == e.args.Rel
}

func (e *Entries) from() label.Label {
	repo := ""
	if e.args.Config != nil {
		repo = e.args.Config.RepoName
	}
	return label.New(repo, e.args.Rel, "")
}

func (e *Entries) handwritten(item build.Expr, owns EntryOwner) bool {
	kind := e.Classify(item)
	if kind == LabelEntry && exportedSource(MustAs[*build.StringExpr](item).Value) {
		return false
	}
	return kind == KeptEntry || kind == ComputedEntry || kind == MissingEntry && !e.Gone(MustAs[*build.StringExpr](item).Value) || !owns(MustAs[*build.StringExpr](item).Value, kind)
}

func (e *Entries) generated(src string) bool {
	kind := e.classify(src)
	if exportedSource(src) {
		return false
	}
	if kind != LabelEntry {
		return kind == GeneratedEntry || kind == UnknownEntry
	}
	name, local := e.localName(src)
	r := e.index().rules[name]
	if !local || r == nil {
		return true
	}
	_, own := e.kinds[r.Kind()]
	return !own
}

func (e *Entries) OnlyReads(r *rule.Rule, attr string, files []string) bool {
	list, ok := r.Attr(attr).(*build.ListExpr)
	return ok && !KeptAttr(r, attr) && !slices.ContainsFunc(list.List, func(item build.Expr) bool {
		if s, sOK := item.(*build.StringExpr); sOK {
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
	r := e.index().rules[name]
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

func (e *Entries) Inherit(have, from build.Expr, files []string, owns EntryOwner) (build.Expr, bool) {
	joined, ok := e.join(have, from)
	return e.Merge(joined, files, owns), ok
}

func (e *Entries) join(have, from build.Expr) (build.Expr, bool) {
	if have == nil || from == nil {
		return cmp.Or(have, from), true
	}
	list, selects, ok := splitSelects(have)
	if !ok || slices.ContainsFunc(list.List, computedItem) {
		return have, true
	}
	items, computed, ok := splitSelects(from)
	if !ok {
		return have, false
	}
	parts := formatted(slices.Concat(list.List, selects))
	inherited := &build.ListExpr{}
	for _, item := range items.List {
		if _, literal := item.(*build.StringExpr); literal {
			inherited.List = append(inherited.List, item)
		} else {
			computed = append(computed, item)
		}
	}
	for part := range formatted(computed) {
		if !parts[part] {
			return have, false
		}
	}
	keep := func(string, EntryKind) bool { return false }
	return listMerger{from: e.from(), generated: inherited, entries: e, owns: keep}.Merge(have), true
}

func formatted(exprs []build.Expr) map[string]bool {
	set := make(map[string]bool, len(exprs))
	for _, expr := range exprs {
		set[build.FormatString(expr)] = true
	}
	return set
}

func (e *Entries) CouldHaveWritten(value build.Expr, from []build.Expr) bool {
	list, selects, ok := splitSelects(value)
	if !ok {
		return false
	}
	var inherited []build.Expr
	for _, expr := range from {
		if items, computed, itemsOK := splitSelects(expr); itemsOK {
			inherited = slices.Concat(inherited, items.List, computed)
		}
	}
	known := formatted(inherited)
	return !slices.ContainsFunc(slices.Concat(list.List, selects), func(item build.Expr) bool {
		if known[build.FormatString(item)] {
			return false
		}
		kind := e.Classify(item)
		if kind == MissingEntry {
			return !e.Gone(MustAs[*build.StringExpr](item).Value)
		}
		return kind != FileEntry
	})
}

func (e *Entries) Gone(file string) bool {
	return e.classify(file) == MissingEntry && !e.index().computedOutputs && !e.mayBeOutput(file)
}

func SameAttrs(file *rule.File, existing, want *rule.Rule) bool {
	keys := slices.DeleteFunc(existing.AttrKeys(), func(key string) bool { return want.Attr(key) == nil && OmittedDefault(existing, key) })
	return !Commented(file, existing) && len(keys) == len(want.AttrKeys()) && !slices.ContainsFunc(keys, func(key string) bool {
		return key != "name" && (KeptAttr(existing, key) || !SameExpr(existing.Attr(key), want.Attr(key)))
	})
}

const CompileOrderComment = "# do not sort: F# compile order, dependencies first"

func Commented(file *rule.File, r *rule.Rule) bool {
	found := false
	build.Walk(file.File.Stmt[r.Index()], func(e build.Expr, _ []build.Expr) {
		comments := []*build.Comments{e.Comment()}
		switch e := e.(type) {
		case *build.CallExpr:
			comments = append(comments, &e.End.Comments)
		case *build.ListExpr:
			comments = append(comments, &e.End.Comments)
		case *build.DictExpr:
			comments = append(comments, &e.End.Comments)
		case *build.SetExpr:
			comments = append(comments, &e.End.Comments)
		case *build.Comprehension:
			comments = append(comments, &e.End.Comments)
		case *build.ParenExpr:
			comments = append(comments, &e.End.Comments)
		}
		for _, c := range comments {
			found = found || slices.ContainsFunc(slices.Concat(c.Before, c.Suffix, c.After), func(c build.Comment) bool { return c.Token != CompileOrderComment })
		}
	})
	return found
}

func SameExpr(a, b build.Expr) bool {
	if list, ok := a.(*build.ListExpr); ok {
		other, otherOK := b.(*build.ListExpr)
		return otherOK && slices.EqualFunc(list.List, other.List, SameExpr)
	}
	return !rule.ShouldKeep(a) && build.FormatString(a) == build.FormatString(b)
}

func (e *Entries) SetInherited(r *rule.Rule, attr string, from build.Expr, files []string, owns EntryOwner) {
	var have build.Expr
	if old := e.Existing(r); old != nil {
		have = old.Attr(attr)
	}
	if merged, _ := e.Inherit(have, from, files, owns); merged != nil {
		r.SetAttr(attr, mergedExpr{merged})
		markMerged(r, attr)
	}
}

type mergedExpr struct{ expr build.Expr }

func (m mergedExpr) BzlExpr() build.Expr { return m.expr }

func (m mergedExpr) Merge(build.Expr) build.Expr { return m.expr }

func markMerged(r *rule.Rule, attr string) {
	merged := As[[]string](r.PrivateAttr(mergedKey))
	r.SetPrivateAttr(mergedKey, append(merged, attr))
}

func (e *Entries) merger(files []string, owns EntryOwner) listMerger {
	return listMerger{from: e.from(), generated: rule.ExprFromValue(files), entries: e, owns: owns}
}

func (e *Entries) Set(r *rule.Rule, attr string, files []string, owns EntryOwner) {
	if len(files) == 0 {
		if old := e.Existing(r); old == nil || e.Merge(old.Attr(attr), files, owns) == nil {
			if old != nil && (carried(r, old, attr) || e.allGone(old, attr)) {
				r.DelAttr(attr)
			}
			return
		}
	}
	r.SetAttr(attr, e.merger(files, owns))
	markMerged(r, attr)
}

func carried(r, old *rule.Rule, attr string) bool {
	return r.Attr(attr) != nil && !KeptAttr(old, attr) && SameExpr(r.Attr(attr), old.Attr(attr))
}

func (e *Entries) Kept(r *rule.Rule, attr string) bool {
	old := e.Existing(r)
	return old != nil && KeptAttr(old, attr)
}

func KeptAttr(r *rule.Rule, attr string) bool {
	comments := r.AttrComments(attr)
	return r.ShouldKeep() || comments != nil && rule.ShouldKeep(&build.Ident{Comments: *comments})
}

func (e *Entries) allGone(old *rule.Rule, attr string) bool {
	list, literal := old.Attr(attr).(*build.ListExpr)
	return literal && !KeptAttr(old, attr) && len(list.List) > 0 && !slices.ContainsFunc(list.List, func(item build.Expr) bool {
		value, text := item.(*build.StringExpr)
		return !text || rule.ShouldKeep(item) || e.Classify(item) != MissingEntry || !e.Gone(value.Value)
	})
}

func (e *Entries) mayProvide(old *rule.Rule, attr string) bool {
	if old == nil || old.Attr(attr) == nil {
		return false
	}
	list, selects, ok := splitSelects(old.Attr(attr))
	return KeptAttr(old, attr) || !ok || len(selects) > 0 || slices.ContainsFunc(list.List, func(item build.Expr) bool {
		kind := e.Classify(item)
		if kind == MissingEntry {
			return !e.Gone(MustAs[*build.StringExpr](item).Value)
		}
		return kind != FileEntry && kind != GeneratedEntry
	})
}

func (e *Entries) SetFileRefs(r *rule.Rule, attr string, sourceExts []string, refs map[string][]string, left func(file string) bool) error {
	if e.Kept(r, attr) {
		return nil
	}
	files, err := e.FileRefs(r, attr, sourceExts, refs)
	if err != nil {
		return err
	}
	owned := OwnsFileRef(append(r.AttrStrings("srcs"), r.AttrString("main")))
	e.Set(r, attr, files, func(entry string, kind EntryKind) bool {
		return owned(entry, kind) || left != nil && left(entry)
	})
	return nil
}

func (e *Entries) FileRefs(r *rule.Rule, attr string, sourceExts []string, refs map[string][]string) ([]string, error) {
	byHand := fmt.Sprintf("write this %s by hand and add # gazelle:exclude", r.Kind())
	tracked := append(r.AttrStrings("srcs"), r.AttrString("main"))
	provided := e.mayProvide(e.Existing(r), attr)
	dirs := map[string]bool{".": true}
	for src := range refs {
		dirs[path.Dir(src)] = true
	}
	var files []string
	for _, src := range slices.Sorted(maps.Keys(refs)) {
		for _, raw := range refs[src] {
			ref := path.Join(path.Dir(src), raw)
			switch {
			case path.IsAbs(raw) || strings.Contains(raw, "\\") || !dirs[path.Dir(ref)]:
				return nil, fmt.Errorf("%s reads %q outside this directory; move it here or %s", src, raw, byHand)
			case slices.Contains(tracked, ref):
			case e.index().outputs[ref]:
				files = append(files, ref)
			case !slices.Contains(e.args.RegularFiles, ref):
				if !provided {
					return nil, fmt.Errorf("%s reads %q, which is missing from this directory and is not an output of a rule here", src, raw)
				}
			case slices.Contains(sourceExts, filepath.Ext(ref)):
				return nil, fmt.Errorf("%s imports %q, which generation leaves out of srcs; rename it or %s", src, raw, byHand)
			default:
				files = append(files, ref)
			}
		}
	}
	slices.Sort(files)
	return slices.Compact(files), nil
}

func OwnsFileRef(tracked []string) EntryOwner {
	return func(entry string, kind EntryKind) bool {
		return kind == MissingEntry || slices.Contains(tracked, entry)
	}
}
