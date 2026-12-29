package common

import (
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const computedKey = "dx_computed_attrs"

const (
	dependedKey = "dx_depended_labels"
	writtenKey  = "dx_written_rule"
	packageKey  = "dx_package_labels"
	settledKey  = "dx_settled_imports"
)

var globs sync.Map

func callsNamed(call *build.CallExpr, names ...string) bool {
	switch fn := call.X.(type) {
	case *build.Ident:
		return slices.Contains(names, fn.Name)
	case *build.DotExpr:
		return slices.Contains(names, fn.Name)
	}
	return false
}

func IsSelect(call *build.CallExpr) bool { return callsNamed(call, "select", "with_or", "on_windows") }

func ExprSources(file *rule.File, expr build.Expr) []string {
	var out []string
	for _, item := range ExprStrings(file, expr) {
		out = append(out, item.Value)
	}
	return out
}

func ExprStrings(file *rule.File, expr build.Expr) []*build.StringExpr {
	if file == nil || file.File == nil {
		return exprStrings(file, nil, expr)
	}
	return exprStrings(file, file.File.Stmt, expr)
}

func exprStrings(file *rule.File, stmts []build.Expr, expr build.Expr) []*build.StringExpr {
	var out []*build.StringExpr
	add := func(exprs ...build.Expr) {
		for _, x := range exprs {
			out = append(out, exprStrings(file, stmts, x)...)
		}
	}
	switch e := expr.(type) {
	case *build.StringExpr:
		return []*build.StringExpr{e}
	case *build.Ident:
		if value, before := constant(stmts, e.Name); value != nil {
			return exprStrings(file, before, value)
		}
	case *build.ListExpr:
		add(e.List...)
	case *build.ParenExpr:
		add(e.X)
	case *build.BinaryExpr:
		add(e.X, e.Y)
	case *build.DictExpr:
		for _, kv := range e.List {
			add(kv.Value)
		}
	case *build.CallExpr:
		if callsNamed(e, "glob") {
			for _, src := range globSources(file, e) {
				out = append(out, &build.StringExpr{Value: src})
			}
			return out
		}
		for _, arg := range e.List {
			if _, keyword := arg.(*build.AssignExpr); !keyword {
				add(arg)
			}
		}
	}
	return out
}

type globCall struct{ include, exclude []string }

func parseGlob(call *build.CallExpr) globCall {
	var g globCall
	for i, arg := range call.List {
		name := ""
		if i < 2 {
			name = []string{"include", "exclude"}[i]
		}
		if assign, ok := arg.(*build.AssignExpr); ok {
			if key, keyOK := assign.LHS.(*build.Ident); keyOK {
				name, arg = key.Name, assign.RHS
			}
		}
		switch name {
		case "include":
			g.include = append(g.include, ExprSources(nil, arg)...)
		case "exclude":
			g.exclude = append(g.exclude, ExprSources(nil, arg)...)
		}
	}
	return g
}

func (g globCall) reaches(dir string) bool {
	segments := strings.Split(dir, "/")
	return slices.ContainsFunc(g.include, func(pattern string) bool {
		return slices.ContainsFunc(expandBraces(pattern), func(p string) bool { return matchesBelow(strings.Split(p, "/"), segments) })
	}) && !slices.ContainsFunc(g.exclude, func(pattern string) bool {
		whole := strings.TrimSuffix(pattern, "/*")
		return path.Base(whole) == "**" && MatchGlob(whole, dir)
	})
}

func matchesBelow(pat, dir []string) bool {
	if len(pat) == 0 {
		return false
	}
	if pat[0] == "**" || len(dir) == 0 {
		return true
	}
	ok, err := path.Match(pat[0], dir[0])
	return err == nil && ok && matchesBelow(pat[1:], dir[1:])
}

func matchesAny(patterns []string, name string) bool {
	return slices.ContainsFunc(patterns, func(pattern string) bool { return MatchGlob(pattern, name) })
}

type globKey struct {
	call                  *build.CallExpr
	dir, include, exclude string
}

func globSources(file *rule.File, call *build.CallExpr) []string {
	return globFiles(file, call, parseGlob(call))
}

func globFiles(file *rule.File, call *build.CallExpr, g globCall) []string {
	if file == nil || file.Path == "" {
		return nil
	}
	key := globKey{call, filepath.Dir(file.Path), strings.Join(g.include, "\x00"), strings.Join(g.exclude, "\x00")}
	if found, ok := globs.Load(key); ok {
		return MustAs[[]string](found)
	}
	out := walkGlob(file, g)
	globs.Store(key, out)
	return out
}

func walkGlob(file *rule.File, g globCall) []string {
	if file == nil || file.Path == "" {
		return nil
	}
	dir := filepath.Dir(file.Path)
	var out []string
	err := WalkFollow(os.DirFS(dir), ".", func(name string, isDir bool) error {
		if !isDir {
			if matchesAny(g.include, name) && !matchesAny(g.exclude, name) {
				out = append(out, name)
			}
			return nil
		}
		if !g.reaches(name) || slices.ContainsFunc(config.DefaultValidBuildFileNames, func(build string) bool {
			return RegularFile(filepath.Join(dir, filepath.FromSlash(name), build))
		}) {
			return fs.SkipDir
		}
		return nil
	})
	if err != nil {
		FailRead(Errors.failFor("glob"), "glob", file.Pkg, strings.Join(g.include, ", "), err)
	}
	return out
}

func globbedByDir(file *rule.File, call *build.CallExpr) []string {
	if !callsNamed(call, "glob") {
		return nil
	}
	var named []string
	for _, pattern := range parseGlob(call).include {
		if root, _, nested := strings.Cut(pattern, "/"); nested && !strings.ContainsAny(root, "*?[{") {
			named = append(named, pattern)
		}
	}
	if len(named) == 0 {
		return nil
	}
	return slices.DeleteFunc(slices.Clone(globSources(file, call)), func(src string) bool { return !matchesAny(named, src) })
}

func splitSelects(expr build.Expr) (list *build.ListExpr, selects []build.Expr, ok bool) {
	switch e := expr.(type) {
	case *build.ListExpr:
		return e, nil, true
	case *build.ParenExpr:
		return splitSelects(e.X)
	case *build.CallExpr:
		return &build.ListExpr{}, []build.Expr{e}, IsSelect(e)
	case *build.BinaryExpr:
		left, leftSelects, leftOK := splitSelects(e.X)
		right, rightSelects, rightOK := splitSelects(e.Y)
		if e.Op != "+" || !leftOK || !rightOK {
			return nil, nil, false
		}
		joined := &build.ListExpr{List: slices.Concat(left.List, right.List), ForceMultiLine: left.ForceMultiLine || right.ForceMultiLine}
		return joined, append(leftSelects, rightSelects...), true
	}
	return nil, nil, false
}

func ListedStrings(expr build.Expr) []string {
	list, _, ok := splitSelects(expr)
	if !ok {
		return nil
	}
	var listed []string
	for _, item := range list.List {
		if s, sOK := item.(*build.StringExpr); sOK {
			listed = append(listed, s.Value)
		}
	}
	return listed
}

type listMerger struct {
	from      label.Label
	generated build.Expr
	entries   *Entries
	owns      EntryOwner
	resolved  string
	file      *rule.File
}

func KeepSelects(from label.Label, items []string) rule.Merger {
	return listMerger{from: from, generated: rule.ExprFromValue(items)}
}

func (m listMerger) BzlExpr() build.Expr { return m.generated }

func (m listMerger) Merge(old build.Expr) build.Expr {
	generated, literal := m.generated.(*build.ListExpr)
	list, selects, ok := splitSelects(old)
	if old == nil {
		list, ok = &build.ListExpr{}, true
	}
	if !literal {
		return old
	}
	if !ok || slices.ContainsFunc(list.List, computedItem) {
		if m.resolved == "" {
			return old
		}
		return m.addMissing(old, ListStrings(generated))
	}
	found := make(map[label.Label]bool)
	for _, item := range generated.List {
		if s, sOK := item.(*build.StringExpr); sOK {
			found[m.label(s.Value)] = true
		}
	}
	provided := make(map[label.Label]bool)
	for _, sel := range selects {
		for _, value := range ExprSources(nil, sel) {
			m.provide(provided, value)
		}
	}
	wanted := &build.ListExpr{ForceMultiLine: generated.ForceMultiLine}
	if m.entries != nil {
		for _, item := range list.List {
			if s, sOK := item.(*build.StringExpr); sOK && (found[m.label(s.Value)] || m.entries.handwritten(item, m.owns)) {
				wanted.List = append(wanted.List, item)
				m.provide(provided, s.Value)
			}
		}
	}
	written := NewWrittenLabels(m.from, ListStrings(list))
	var added []build.Expr
	for _, item := range generated.List {
		s, sOK := item.(*build.StringExpr)
		switch {
		case !sOK:
			added = append(added, item)
		case !m.provides(provided, s.Value):
			added = append(added, written.Item(s.Value))
		}
	}
	if m.entries == nil {
		wanted.List = added
	}
	merged := rule.MergeList(wanted, list)
	if m.entries != nil && len(added) > 0 {
		if merged == nil {
			merged = &build.ListExpr{ForceMultiLine: list.ForceMultiLine}
		}
		merged.List = insertSorted(merged.List, added)
	}
	var out build.Expr
	if merged != nil {
		merged.Comments, merged.End = list.Comments, list.End
		out = merged
	}
	for _, sel := range selects {
		out = Plus(out, sel)
	}
	return out
}

func (m listMerger) addMissing(old build.Expr, generated []*build.StringExpr) build.Expr {
	items, unread := ReadItems(m.file, old)
	written := NewWrittenLabels(m.from, items)
	var added []build.Expr
	var missing []string
	for _, item := range generated {
		if !written.Has(item.Value) {
			added = append(added, item)
			missing = append(missing, item.Value)
		}
	}
	if len(unread) > 0 {
		NoticeUnread(m.from, m.resolved, unread, missing)
		return old
	}
	if len(added) == 0 {
		return old
	}
	if merged, ok := addItems(old, added); ok {
		return merged
	}
	return Plus(old, &build.ListExpr{List: added})
}

func insertSorted(list, added []build.Expr) []build.Expr {
	for _, item := range added {
		at := slices.IndexFunc(list, func(other build.Expr) bool {
			s, ok := other.(*build.StringExpr)
			return ok && s.Value > MustAs[*build.StringExpr](item).Value
		})
		if at < 0 {
			at = len(list)
		}
		list = slices.Insert(list, at, item)
	}
	return list
}

func (m listMerger) label(entry string) label.Label { return CanonicalLabel(m.from, entry) }

func (m listMerger) provide(provided map[label.Label]bool, entry string) {
	l := m.label(entry)
	if provided[l] {
		return
	}
	provided[l] = true
	if m.entries != nil {
		for _, content := range m.entries.contents(entry) {
			m.provide(provided, content)
		}
	}
}

func (m listMerger) provides(provided map[label.Label]bool, entry string) bool {
	if provided[m.label(entry)] {
		return true
	}
	if m.entries == nil {
		return false
	}
	name, local := m.entries.localName(entry)
	if !local {
		return false
	}
	for dir := range Parents(name) {
		if provided[m.label(dir)] && m.entries.classify(dir) == DirectoryEntry {
			return true
		}
	}
	return false
}

func computedItem(item build.Expr) bool {
	_, literal := item.(*build.StringExpr)
	return !literal && !rule.ShouldKeep(item)
}

func Plus(x, y build.Expr) build.Expr {
	if x == nil {
		return y
	}
	return &build.BinaryExpr{X: x, Op: "+", Y: y}
}

func keepWrittenDeps(args language.GenerateArgs, gen []*rule.Rule) {
	for _, r := range gen {
		if deps, ok := r.Attr("deps").(*build.ListExpr); ok {
			r.SetAttr("deps", listMerger{from: label.New(args.Config.RepoName, args.Rel, r.Name()), generated: deps})
		}
	}
}

type dependedValues map[string]map[label.Label]string

func dependedIn(r *rule.Rule, attr string) map[label.Label]string {
	return As[dependedValues](r.PrivateAttr(dependedKey))[attr]
}

func WrittenString(r *rule.Rule, attr string) string {
	if old := As[*rule.Rule](r.PrivateAttr(writtenKey)); old != nil {
		return old.AttrString(attr)
	}
	return ""
}

func rememberDepended(args language.GenerateArgs, kinds map[string]rule.KindInfo, gen []*rule.Rule) {
	if args.File == nil && len(gen) == 0 {
		return
	}
	entries := NewEntries(args, kinds)
	labels := func(r *rule.Rule, kind string) dependedValues {
		from := label.New(args.Config.RepoName, args.Rel, r.Name())
		found := make(dependedValues)
		for attr := range kinds[kind].ResolveAttrs {
			found[attr] = make(map[label.Label]string)
			for _, dep := range ExprSources(args.File, r.Attr(attr)) {
				if !entries.Gone(dep) {
					found[attr][CanonicalLabel(from, dep)] = dep
				}
			}
		}
		maps.Copy(found["deps"], found[associatesAttr])
		return found
	}
	for r, old := range regenerated(args.File, gen) {
		r.SetPrivateAttr(dependedKey, labels(old, r.Kind()))
		r.SetPrivateAttr(writtenKey, old)
	}
	if args.File == nil {
		return
	}
	used := make(map[label.Label]string)
	for _, old := range args.File.Rules {
		for _, deps := range labels(old, old.Kind()) {
			maps.Copy(used, deps)
		}
	}
	for _, r := range gen {
		r.SetPrivateAttr(packageKey, slices.Collect(maps.Keys(used)))
	}
}

type computedAttrs struct {
	file     *rule.File
	resolved map[string]bool
	old      map[string]build.Expr
}

func markComputed(args language.GenerateArgs, kinds map[string]rule.KindInfo, gen []*rule.Rule) {
	for r, old := range regenerated(args.File, gen) {
		merged := As[[]string](r.PrivateAttr(mergedKey))
		computed := computedAttrs{file: args.File, resolved: kinds[r.Kind()].ResolveAttrs, old: make(map[string]build.Expr)}
		for _, attr := range old.AttrKeys() {
			if !kinds[r.Kind()].MergeableAttrs[attr] && !kinds[r.Kind()].ResolveAttrs[attr] || slices.Contains(merged, attr) {
				continue
			}
			list, selects, ok := splitSelects(old.Attr(attr))
			if ok && (len(selects) > 0 || slices.ContainsFunc(list.List, computedItem)) || !ok && (computed.resolved[attr] || slices.Contains([]string{"srcs", "hdrs"}, attr)) {
				computed.old[attr] = old.Attr(attr)
			}
		}
		if len(computed.old) > 0 {
			r.SetPrivateAttr(computedKey, computed)
			KeepComputed(r, label.New(args.Config.RepoName, args.Rel, r.Name()))
		}
	}
}

func KeepComputed(r *rule.Rule, from label.Label) {
	computed := As[computedAttrs](r.PrivateAttr(computedKey))
	for attr, old := range computed.old {
		generated := r.Attr(attr)
		switch generated.(type) {
		case nil:
			generated = &build.ListExpr{}
		case *build.ListExpr:
		default:
			generated = old
		}
		kept := listMerger{from: from, generated: generated}
		if computed.resolved[attr] {
			kept.resolved, kept.file = attr, computed.file
		}
		r.SetAttr(attr, kept)
	}
}

func KeepListed(from label.Label, file *rule.File, attr string, generated build.Expr) rule.Merger {
	return KeepListedExcept(from, file, attr, generated, nil)
}

func KeepListedExcept(from label.Label, file *rule.File, attr string, generated build.Expr, dropped map[label.Label]bool) rule.Merger {
	return listAdder{listMerger{from: from, file: file, resolved: attr, generated: generated}, dropped}
}

type listAdder struct {
	listMerger
	dropped map[label.Label]bool
}

func (a listAdder) Merge(old build.Expr) build.Expr {
	return a.addMissing(dropItems(old, func(item build.Expr) bool {
		s, ok := item.(*build.StringExpr)
		return ok && !rule.ShouldKeep(s) && a.dropped[a.label(s.Value)]
	}), ListStrings(a.generated))
}
