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

func macroFile(c *config.Config, f *rule.File, load string) label.Label {
	return CanonicalLabel(label.New(c.RepoName, f.Pkg, ""), load)
}

func loadedMacros(c *config.Config, f *rule.File) []loadedMacro {
	var macros []loadedMacro
	for _, load := range f.Loads {
		for _, symbol := range load.SymbolPairs() {
			if symbol.From == symbol.To {
				macros = append(macros, loadedMacro{load, symbol.To, macroFile(c, f, load.Name())})
			}
		}
	}
	return macros
}

func (m loadedMacro) is(c *config.Config, f *rule.File, to config.MappedKind) bool {
	return m.name == to.KindName && m.from == macroFile(c, f, to.KindLoad)
}

func (m loadedMacro) missing(c *config.Config) (bool, error) {
	if m.from.Repo != "" {
		return false, nil
	}
	found, err := FindFile(c, path.Join(m.from.Pkg, m.from.Name))
	return !found && err == nil, err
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
			return other.KindName == to.KindName && macroFile(c, f, other.KindLoad) == macroFile(c, f, to.KindLoad)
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
			if missing, err := macro.missing(c); missing && err == nil {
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
		return load != m.load && load.Has(to.KindName) && (load.Unalias(to.KindName) != to.KindName || macroFile(c, f, load.Name()) != macroFile(c, f, to.KindLoad))
	})
}

func (m loadedMacro) replace(c *config.Config, f *rule.File, to config.MappedKind) {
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
	file := macroFile(c, f, to.KindLoad)
	if i := slices.IndexFunc(f.Loads, func(load *rule.Load) bool { return macroFile(c, f, load.Name()) == file }); i >= 0 {
		f.Loads[i].Add(to.KindName)
	} else {
		load := rule.NewLoad(to.KindLoad)
		load.Add(to.KindName)
		load.Insert(f, m.load.Index())
	}
	if m.load.IsEmpty() {
		m.load.Delete()
	}
	f.Sync()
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

func CheckMappedMacros(args language.GenerateArgs, languageName string, fail FailFunc) {
	c, f := args.Config, args.File
	if c == nil || f == nil {
		return
	}
	seen := As[[]mappedMacro](c.Exts[mappedMacrosKey])
	if len(seen) == 0 {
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
		uses := fmt.Sprintf("%s: %s from %s", strings.Join(users, ", "), macro.name, macro.from)
		now := macro.mappings(c, f, seen)
		if len(now) > 0 {
			if !slices.ContainsFunc(now, func(to config.MappedKind) bool { return macro.is(c, f, to) }) {
				noticeKeptMacro(f, uses, now)
			}
			continue
		}
		if _, aliased := c.AliasMap[macro.name]; aliased {
			continue
		}
		missing, err := macro.missing(c)
		if err != nil {
			fail(InPackage(args.Rel), "%s: %s: %v", languageName, uses, err)
			continue
		}
		if missing {
			fail(InPackage(args.Rel), "%s: %s does not exist; restore the file, or write the rule the macro called and delete the load, and dx applies the # gazelle:map_kind lines", languageName, uses)
			continue
		}
		if same := macro.sameName(c, seen); len(same) > 0 && macro.from.Repo == "" {
			noticeKeptMacro(f, uses, same)
		}
	}
}

func noticeKeptMacro(f *rule.File, uses string, now []config.MappedKind) {
	var macros []string
	for _, to := range now {
		macros = append(macros, to.KindName+" from "+to.KindLoad)
	}
	depNotices.add(BuildNotice{Path: fileBuildPath(f), Message: fmt.Sprintf("%s stays, but # gazelle:map_kind gives this folder %s; to use that, change the target and its load", uses, strings.Join(macros, " or "))})
}
