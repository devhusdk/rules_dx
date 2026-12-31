package common

import (
	"cmp"
	"fmt"
	"maps"
	"path"
	"slices"
	"strings"
	"unicode"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/buildtools/build"
)

const (
	mappedMacrosKey = "dx_mapped_macros"
	keptMacrosKey   = "dx_kept_macros"
)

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
		last, _ := finalMapping(c.KindMap, kind)
		for _, to := range []config.MappedKind{c.KindMap[kind], last} {
			seen = append(seen, mappedMacro{kind, to.KindName, to.KindLoad})
		}
	}
	c.Exts[mappedMacrosKey] = seen
	return seen
}

func macroLabel(load string) (label.Label, error) {
	_, target, _ := strings.Cut(load, ":")
	ascii := strings.Map(func(r rune) rune { return min(r, unicode.MaxASCII) }, target)
	file, err := label.Parse(strings.TrimSuffix(load, target) + strings.ReplaceAll(ascii, string(rune(unicode.MaxASCII)), "_"))
	if err == nil && target != "" {
		file.Name = target
	}
	return file, err
}

func validLoad(load string) bool {
	file, err := macroLabel(load)
	clean := path.Clean("/"+file.Pkg) == "/"+file.Pkg && path.Clean("/"+file.Name) == "/"+file.Name
	return err == nil && clean && slices.Contains([]string{".bzl", ".scl"}, path.Ext(file.Name))
}

func macroFiles(c *config.Config, pkg, load string) []label.Label {
	named, err := macroLabel(load)
	if err != nil || !validLoad(load) {
		return []label.Label{{Name: load, Relative: true}}
	}
	var files []label.Label
	for root := range Ancestors(pkg) {
		repo := ""
		if root == "" {
			repo = c.RepoName
		} else if !StartsWorkspace(c, root) {
			continue
		}
		file := canonical(label.New(repo, strings.TrimPrefix(strings.TrimPrefix(pkg, root), "/"), ""), named)
		if file.Repo == "" {
			file.Pkg = path.Join(root, file.Pkg)
		}
		files = append(files, file)
	}
	return files
}

func macroFile(c *config.Config, pkg, load string) label.Label {
	files := macroFiles(c, pkg, load)
	for _, file := range files {
		if !missingMacro(c, file) {
			return file
		}
	}
	return files[0]
}

func missingMacro(c *config.Config, file label.Label) bool {
	if file.Repo != "" || file.Relative {
		return false
	}
	found, err := FindFile(c, path.Join(file.Pkg, file.Name))
	return !found && err == nil
}

func macroProblem(c *config.Config, pkg, load string) string {
	if !validLoad(load) {
		return "dx cannot use the label " + load + "; write it as //folder:file.bzl"
	}
	problem := func(file label.Label) string {
		name := path.Join(file.Pkg, file.Name)
		if file.Repo != "" || file.Relative {
			return ""
		} else if missingMacro(c, file) {
			return name + " does not exist; create it, or correct the label"
		} else if _, err := FindFile(c, name); err != nil {
			return fmt.Sprintf("dx cannot read %s: %v", name, err)
		} else if !BazelPackage(c, file.Pkg) {
			return fmt.Sprintf("%s has no BUILD file, so Bazel cannot load %s; create one, or correct the label", cmp.Or(file.Pkg, "the root folder"), name)
		}
		return ""
	}
	if slices.ContainsFunc(macroFiles(c, pkg, load), func(file label.Label) bool { return problem(file) == "" }) {
		return ""
	}
	return problem(macroFile(c, pkg, load))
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
	return !r.ShouldKeep() && (r.Kind() == m.name || m.firstArg(r) != nil)
}

func (m loadedMacro) firstArg(r *rule.Rule) *build.Ident {
	if args := r.Args(); len(args) > 0 {
		if ident := As[*build.Ident](args[0]); ident != nil && ident.Name == m.name {
			return ident
		}
	}
	return nil
}

func (m loadedMacro) kinds(c *config.Config, f *rule.File, seen []mappedMacro) []string {
	return kindsMappedTo(seen, func(to config.MappedKind) bool { return m.is(c, f, to) })
}

func kindsMappedTo(seen []mappedMacro, is func(config.MappedKind) bool) []string {
	var kinds []string
	for _, macro := range seen {
		between := slices.ContainsFunc(seen, func(other mappedMacro) bool { return other.name == macro.kind && other.kind != macro.kind })
		if !between && !slices.Contains(kinds, macro.kind) && is(config.MappedKind{KindName: macro.name, KindLoad: macro.load}) {
			kinds = append(kinds, macro.kind)
		}
	}
	return kinds
}

func (m loadedMacro) mappings(c *config.Config, f *rule.File, seen []mappedMacro) []config.MappedKind {
	var now []config.MappedKind
	for _, kind := range m.kinds(c, f, seen) {
		to, ok := finalMapping(c.KindMap, kind)
		if ok && !slices.ContainsFunc(now, func(other config.MappedKind) bool {
			return other.KindName == to.KindName && macroFile(c, f.Pkg, other.KindLoad) == macroFile(c, f.Pkg, to.KindLoad)
		}) {
			now = append(now, to)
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
	move := func(macro loadedMacro) bool {
		if !slices.ContainsFunc(f.Rules, macro.usedBy) {
			return false
		}
		now := macro.mappings(c, f, seen)
		if len(now) == 0 && missingMacro(c, macro.from) {
			now = macro.sameName(c, seen)
		}
		if len(now) != 1 || macro.is(c, f, now[0]) || macro.taken(c, f, now[0]) {
			return false
		}
		macro.replace(c, f, now[0])
		return true
	}
	moved := false
	for slices.ContainsFunc(loadedMacros(c, f), move) {
		moved = true
	}
	if moved {
		planBuildFile(c, f)
	}
	aliasKeptMacros(c, f, seen)
}

type keptAliases struct {
	here     map[string]string
	byFolder map[string]map[string]string
}

func keptMacros(c *config.Config) map[string]string {
	if c == nil {
		return nil
	}
	return As[keptAliases](c.Exts[keptMacrosKey]).here
}

func aliasKeptMacros(c *config.Config, f *rule.File, seen []mappedMacro) {
	written := func(name string) bool {
		return slices.ContainsFunc(f.Directives, func(d rule.Directive) bool {
			return d.Key == "alias_kind" && slices.Index(strings.Fields(d.Value), name) == 0
		})
	}
	maps.DeleteFunc(c.AliasMap, func(name, _ string) bool { return keptMacros(c)[name] != "" && !written(name) })
	kept := make(map[string]string)
	for _, macro := range loadedMacros(c, f) {
		if _, aliased := c.AliasMap[macro.name]; aliased || !macro.keptIn(f) {
			continue
		}
		kinds := macro.kinds(c, f, seen)
		if len(kinds) == 0 && missingMacro(c, macro.from) {
			kinds = kindsMappedTo(seen, func(to config.MappedKind) bool { return to.KindName == macro.name })
		}
		if len(kinds) == 1 && mappedKind(c.KindMap, kinds[0]) != macro.name {
			kept[macro.name] = kinds[0]
		}
	}
	byFolder := map[string]map[string]string{f.Pkg: kept}
	for folder, macros := range As[keptAliases](c.Exts[keptMacrosKey]).byFolder {
		if folder != f.Pkg {
			byFolder[folder] = macros
		}
	}
	setKeptMacros(c, keptAliases{kept, byFolder})
}

func setKeptMacros(c *config.Config, kept keptAliases) {
	c.Exts[keptMacrosKey] = kept
	if c.AliasMap == nil {
		c.AliasMap = make(map[string]string)
	}
	maps.Copy(c.AliasMap, kept.here)
}

func useKeptMacrosOf(c *config.Config, folder string) {
	kept := As[keptAliases](c.Exts[keptMacrosKey])
	maps.DeleteFunc(c.AliasMap, func(name, _ string) bool { return kept.here[name] != "" })
	setKeptMacros(c, keptAliases{kept.byFolder[folder], kept.byFolder})
}

func (m loadedMacro) taken(c *config.Config, f *rule.File, to config.MappedKind) bool {
	return builtInKept(f, to.KindName) || slices.ContainsFunc(f.Loads, func(load *rule.Load) bool {
		return (load != m.load || m.name != to.KindName || m.needed(f)) && load.Has(to.KindName) && (load.Unalias(to.KindName) != to.KindName || macroFile(c, f.Pkg, load.Name()) != macroFile(c, f.Pkg, to.KindLoad))
	})
}

func (m loadedMacro) replace(c *config.Config, f *rule.File, to config.MappedKind) {
	old := *loadOf(f, m.load, m.name)
	if m.name != to.KindName {
		for _, r := range f.Rules {
			if !m.usedBy(r) {
				continue
			}
			if r.Kind() == m.name {
				r.SetKind(to.KindName)
			} else {
				m.firstArg(r).Name = to.KindName
			}
		}
		f.Sync()
	}
	if !m.needed(f) {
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

func (m loadedMacro) needed(f *rule.File) bool {
	for i, stmt := range f.File.Stmt {
		if m.namedIn(stmt) && !slices.ContainsFunc(f.Rules, func(r *rule.Rule) bool { return r.Index() == i && m.usedBy(r) }) {
			return true
		}
	}
	return false
}

func (m loadedMacro) namedIn(stmt build.Expr) bool {
	named := false
	if _, load := stmt.(*build.LoadStmt); !load {
		build.Walk(stmt, func(x build.Expr, _ []build.Expr) {
			ident, ok := x.(*build.Ident)
			named = named || ok && ident.Name == m.name
		})
	}
	return named
}

func (m loadedMacro) keptIn(f *rule.File) bool {
	return slices.ContainsFunc(f.File.Stmt, func(stmt build.Expr) bool { return m.namedIn(stmt) && rule.ShouldKeep(stmt) })
}

func builtInKept(f *rule.File, name string) bool {
	return loadedMacro{name: name}.keptIn(f) && !slices.ContainsFunc(f.Loads, func(load *rule.Load) bool { return load.Has(name) })
}

func (m loadedMacro) users(f *rule.File) []string {
	var users []string
	for _, r := range f.Rules {
		if m.usedBy(r) {
			users = append(users, label.New("", f.Pkg, r.Name()).String())
		}
	}
	return users
}

func (r *ManifestRecorder) CheckMacroLoads(languageName string, fail FailFunc) {
	for _, rec := range r.Visited {
		if len(As[[]mappedMacro](rec.Cfg.Exts[mappedMacrosKey])) == 0 {
			continue
		}
		if err := r.checkMacroLoads(rec, languageName, fail); err != nil {
			fail(InPackage(rec.Rel), "%s: %v", languageName, err)
		}
	}
}

func (r *ManifestRecorder) checkMacroLoads(rec PackageRecord, languageName string, fail FailFunc) error {
	c, f := rec.Cfg, rec.File
	before, err := rule.LoadData("", rec.Rel, rec.Content)
	if err != nil {
		return err
	}
	if f == nil {
		created, _, createErr := r.Witness(rec)
		if createErr != nil {
			return createErr
		}
		if f, err = rule.LoadData(created.Path, rec.Rel, created.CreateContent); err != nil {
			return err
		}
	}
	for _, name := range slices.Sorted(maps.Keys(macroLoads(c))) {
		if users := (loadedMacro{name: name}).users(f); len(users) > 0 && builtInKept(f, name) {
			noticeMacro(f, "%s: the built-in %s stays, because a target marked # keep uses it; to use %s from %s, load it through a macro with its own name", strings.Join(users, ", "), name, name, macroLoads(c)[name])
		}
	}
	for _, load := range f.Loads {
		if slices.ContainsFunc(before.Loads, func(old *rule.Load) bool {
			return macroFile(c, f.Pkg, old.Name()) == macroFile(c, f.Pkg, load.Name())
		}) {
			noticeLoad(c, f, load)
			continue
		}
		problem := macroProblem(c, rec.Rel, load.Name())
		if problem == "" {
			noticeLoad(c, f, load)
			continue
		}
		for _, kind := range slices.Sorted(maps.Keys(c.KindMap)) {
			if to, _ := finalMapping(c.KindMap, kind); to.KindLoad == load.Name() && load.Has(to.KindName) {
				fail(InPackage(rec.Rel), "%s: # gazelle:map_kind %s %s %s applies to //%s, but %s", languageName, to.FromKind, to.KindName, to.KindLoad, rec.Rel, problem)
				break
			}
		}
	}
	return nil
}

func noticeMacro(f *rule.File, format string, args ...any) {
	depNotices.add(BuildNotice{Path: fileBuildPath(f), Message: fmt.Sprintf(format, args...)})
}

func macroLoads(c *config.Config) map[string]string {
	loads := make(map[string]string)
	for _, kind := range slices.Sorted(maps.Keys(c.KindMap)) {
		if to, ok := finalMapping(c.KindMap, kind); ok {
			loads[to.KindName] = to.KindLoad
		}
	}
	return loads
}

func noticeLoad(c *config.Config, f *rule.File, load *rule.Load) {
	notice := func(format string, args ...any) { noticeMacro(f, format, args...) }
	if problem := macroProblem(c, f.Pkg, load.Name()); problem != "" {
		notice("%s loads %s, but %s", fileBuildPath(f), load.Name(), problem)
		return
	}
	seen := As[[]mappedMacro](c.Exts[mappedMacrosKey])
	var kept, users, given []string
	for _, macro := range loadedMacros(c, f) {
		if macro.load != load || !slices.ContainsFunc(f.Rules, macro.usedBy) {
			continue
		}
		if from, mapped := macroLoads(c)[macro.name]; mapped && macroFile(c, f.Pkg, from) != macro.from && macro.keptIn(f) {
			notice("%s: %s from %s stays, because a target marked # keep uses it; to use %s from %s, load it through a macro with its own name", strings.Join(macro.users(f), ", "), macro.name, load.Name(), macro.name, from)
			continue
		}
		now := macro.mappings(c, f, seen)
		if len(now) == 0 && macro.from.Repo == "" {
			now = macro.sameName(c, seen)
		}
		now = slices.DeleteFunc(now, func(to config.MappedKind) bool { return macroProblem(c, f.Pkg, to.KindLoad) != "" })
		if len(now) == 0 || slices.ContainsFunc(now, func(to config.MappedKind) bool { return macro.is(c, f, to) }) {
			continue
		}
		kept = append(kept, macro.name)
		users = append(users, macro.users(f)...)
		for _, to := range now {
			if name := to.KindName + " from " + to.KindLoad; !slices.Contains(given, name) {
				given = append(given, name)
			}
		}
	}
	if len(kept) > 0 {
		notice("%s: %s from %s stays, but # gazelle:map_kind gives this folder %s; to use that, change the target and its load", strings.Join(users, ", "), strings.Join(kept, ", "), load.Name(), strings.Join(given, " or "))
	}
}
