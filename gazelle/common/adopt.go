package common

import (
	"cmp"
	"fmt"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"unicode"
	"unicode/utf8"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const (
	EnvDropDeps = "DX_GENERATE_DROP_DEPS"

	adoptedKey = "dx_adopted_rule"
)

var uncompiledAttrs = []string{
	"applicable_licenses", "compatible_with", "compile_data", "coverage_lib", "data", "exec_compatible_with", "exec_properties", "exports", "features", "licenses",
	"package_metadata", "restricted_to", "runtime_deps", "target_compatible_with", "toolchains",
}

type SourceFile struct {
	Name    string
	Content []byte
}

type SourceImports struct {
	Imports   any
	Mentioned []string
	Linked    string
	Partial   bool
}

type Adoption struct {
	Kinds  map[string]rule.KindInfo
	Judged []string
	Files  []string
	Also   func(r *rule.Rule) []string
	Read   func(r *rule.Rule, files []SourceFile) SourceImports
}

type adoptedRule struct {
	file      *rule.File
	dir       string
	files     []string
	text      string
	mentioned []string
	linked    string
	partial   bool
}

type writtenExpr struct{ written build.Expr }

func (w writtenExpr) BzlExpr() build.Expr { return w.written }

func (w writtenExpr) Merge(build.Expr) build.Expr { return w.written }

func adoptionOf(r *rule.Rule) (adoptedRule, bool) {
	adopted, ok := r.PrivateAttr(adoptedKey).(adoptedRule)
	return adopted, ok
}

func (l *SingleLang) Adopt(adoption Adoption) { l.adoptions = append(l.adoptions, adoption) }

func (d *discardReporter) Adopt(Adoption) {}

func (l *SingleLang) AdoptInto(args language.GenerateArgs, result language.GenerateResult, adoption Adoption) language.GenerateResult {
	l.adoptions = []Adoption{adoption}
	return l.adoptWritten(args, result)
}

func (l *SingleLang) adoptWritten(args language.GenerateArgs, result language.GenerateResult) language.GenerateResult {
	if args.File == nil || len(l.adoptions) == 0 {
		return result
	}
	taken := make(map[*rule.Rule]bool)
	for _, r := range slices.Concat(result.Gen, result.Empty) {
		if old, err := merger.Match(args.File.Rules, r, l.spec.Kinds[r.Kind()], args.Config.AliasMap); err == nil && old != nil {
			taken[old] = true
		}
	}
	owners, entries := FileOwners(args, l.spec.Kinds), NewEntries(args, l.spec.Kinds)
	var adopted []*rule.Rule
	for _, old := range args.File.Rules {
		i := slices.IndexFunc(l.adoptions, func(a Adoption) bool { _, ok := a.Kinds[old.Kind()]; return ok })
		if i < 0 || taken[old] || old.ShouldKeep() {
			continue
		}
		tested, sibling := SiblingName(args.Config, args.Rel, old.AttrString(crateAttr))
		owns := func(o Owner) bool {
			return o.Ours() && (o.Kind == old.Kind() && o.Name == old.Name() || sibling && o.Name == tested)
		}
		listed := slices.Sorted(maps.Keys(owners.Where(owns)))
		for _, attr := range l.adoptions[i].Files {
			listed = append(listed, LocalSources(args.File, old, attr)...)
		}
		if also := l.adoptions[i].Also; also != nil {
			listed = slices.Compact(slices.Sorted(slices.Values(append(listed, also(old)...))))
		}
		state := adoptedRule{file: args.File, dir: args.Dir, partial: slices.ContainsFunc(owners.beyond, owns) ||
			slices.ContainsFunc(owners.unread, func(o Owner) bool { return o.Name == old.Name() || sibling && o.Name == tested })}
		written, dropped := entries.withoutGone(old, l.adoptions[i].Files)
		var files []SourceFile
		for _, name := range listed {
			if dropped[name] {
				continue
			}
			if !sourceOnDisk(args.Dir, name) || excludedSource(args, name) {
				state.partial = true
				continue
			}
			content, err := ReadSource(filepath.Join(args.Dir, filepath.FromSlash(name)))
			if err != nil {
				l.FailRead(args.Rel, name, err)
				continue
			}
			files = append(files, SourceFile{Name: name, Content: content})
			state.files = append(state.files, name)
			state.text += plainText(string(content)) + "\n"
		}
		if len(files) == 0 {
			continue
		}
		r := rule.NewRule(old.Kind(), old.Name())
		for _, attr := range old.AttrKeys() {
			if attr != "name" {
				r.SetAttr(attr, writtenExpr{cmp.Or(written[attr], old.Attr(attr))})
			}
		}
		read := l.adoptions[i].Read(r, files)
		state.mentioned, state.linked = read.Mentioned, read.Linked
		state.partial = state.partial || read.Partial || KeptAttr(old, depsAttr(l.spec.Kinds[old.Kind()])) || slices.ContainsFunc(old.AttrKeys(), func(attr string) bool {
			return !l.judges(old.Kind(), attr) && !slices.Contains(slices.Concat(l.adoptions[i].Judged, l.adoptions[i].Files), attr) && mayNameSource(args, old.Attr(attr))
		})
		r.SetPrivateAttr(adoptedKey, state)
		adopted = append(adopted, r)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, read.Imports)
	}
	rememberDepended(args, l.spec.Kinds, adopted)
	if os.Getenv(EnvDropDeps) != "" {
		l.dropBeforeResolving(args, result, len(adopted))
	}
	return result
}

func (e *Entries) withoutGone(r *rule.Rule, files []string) (written map[string]build.Expr, dropped map[string]bool) {
	written, dropped = make(map[string]build.Expr), make(map[string]bool)
	if isProgram(e.kinds, r) {
		return written, dropped
	}
	mains := LocalSources(e.args.File, r, "main")
	for _, attr := range r.AttrKeys() {
		if !e.kinds[r.Kind()].MergeableAttrs[attr] || !holdsFiles(attr) && !slices.Contains(files, attr) || KeptAttr(r, attr) {
			continue
		}
		var gone []string
		left := dropItems(r.Attr(attr), func(item build.Expr) bool {
			entry, literal := item.(*build.StringExpr)
			if !literal || rule.ShouldKeep(item) || !e.Gone(entry.Value) || slices.Contains(mains, entry.Value) {
				return false
			}
			gone = append(gone, entry.Value)
			return true
		})
		if left == nil || len(gone) == 0 {
			continue
		}
		written[attr] = left
		for _, name := range gone {
			dropped[name] = true
		}
	}
	return written, dropped
}

func (l *SingleLang) dropBeforeResolving(args language.GenerateArgs, result language.GenerateResult, count int) {
	resolveRule := l.spec.Resolve
	if resolveRule == nil {
		resolveRule = l.Resolve
	}
	first := len(result.Gen) - count
	run := resolveAll(args, result.Gen[first:], result.Imports[first:], resolveRule)
	graph := buildGraphOf(args.Config)
	graph.drops = append(graph.drops, func(ix *resolve.RuleIndex) {
		graph.dropping = true
		defer func() { graph.dropping = false }()
		run(ix)
	})
}

func (l *SingleLang) judges(kind, attr string) bool {
	return l.spec.Kinds[kind].ResolveAttrs[attr] || slices.ContainsFunc([][]string{ownerAttrs, textAttrs, uncompiledAttrs, l.spec.CompileDeps}, func(known []string) bool {
		return slices.Contains(known, attr)
	})
}

func mayNameSource(args language.GenerateArgs, expr build.Expr) bool {
	names := func(value string) bool {
		return isLabel(value) || !strings.HasPrefix(value, "-") && (strings.ContainsAny(value, "./") || sourceOnDisk(args.Dir, value) ||
			slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool { return r.Name() == value }))
	}
	items, unread := ReadItems(args.File, expr)
	return slices.ContainsFunc(items, func(item *build.StringExpr) bool { return names(item.Value) }) ||
		slices.ContainsFunc(unread, func(expr build.Expr) bool {
			switch e := expr.(type) {
			case *build.StringExpr:
				return names(e.Value)
			case *build.LiteralExpr:
				return false
			case *build.Ident:
				return !slices.Contains([]string{"True", "False", "None"}, e.Name)
			}
			return true
		}) ||
		slices.ContainsFunc(Addends(expr), func(part build.Expr) bool { _, dict := part.(*build.DictExpr); return dict })
}

func JoinSources(args language.GenerateArgs, kinds map[string]rule.KindInfo, r *rule.Rule, joined []string) {
	from := label.New(args.Config.RepoName, args.Rel, r.Name())
	entries := NewEntries(args, kinds)
	gone := make(map[label.Label]bool)
	for _, src := range LocalSources(args.File, ExistingRule(args.File, r.Kind(), r.Name()), "srcs") {
		if entries.Gone(src) {
			gone[CanonicalLabel(from, src)] = true
		}
	}
	r.SetAttr("srcs", KeepListedExcept(from, args.File, "srcs", rule.ExprFromValue(joined), gone))
}

type SourceNames struct {
	Declares, Imports, Mentioned []string
	Partial                      bool
}

func ReadNames(files []SourceFile, parse func(file SourceFile) SourceNames) SourceImports {
	var out SourceImports
	own, imported := make(map[string]bool), make(map[string]bool)
	for _, file := range files {
		names := parse(file)
		out.Partial = out.Partial || names.Partial
		for _, name := range names.Declares {
			own[name] = true
		}
		for _, name := range names.Imports {
			imported[name] = true
		}
		out.Mentioned = slices.Concat(out.Mentioned, names.Declares, names.Imports, names.Mentioned)
	}
	maps.DeleteFunc(imported, func(name string, _ bool) bool { return own[name] })
	out.Imports = WrapImportSet(slices.Sorted(maps.Keys(imported)))
	return out
}

func (spec SingleDirSpec) adoption(args language.GenerateArgs, kinds map[string]rule.KindInfo) Adoption {
	libraries := sync.OnceValue(func() map[string]bool {
		return FileOwners(args, kinds).Where(func(o Owner) bool { return o.Ours() && o.Kind == spec.LibraryKind })
	})
	return Adoption{Kinds: kinds, Read: func(r *rule.Rule, files []SourceFile) SourceImports {
		test := spec.Tests != nil && spec.Tests.generatedKind(r.Kind())
		var out SourceImports
		if test || spec.binaryKind(r.Kind()) {
			if name, err := dirLibraryName(args, spec); err == nil {
				out.Linked = name
			}
		}
		var raw, names []string
		var scope ImportScope
		own := make(map[string]bool)
		for _, file := range files {
			known := spec.IsSource(file.Name) || spec.IsHeader != nil && spec.IsHeader(file.Name) ||
				spec.Tests != nil && spec.Tests.IsSource(file.Name)
			if !known {
				out.Partial = true
				continue
			}
			parsed := spec.parseFile(file.Name, file.Content)
			parsed.Main = false
			out.Partial = out.Partial || parsed.PackageErr != nil
			if test {
				parsed.ImportScope = spec.Tests.scope(parsed)
			}
			scope.merge(parsed, func(name string) bool { return slices.Contains(raw, name) })
			raw = append(raw, parsed.Imports...)
			if spec.Declares != nil {
				own[spec.Declares(file.Content)] = true
			}
			if spec.Siblings != nil {
				for sibling, id := range spec.Siblings(file.Content) {
					out.Mentioned = append(out.Mentioned, id)
					if libraries()[sibling] {
						raw = append(raw, id)
					}
				}
			}
			if spec.Mentions != nil {
				out.Mentioned = append(out.Mentioned, spec.Mentions(file.Content)...)
			}
			names = append(names, file.Name)
		}
		out.Mentioned = append(out.Mentioned, raw...)
		if spec.Tests != nil && spec.Tests.benchKind == r.Kind() {
			raw = slices.DeleteFunc(raw, isJMHImport)
		}
		raw = slices.DeleteFunc(raw, func(name string) bool {
			return own[name] || slices.ContainsFunc(files, func(file SourceFile) bool { return name == file.Name || name == path.Join(args.Rel, file.Name) })
		})
		if test {
			out.Imports = spec.wrap(names, spec.unresolvedImports(args, raw, spec.Tests.IsImplicit), scope)
			return out
		}
		imports, _ := spec.libraryImports(args, raw)
		out.Imports = spec.wrap(names, imports, scope)
		return out
	}}
}

func (l *SingleLang) Indexed(r *rule.Rule, f *rule.File, specs []resolve.ImportSpec) []resolve.ImportSpec {
	if f == nil {
		return specs
	}
	names := make([]string, 0, len(specs))
	for _, spec := range specs {
		if spec.Lang != webFileIndex && spec.Lang != npmMemberIndex {
			names = append(names, spec.Imp)
		}
	}
	if len(names) == 0 {
		delete(l.provided, label.New("", f.Pkg, r.Name()))
		return specs
	}
	if l.provided == nil {
		l.provided = make(map[label.Label][]string)
	}
	l.provided[label.New("", f.Pkg, r.Name())] = names
	return specs
}

func (l *SingleLang) sourceIDs(file string) ([]string, error) {
	if l.spec.Source != nil {
		ids, _, err := l.spec.Source(file)
		return ids, err
	}
	if l.spec.QualifiedIDs != nil {
		return l.spec.QualifiedIDs(file)
	}
	return nil, nil
}

func plainText(text string) string {
	return strings.ToLower(strings.ReplaceAll(text, "_", ""))
}

func containsWord(text, word string) bool {
	if word == "" {
		return false
	}
	inWord := func(r rune) bool { return unicode.IsLetter(r) || unicode.IsDigit(r) }
	for {
		before, after, found := strings.Cut(text, word)
		if !found {
			return false
		}
		last, _ := utf8.DecodeLastRuneInString(before)
		next, _ := utf8.DecodeRuneInString(after)
		if !inWord(last) && !inWord(next) {
			return true
		}
		text = after
	}
}

func (l *SingleLang) reachable(adopted adoptedRule, pkg string) func(dep label.Label) bool {
	names := sync.OnceValue(func() []string {
		reached := slices.Clone(adopted.mentioned)
		for _, file := range adopted.files {
			ids, err := l.sourceIDs(filepath.Join(adopted.dir, filepath.FromSlash(file)))
			if err != nil {
				l.FailRead(pkg, file, err)
			}
			reached = append(reached, ids...)
		}
		return reached
	})
	return func(dep label.Label) bool {
		provided := l.provided[dep]
		return len(provided) == 0 || slices.ContainsFunc(provided, func(id string) bool {
			return slices.ContainsFunc(names(), func(name string) bool {
				return name == id || strings.HasPrefix(name, id+".") || strings.HasSuffix(name, "/"+id) || strings.HasSuffix(id, "/"+name)
			}) || containsWord(adopted.text, plainText(id))
		})
	}
}

func NoticeUnchecked(file *rule.File, r *rule.Rule, cause string) {
	buildFile := fileBuildPath(file)
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf("%s %q in %s: dx did not check its deps: %s", r.Kind(), r.Name(), buildFile, cause)})
}

func withoutListedPackages(from label.Label, needed, locked, listed []string) []string {
	return slices.DeleteFunc(slices.Clone(needed), func(need string) bool {
		whole := CanonicalLabel(from, need)
		return slices.Contains(locked, need) && whole.Pkg != "" && whole.Name == path.Base(whole.Pkg) &&
			slices.ContainsFunc(listed, func(item string) bool {
				dep := CanonicalLabel(from, item)
				return dep.Repo == whole.Repo && (dep.Pkg == whole.Pkg || dep.Pkg == "" && dep.Name == whole.Repo)
			})
	})
}

func listedDeps(r *rule.Rule, file *rule.File, spec ResolveSpec) []string {
	var listed []string
	for _, attr := range append([]string{spec.Attr}, spec.CompileDeps...) {
		listed = append(listed, attrLabels(file, r, attr)...)
	}
	return listed
}

func unneededDeps(graph *buildGraph, old build.Expr, adopted adoptedRule, from label.Label, spec ResolveSpec, listed, needed []string) []string {
	if _, unread := ReadItems(adopted.file, old); adopted.partial || len(unread) > 0 || spec.Reachable == nil {
		return nil
	}
	have := graph.actuals(from, needed)
	have[label.New("", from.Pkg, adopted.linked)] = true
	uses := func(dep label.Label) bool { return have[dep] || spec.Reachable(dep) }
	var unneeded []string
	for _, part := range Addends(old) {
		list, ok := part.(*build.ListExpr)
		if !ok {
			continue
		}
		for _, item := range list.List {
			s, literal := item.(*build.StringExpr)
			if literal && !rule.ShouldKeep(s) && !slices.ContainsFunc(graph.actual(CanonicalLabel(from, s.Value)), uses) {
				unneeded = append(unneeded, s.Value)
			}
		}
	}
	if len(unneeded) > 0 && len(spec.MacroKinds) > 0 && slices.ContainsFunc(graph.reachable(graph.actuals(from, slices.Concat(listed, needed))), func(target label.Label) bool {
		return slices.Contains(spec.MacroKinds, graph.kinds[target])
	}) {
		return nil
	}
	return unneeded
}

func keepForMacros(graph *buildGraph, r *rule.Rule, adopted adoptedRule, from label.Label, spec ResolveSpec, listed, needed, unneeded []string) []string {
	if len(unneeded) == 0 || spec.MacroUses == nil {
		return unneeded
	}
	used := slices.DeleteFunc(slices.Concat(listed, needed), func(dep string) bool { return slices.Contains(unneeded, dep) })
	notice := func(deps []string, cause string) {
		if graph.dropping {
			return
		}
		buildFile := fileBuildPath(adopted.file)
		depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
			"%s %q in %s lists %s in %s, and none of its sources imports it; dx keeps it, because %s. If nothing uses it, remove it; a \"# keep\" comment on the line ends this notice",
			r.Kind(), r.Name(), buildFile, strings.Join(deps, ", "), spec.Attr, cause,
		)})
	}
	for {
		libraries := graph.reachable(graph.actuals(from, used))
		found := false
		for _, library := range libraries {
			kept := slices.DeleteFunc(slices.Clone(unneeded), func(dep string) bool {
				return !spec.MacroUses(library, graph.actual(CanonicalLabel(from, dep))).Named
			})
			if len(kept) > 0 {
				found = true
				notice(kept, fmt.Sprintf("a macro that %s exports may use it", library))
				used = append(used, kept...)
				unneeded = slices.DeleteFunc(slices.Clone(unneeded), func(dep string) bool { return slices.Contains(kept, dep) })
			}
		}
		if len(unneeded) == 0 {
			return nil
		}
		if found {
			continue
		}
		for _, library := range libraries {
			if spec.MacroUses(library, nil).Unread {
				notice(unneeded, fmt.Sprintf("%s may export a macro that uses it, and dx cannot read all sources of that library", library))
				return nil
			}
		}
		return unneeded
	}
}

func depsOnMissingFolders(c *config.Config, old build.Expr, from label.Label, needed []string) []string {
	var gone []string
	for _, part := range Addends(old) {
		list, ok := part.(*build.ListExpr)
		if !ok {
			continue
		}
		for _, item := range list.List {
			s, literal := item.(*build.StringExpr)
			if !literal || rule.ShouldKeep(s) || slices.Contains(needed, s.Value) {
				continue
			}
			if dep := CanonicalLabel(from, s.Value); dep.Repo == "" && dep.Pkg != from.Pkg && isMissing(c, dep.Pkg) {
				gone = append(gone, s.Value)
			}
		}
	}
	return gone
}

func noticeGoneDeps(r *rule.Rule, buildFile string, spec ResolveSpec, gone []string) {
	if len(gone) == 0 {
		return
	}
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
		"%s %q in %s loses %s from %s: that folder does not exist",
		r.Kind(), r.Name(), buildFile, strings.Join(gone, ", "), spec.Attr,
	)})
}

func resolveAdopted(c *config.Config, r *rule.Rule, adopted adoptedRule, from label.Label, spec ResolveSpec, imported importedDeps, stale func(dep label.Label) bool) {
	old := r.Attr(spec.Attr)
	graph := buildGraphOf(c)
	listed := listedDeps(r, adopted.file, spec)
	needed := withoutListedPackages(from, imported.deps, imported.locked, listed)
	var unneeded []string
	if imported.placed {
		unneeded = unneededDeps(graph, old, adopted, from, spec, listed, needed)
	}
	unneeded = keepForMacros(graph, r, adopted, from, spec, listed, needed, unneeded)
	gone := depsOnMissingFolders(c, old, from, needed)
	unneeded = slices.DeleteFunc(unneeded, func(dep string) bool { return slices.Contains(gone, dep) })
	if graph.dropping {
		graph.remove(from, unneeded)
		return
	}
	drop := make(map[label.Label]bool)
	for _, dep := range gone {
		drop[CanonicalLabel(from, dep)] = true
	}
	imports := canonicalLabels(from, imported.deps)
	for _, dep := range slices.Concat(listed, graph.removedDeps(from, old)) {
		if target := CanonicalLabel(from, dep); stale(target) && !slices.Contains(imports, target) || graph.removed[inRepo(target)] {
			drop[target] = true
		}
	}
	noticeGoneDeps(r, fileBuildPath(adopted.file), spec, gone)
	if os.Getenv(EnvDropDeps) != "" {
		for _, dep := range unneeded {
			drop[CanonicalLabel(from, dep)] = true
		}
	} else if len(unneeded) > 0 {
		buildFile := fileBuildPath(adopted.file)
		depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
			"%s %q in %s lists %s in %s, and none of its sources imports it; \"dx check --apply %s\" removes it, a \"# keep\" comment on the line keeps it",
			r.Kind(), r.Name(), buildFile, strings.Join(unneeded, ", "), spec.Attr, path.Join(".", from.Pkg),
		)})
	}
	have := graph.actuals(from, listed)
	needed = graph.withoutCycles(c, from, slices.DeleteFunc(needed, func(need string) bool {
		return !slices.ContainsFunc(graph.actual(CanonicalLabel(from, need)), func(target label.Label) bool { return !have[target] })
	}), nil)
	if old == nil && len(needed) == 0 {
		return
	}
	r.SetAttr(spec.Attr, KeepListedExcept(from, adopted.file, spec.Attr, rule.ExprFromValue(needed), drop))
}

func (spec SingleFileSpec) adoption(args language.GenerateArgs, kinds map[string]rule.KindInfo) Adoption {
	return Adoption{Kinds: kinds, Read: func(_ *rule.Rule, files []SourceFile) SourceImports {
		var out SourceImports
		var refs []ImportRef
		for _, file := range files {
			if !spec.IsSource(file.Name) {
				out.Partial = true
				continue
			}
			refs = append(refs, spec.parseRefs(args, file.Name, file.Content)...)
		}
		for _, ref := range refs {
			out.Mentioned = append(out.Mentioned, ref.Root)
		}
		out.Imports = spec.Wrap(spec.unresolvedRefs(args, refs))
		return out
	}}
}
