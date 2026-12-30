package common

import (
	"fmt"
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const mappedMacrosKey = "dx_mapped_macros"

type mappedMacro struct{ kind, name, load string }

type loadedMacro struct {
	load *rule.Load
	name string
	from label.Label
}

func inheritMappedMacros(c *config.Config, f *rule.File) []mappedMacro {
	seen := As[[]mappedMacro](c.Exts[mappedMacrosKey])
	kinds := make(map[string]bool)
	for _, d := range f.Directives {
		if fields := strings.Fields(d.Value); d.Key == "map_kind" && len(fields) == 3 {
			kinds[fields[0]] = true
		}
	}
	if len(kinds) == 0 {
		return seen
	}
	for _, macro := range seen {
		kinds[macro.kind] = true
	}
	seen = slices.Clone(seen)
	for _, kind := range slices.Sorted(maps.Keys(kinds)) {
		if to, ok := finalMapping(c.KindMap, kind); ok {
			if macro := (mappedMacro{kind, to.KindName, to.KindLoad}); !slices.Contains(seen, macro) {
				seen = append(seen, macro)
			}
		}
	}
	c.Exts[mappedMacrosKey] = seen
	return seen
}

func macroFile(c *config.Config, pkg, load string) label.Label {
	root, repo := WorkspaceRoot(c, pkg), c.RepoName
	if root != "" {
		repo = ""
	}
	file := CanonicalLabel(label.New(repo, strings.TrimPrefix(strings.TrimPrefix(pkg, root), "/"), ""), load)
	if file.Repo == "" {
		file.Pkg = path.Join(root, file.Pkg)
	}
	return file
}

func missingMacroFile(c *config.Config, file label.Label) (bool, error) {
	if file.Repo != "" || file.Relative {
		return false, nil
	}
	found, err := FindFile(c, path.Join(file.Pkg, file.Name))
	return !found && err == nil, err
}

func loadedMacros(c *config.Config, f *rule.File) []loadedMacro {
	var macros []loadedMacro
	for _, load := range f.Loads {
		for _, symbol := range load.SymbolPairs() {
			if symbol.From == symbol.To {
				macros = append(macros, loadedMacro{load, symbol.To, macroFile(c, f.Pkg, load.Name())})
			}
		}
	}
	return macros
}

func (m loadedMacro) is(c *config.Config, f *rule.File, to config.MappedKind) bool {
	return m.name == to.KindName && m.from == macroFile(c, f.Pkg, to.KindLoad)
}

func (m loadedMacro) usedBy(r *rule.Rule) bool {
	return r.Kind() == m.name || m.firstArg(r) != nil
}

func (m loadedMacro) firstArg(r *rule.Rule) *build.Ident {
	if args := r.Args(); len(args) > 0 {
		if ident := As[*build.Ident](args[0]); ident != nil && ident.Name == m.name {
			return ident
		}
	}
	return nil
}

func (m loadedMacro) mappings(c *config.Config, f *rule.File, seen []mappedMacro) []config.MappedKind {
	var now []config.MappedKind
	add := func(kind string) {
		to, ok := finalMapping(c.KindMap, kind)
		if ok && !slices.ContainsFunc(now, func(other config.MappedKind) bool {
			return other.KindName == to.KindName && macroFile(c, f.Pkg, other.KindLoad) == macroFile(c, f.Pkg, to.KindLoad)
		}) {
			now = append(now, to)
		}
	}
	for _, macro := range seen {
		between := slices.ContainsFunc(seen, func(other mappedMacro) bool { return other.name == macro.kind && other.kind != macro.kind })
		if !between && m.is(c, f, config.MappedKind{KindName: macro.name, KindLoad: macro.load}) {
			add(macro.kind)
		}
	}
	return now
}

func (m loadedMacro) sameName(c *config.Config, seen []mappedMacro) []config.MappedKind {
	var now []config.MappedKind
	for _, macro := range seen {
		if to, ok := finalMapping(c.KindMap, macro.kind); ok && to.KindName == m.name && !slices.ContainsFunc(now, func(other config.MappedKind) bool { return other.KindLoad == to.KindLoad }) {
			now = append(now, to)
		}
	}
	return now
}

func FollowMappedMacros(c *config.Config, f *rule.File) {
	seen := inheritMappedMacros(c, f)
	if len(seen) == 0 {
		return
	}
	for _, macro := range loadedMacros(c, f) {
		if !slices.ContainsFunc(f.Rules, macro.usedBy) {
			continue
		}
		now := macro.mappings(c, f, seen)
		if len(now) == 0 {
			if missing, err := missingMacroFile(c, macro.from); missing && err == nil {
				now = macro.sameName(c, seen)
			}
		}
		if len(now) == 1 && !macro.is(c, f, now[0]) && !macro.taken(c, f, now[0]) {
			macro.replace(c, f, now[0])
		}
	}
}

func (m loadedMacro) taken(c *config.Config, f *rule.File, to config.MappedKind) bool {
	return slices.ContainsFunc(f.Loads, func(load *rule.Load) bool {
		return load != m.load && load.Has(to.KindName) && (load.Unalias(to.KindName) != to.KindName || macroFile(c, f.Pkg, load.Name()) != macroFile(c, f.Pkg, to.KindLoad))
	})
}

func (m loadedMacro) replace(c *config.Config, f *rule.File, to config.MappedKind) {
	old := *loadOf(f, m.load, m.name)
	if m.name != to.KindName {
		for _, r := range f.Rules {
			if r.Kind() == m.name {
				r.SetKind(to.KindName)
			} else if ident := m.firstArg(r); ident != nil {
				ident.Name = to.KindName
			}
		}
		f.Sync()
	}
	if m.name == to.KindName || !namesSymbol(f, m.name) {
		m.load.Remove(m.name)
	}
	file := macroFile(c, f.Pkg, to.KindLoad)
	var load *rule.Load
	if i := slices.IndexFunc(f.Loads, func(load *rule.Load) bool { return macroFile(c, f.Pkg, load.Name()) == file }); i >= 0 {
		load = f.Loads[i]
	} else {
		load = rule.NewLoad(to.KindLoad)
		load.Insert(f, m.load.Index())
	}
	load.Add(to.KindName)
	whole := m.load.IsEmpty()
	if whole {
		m.load.Delete()
	}
	f.Sync()
	if !m.load.Has(m.name) {
		moveComments(&old, loadOf(f, load, to.KindName), m.name, to.KindName, whole)
	}
}

func loadOf(f *rule.File, load *rule.Load, symbol string) *build.LoadStmt {
	for _, stmt := range f.File.Stmt {
		if found := As[*build.LoadStmt](stmt); found != nil && found.Module.Value == load.Name() && symbolIndex(found, symbol) >= 0 {
			return found
		}
	}
	return nil
}

func symbolIndex(load *build.LoadStmt, symbol string) int {
	return slices.IndexFunc(load.To, func(to *build.Ident) bool { return to.Name == symbol })
}

func moveComments(from, to *build.LoadStmt, name, newName string, whole bool) {
	i, j := symbolIndex(from, name), symbolIndex(to, newName)
	addComments(&to.To[j].Comments, from.From[i].Comments)
	if from.To[i] != from.From[i] {
		addComments(&to.To[j].Comments, from.To[i].Comments)
	}
	if whole {
		addComments(&to.Comments, build.Comments{Suffix: from.Suffix})
		addComments(&to.Module.Comments, from.Module.Comments)
		addComments(&to.Rparen.Comments, from.Rparen.Comments)
		to.ForceCompact = to.ForceCompact && from.ForceCompact
	}
}

func addComments(to *build.Comments, from build.Comments) {
	to.Before = append(to.Before, from.Before...)
	to.Suffix = append(to.Suffix, from.Suffix...)
	to.After = append(to.After, from.After...)
}

func namesSymbol(f *rule.File, name string) bool {
	named := false
	for _, stmt := range f.File.Stmt {
		if _, load := stmt.(*build.LoadStmt); load {
			continue
		}
		build.Walk(stmt, func(x build.Expr, _ []build.Expr) {
			ident, ok := x.(*build.Ident)
			named = named || ok && ident.Name == name
		})
	}
	return named
}

func CheckMappedMacros(args language.GenerateArgs, gen []*rule.Rule, languageName string, fail FailFunc) {
	c, f := args.Config, args.File
	if c == nil {
		return
	}
	seen := As[[]mappedMacro](c.Exts[mappedMacrosKey])
	if len(seen) == 0 {
		return
	}
	checkMacroFiles(args, gen, languageName, fail)
	if f == nil {
		return
	}
	for _, macro := range loadedMacros(c, f) {
		var users []string
		for _, r := range f.Rules {
			if macro.usedBy(r) {
				users = append(users, label.New("", f.Pkg, r.Name()).String())
			}
		}
		if len(users) == 0 {
			continue
		}
		now := macro.mappings(c, f, seen)
		if len(now) == 0 && macro.from.Repo == "" {
			now = macro.sameName(c, seen)
		}
		if len(now) > 0 && !slices.ContainsFunc(now, func(to config.MappedKind) bool { return macro.is(c, f, to) }) {
			noticeKeptMacro(f, fmt.Sprintf("%s: %s from %s", strings.Join(users, ", "), macro.name, macro.from), now)
		}
	}
}

func checkMacroFiles(args language.GenerateArgs, gen []*rule.Rule, languageName string, fail FailFunc) {
	c, f := args.Config, args.File
	checked := make(map[label.Label]bool)
	check := func(file label.Label, problem string) {
		if checked[file] {
			return
		}
		checked[file] = true
		if missing, err := missingMacroFile(c, file); err != nil {
			fail(InPackage(args.Rel), "%s: %s: %v", languageName, file, err)
		} else if missing {
			fail(InPackage(args.Rel), "%s: %s", languageName, problem)
		}
	}
	checkMapping := func(to config.MappedKind) {
		file := macroFile(c, args.Rel, to.KindLoad)
		check(file, fmt.Sprintf("# gazelle:map_kind %s %s %s applies to //%s, but %s does not exist; create the file or change the line", to.FromKind, to.KindName, to.KindLoad, args.Rel, path.Join(file.Pkg, file.Name)))
	}
	rules := gen
	if f != nil {
		rules = slices.Concat(f.Rules, gen)
	}
	for _, r := range rules {
		kinds := []string{r.Kind()}
		if first := r.Args(); len(first) > 0 {
			if ident := As[*build.Ident](first[0]); ident != nil {
				kinds = append(kinds, ident.Name)
			}
		}
		for _, kind := range kinds {
			if to, ok := finalMapping(c.KindMap, kind); ok {
				checkMapping(to)
			}
		}
	}
	if f == nil {
		return
	}
	for _, load := range f.Loads {
		file := macroFile(c, f.Pkg, load.Name())
		for _, kind := range slices.Sorted(maps.Keys(c.KindMap)) {
			if to, ok := finalMapping(c.KindMap, kind); ok && load.Has(to.KindName) && macroFile(c, f.Pkg, to.KindLoad) == file {
				checkMapping(to)
			}
		}
		check(file, fmt.Sprintf("%s loads %s from %s, which does not exist; restore the file, or delete the load and write the rules its macros called, and dx applies the # gazelle:map_kind lines", fileBuildPath(f), strings.Join(load.Symbols(), ", "), file))
	}
}

func noticeKeptMacro(f *rule.File, uses string, now []config.MappedKind) {
	var macros []string
	for _, to := range now {
		macros = append(macros, to.KindName+" from "+to.KindLoad)
	}
	depNotices.add(BuildNotice{Path: fileBuildPath(f), Message: fmt.Sprintf("%s stays, but # gazelle:map_kind gives this folder %s; to use that, change the target and its load", uses, strings.Join(macros, " or "))})
}
