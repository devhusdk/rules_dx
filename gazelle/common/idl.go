package common

import (
	"bytes"
	"cmp"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

type IDLSpec struct {
	Name        string
	NameSuffix  string
	Kind        string
	Defs        string
	Exts        []string
	StdPrefix   string
	AbsoluteDep bool
	Bindings    []IDLBinding
	Generated   func(source IDLSource) GeneratedNames
	RustRuntime string
	RustModule  func(stem string) string
	TypeNames   func(path string) ([]string, error)
}

func (s IDLSpec) lookups(pkg, name string) []string {
	if s.AbsoluteDep && strings.HasPrefix(name, "/") {
		return []string{path.Clean(strings.TrimPrefix(name, "/"))}
	}
	return []string{path.Join(pkg, name), path.Clean(name)}
}

var rustIdentifier = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_]*$`)

// Why: a crate needs the crates of the schemas it imports, so one schema that has no Rust module leaves every schema above it without a crate.
func (s IDLSpec) hasRustCrate(c *config.Config, parse func([]byte) []string, schema string, seen map[string]bool) bool {
	if seen[schema] {
		return true
	}
	seen[schema] = true
	if !rustIdentifier.MatchString(s.RustModule(strings.TrimSuffix(path.Base(schema), path.Ext(schema)))) {
		return false
	}
	content, err := ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(schema)))
	if err != nil {
		return true
	}
	for _, name := range parse(content) {
		files := s.lookups(path.Dir(schema), name)
		if i := slices.IndexFunc(files, func(file string) bool { return IsFile(c, file) }); i >= 0 && !s.hasRustCrate(c, parse, files[i], seen) {
			return false
		}
	}
	return true
}

type IDLSource struct {
	Library string
	Path    string
	Content []byte
}

func (s IDLSource) Stem() string { return strings.TrimSuffix(s.Path, path.Ext(s.Path)) }

type GeneratedNames struct {
	Headers []string
	Java    []string
}

func (n GeneratedNames) imports() []resolve.ImportSpec {
	var specs []resolve.ImportSpec
	for _, header := range n.Headers {
		specs = append(specs, resolve.ImportSpec{Lang: "cc", Imp: header})
	}
	for _, name := range n.Java {
		specs = append(specs, resolve.ImportSpec{Lang: "java", Imp: name})
	}
	return specs
}

type IDLBinding struct {
	Kind  string
	Infix string
	Used  func(repoRoot string) bool
	Attr  string
}

func usesModule(name string) func(repoRoot string) bool {
	return func(repoRoot string) bool { return ModuleDeps(repoRoot)[name] }
}

func usesJava(repoRoot string) bool {
	return usesModule("rules_java")(repoRoot) || UsesExtension(repoRoot, "maven")
}

func IDLBindings(prefix string, rust bool) []IDLBinding {
	bindings := []IDLBinding{
		{prefix + "_cc_library", "_cc", usesModule("rules_cc"), "deps"},
		{prefix + "_java_library", "_java", usesJava, "deps"},
	}
	if rust {
		bindings = append(bindings, IDLBinding{prefix + "_rust_library", "_rust", UsesCargo, "library"})
	}
	return bindings
}

func idlBindingKinds(spec IDLSpec) map[string]rule.KindInfo {
	kinds := map[string]rule.KindInfo{spec.Kind: LibraryKindInfo()}
	for _, b := range spec.Bindings {
		info := rule.KindInfo{
			MatchAttrs:     []string{b.Attr},
			NonEmptyAttrs:  map[string]bool{b.Attr: true},
			MergeableAttrs: map[string]bool{b.Attr: true},
		}
		if b.Attr == "library" {
			info.ResolveAttrs = map[string]bool{"deps": true}
		}
		kinds[b.Kind] = info
	}
	return kinds
}

func addIDLBindings(spec IDLSpec, parse func([]byte) []string, args language.GenerateArgs, result language.GenerateResult) language.GenerateResult {
	if len(result.Gen) == 0 && len(result.Empty) == 0 {
		return result
	}
	var active []IDLBinding
	for _, b := range spec.Bindings {
		if b.Used(args.Config.RepoRoot) {
			active = append(active, b)
		}
	}
	if len(active) == 0 {
		return result
	}
	names := make(map[string]bool)
	for _, lib := range result.Gen {
		names[lib.Name()] = true
	}
	for _, lib := range result.Empty {
		names[lib.Name()] = true
	}
	owned := make(map[string]bool)
	for name := range names {
		for _, b := range active {
			owned[b.Kind+"\x00"+name+b.Infix] = true
		}
	}
	generated := make(map[string]bool)
	for _, lib := range append([]*rule.Rule{}, result.Gen...) {
		if lib.Kind() != spec.Kind {
			continue
		}
		seen := make(map[string]bool)
		noCrate := slices.ContainsFunc(lib.AttrStrings("srcs"), func(src string) bool {
			return spec.RustModule != nil && !spec.hasRustCrate(args.Config, parse, path.Join(args.Rel, src), seen)
		})
		for _, b := range active {
			if b.Attr == "library" && noCrate {
				continue
			}
			r := rule.NewRule(b.Kind, lib.Name()+b.Infix)
			var imports any
			if b.Attr == "library" {
				r.SetAttr("library", ":"+lib.Name())
				imports = bindLibrary(args, lib, r)
			} else {
				r.SetAttr("deps", []string{":" + lib.Name()})
			}
			InheritTestonly(args.File, LibraryKindInfo(), lib, r)
			r.SetAttr("visibility", []string{"//visibility:public"})
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, imports)
			generated[b.Kind+"\x00"+r.Name()] = true
		}
	}
	if args.File == nil {
		return result
	}
	entries := NewEntries(args, idlBindingKinds(spec))
	for _, existing := range args.File.Rules {
		key := existing.Kind() + "\x00" + existing.Name()
		if owned[key] && !generated[key] && entries.Unedited(existing) {
			result.Empty = append(result.Empty, rule.NewRule(existing.Kind(), existing.Name()))
		}
	}
	return result
}

type boundLibrary struct {
	rule     *rule.Rule
	file     *rule.File
	written  build.Expr
	keepDeps bool
	hasDeps  bool
}

func bindLibrary(args language.GenerateArgs, lib, binding *rule.Rule) boundLibrary {
	bound := boundLibrary{rule: lib, file: args.File}
	if args.File == nil {
		return bound
	}
	from := label.New(args.Config.RepoName, args.Rel, lib.Name())
	var named, bindings []*rule.Rule
	for _, r := range args.File.Rules {
		switch {
		case r.Kind() == lib.Kind() && r.Name() == lib.Name():
			bound.written, bound.keepDeps = r.Attr("deps"), KeptAttr(r, "deps")
		case r.Kind() != binding.Kind():
		case r.Name() == binding.Name():
			named = append(named, r)
		case CanonicalLabel(from, r.AttrString("library")) == CanonicalLabel(from, ":"+lib.Name()):
			bindings = append(bindings, r)
		}
	}
	if len(named) > 0 {
		bindings = named
	}
	bound.hasDeps = len(bindings) == 1 && bindings[0].Attr("deps") != nil
	return bound
}

func (l boundLibrary) deps(from label.Label) (listed, all, dropped []string) {
	generated := l.rule.AttrStrings("deps")
	if l.written == nil {
		return generated, generated, nil
	}
	merged := l.written
	if !l.keepDeps {
		merged = listMerger{from: from, file: l.file, resolved: "deps", generated: rule.ExprFromValue(generated)}.Merge(l.written)
	}
	values := func(expr build.Expr) []string {
		items, _ := ReadItems(l.file, expr)
		var out []string
		for _, item := range items {
			out = append(out, item.Value)
		}
		return out
	}
	all = values(merged)
	kept := make(map[label.Label]bool)
	for _, dep := range all {
		kept[CanonicalLabel(from, dep)] = true
	}
	for _, dep := range values(l.written) {
		if !kept[CanonicalLabel(from, dep)] {
			dropped = append(dropped, dep)
		}
	}
	return UnionLabels(from, generated, ListedStrings(merged)), all, dropped
}

type crateMerger struct {
	listMerger
	stale func(label.Label) bool
}

func (m crateMerger) Merge(old build.Expr) build.Expr {
	items := ListStrings(m.generated)
	written := NewWrittenLabels(m.from, items)
	for _, dep := range ListedStrings(old) {
		if !written.Has(dep) && !m.stale(m.label(dep)) {
			items = append(items, &build.StringExpr{Value: dep})
		}
	}
	generated := &build.ListExpr{}
	for _, item := range items {
		generated.List = append(generated.List, item)
	}
	m.generated = generated
	return m.listMerger.Merge(old)
}

type idlLang struct {
	*SingleLang
	spec IDLSpec
}

func (l idlLang) binding(kind string) (IDLBinding, bool) {
	i := slices.IndexFunc(l.spec.Bindings, func(b IDLBinding) bool { return b.Kind == kind })
	if i < 0 {
		return IDLBinding{}, false
	}
	return l.spec.Bindings[i], true
}

func (l idlLang) bindingImport(b IDLBinding, from label.Label, library string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: l.Name(), Imp: b.Kind + " " + CanonicalLabel(from, library).String()}
}

func (l idlLang) crateImport(b IDLBinding, crate label.Label) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: l.Name(), Imp: b.Kind + " crate " + crate.String()}
}

func (l idlLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	b, ok := l.binding(r.Kind())
	if !ok || f == nil {
		specs := l.SingleLang.Imports(c, r, f)
		if f == nil || r.Kind() != l.spec.Kind {
			return specs
		}
		return append(specs, l.generatedImports(r, f)...)
	}
	from := label.New(c.RepoName, f.Pkg, r.Name())
	if b.Attr != "library" {
		var specs []resolve.ImportSpec
		for _, dep := range r.AttrStrings(b.Attr) {
			specs = append(specs, l.bindingImport(b, from, dep))
		}
		return specs
	}
	if r.AttrString("library") == "" {
		return nil
	}
	crate := strings.ReplaceAll(cmp.Or(r.AttrString("crate_name"), r.Name()), "-", "_")
	return []resolve.ImportSpec{
		l.bindingImport(b, from, r.AttrString("library")),
		l.crateImport(b, CanonicalLabel(from, ":"+r.Name())),
		{Lang: "rust", Imp: crate},
		{Lang: "rust", Imp: l.spec.RustRuntime},
	}
}

func (l idlLang) generatedImports(r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	var specs []resolve.ImportSpec
	from := label.New("", f.Pkg, r.Name())
	for _, dep := range r.AttrStrings("deps") {
		specs = append(specs, userImport(l.Name(), anyUser, from, dep))
		if r.Attr("srcs") == nil {
			specs = append(specs, userImport(l.Name(), groupUser, from, dep))
		}
	}
	for _, src := range LocalSources(f, r, "srcs") {
		if !HasExt(src, l.spec.Exts) {
			continue
		}
		content, err := ReadOptional(filepath.Join(filepath.Dir(f.Path), src))
		if err != nil {
			l.FailRead(f.Pkg, src, err)
		}
		file := ModuleIdentity(f.Pkg, src)
		imported := ImportPath(r, f.Pkg, file)
		if imported != file {
			specs = append(specs, resolve.ImportSpec{Lang: l.Name(), Imp: imported})
		}
		source := IDLSource{Library: path.Join(f.Pkg, r.Name()), Path: imported, Content: content}
		for _, spec := range l.spec.Generated(source).imports() {
			if !slices.Contains(specs, spec) {
				specs = append(specs, spec)
			}
		}
	}
	return specs
}

const closestBinding = "dx_closest_binding "

func (l idlLang) CrossResolve(c *config.Config, ix *resolve.RuleIndex, imp resolve.ImportSpec, lang string) []resolve.FindResult {
	if imp.Lang != lang {
		return nil
	}
	if lang == "rust" {
		crates := ix.FindRulesByImport(imp, l.Name())
		if imp.Imp == l.spec.RustRuntime && len(crates) > 0 {
			return []resolve.FindResult{{Label: RulesDxLabel(c, l.Name(), "runtime_rust")}}
		}
		return crates
	}
	i := slices.IndexFunc(l.spec.Bindings, func(b IDLBinding) bool { return b.Infix == "_"+lang })
	if i < 0 {
		return nil
	}
	b := l.spec.Bindings[i]
	name, closest := strings.CutPrefix(imp.Imp, closestBinding)
	var found []label.Label
	add := func(libraries []resolve.FindResult) {
		for _, library := range libraries {
			for _, match := range ix.FindRulesByImport(l.bindingImport(b, library.Label, ":"+library.Label.Name), l.Name()) {
				if !slices.Contains(found, match.Label) {
					found = append(found, match.Label)
				}
			}
		}
	}
	libraries := ix.FindRulesByImport(resolve.ImportSpec{Lang: lang, Imp: name}, l.Name())
	add(libraries)
	if closest {
		for _, library := range libraries {
			if own := label.New(library.Label.Repo, library.Label.Pkg, library.Label.Name+b.Infix); slices.Contains(found, own) {
				return []resolve.FindResult{{Label: own}}
			}
		}
	} else {
		add(usersOf(ix, l.Name(), groupUser, libraries))
	}
	// The binding of a library has the headers and classes of all its deps too.
	if len(found) == 0 {
		add(usersOf(ix, l.Name(), anyUser, libraries))
	}
	var results []resolve.FindResult
	for _, binding := range found {
		results = append(results, resolve.FindResult{Label: binding})
	}
	return results
}

const (
	groupUser = "group of "
	anyUser   = "user of "
)

func userImport(lang, kind string, from label.Label, library string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: lang, Imp: kind + CanonicalLabel(from, library).String()}
}

func usersOf(ix *resolve.RuleIndex, lang, kind string, libraries []resolve.FindResult) []resolve.FindResult {
	var users []resolve.FindResult
	seen := make(map[label.Label]bool)
	for queue := libraries; len(queue) > 0; queue = queue[1:] {
		for _, user := range ix.FindRulesByImport(userImport(lang, kind, queue[0].Label, ":"+queue[0].Label.Name), lang) {
			if !seen[user.Label] {
				seen[user.Label] = true
				users = append(users, user)
				queue = append(queue, user)
			}
		}
	}
	return users
}

func (l idlLang) Resolve(c *config.Config, ix *resolve.RuleIndex, rc *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer KeepDeps(c, from, r)
	library, ok := raw.(boundLibrary)
	b, bound := l.binding(r.Kind())
	if !ok || !bound || b.Attr != "library" {
		l.SingleLang.Resolve(c, ix, rc, r, raw, from)
		return
	}
	listed, all, dropped := library.deps(from)
	var deps []string
	needed := make(map[label.Label]bool)
	replaced := make(map[label.Label]bool)
	replace := func(dep string) {
		if crate := CanonicalLabel(from, dep); crate.Repo == "" {
			crate.Name += b.Infix
			replaced[crate] = true
		}
	}
	for _, dep := range dropped {
		replace(dep)
	}
	for _, dep := range UnionLabels(from, listed, all) {
		matches := ix.FindRulesByImportWithConfig(c, l.bindingImport(b, from, dep), l.Name())
		for _, m := range matches {
			needed[CanonicalLabel(from, m.Label.String())] = true
		}
		if len(matches) > 0 {
			replace(dep)
		}
		if len(matches) > 1 {
			generated := CanonicalLabel(from, dep).Name + b.Infix
			matches = slices.DeleteFunc(matches, func(m resolve.FindResult) bool { return m.Label.Name != generated })
		}
		if slices.Contains(listed, dep) {
			for _, m := range matches {
				deps = append(deps, m.Label.Rel(from.Repo, from.Pkg).String())
			}
		}
	}
	deps = UnionLabels(from, deps)
	if len(deps) == 0 && !library.hasDeps {
		return
	}
	r.SetAttr("deps", crateMerger{
		from: from, file: library.file, resolved: "deps", generated: rule.ExprFromValue(deps),
		stale: func(crate label.Label) bool {
			return !needed[crate] && (replaced[crate] || len(ix.FindRulesByImportWithConfig(c, l.crateImport(b, crate), l.Name())) > 0)
		},
	})
}

const QuotedString = `(?:"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*')`

var (
	slashComments = regexp.MustCompile(QuotedString + `|(?s:/\*.*?\*/)|//[^\n]*`)
	hashComments  = regexp.MustCompile(QuotedString + `|(?s:/\*.*?\*/)|//[^\n]*|#[^\n]*`)
)

func StripIDLComments(content []byte, hash bool) []byte {
	comments := slashComments
	if hash {
		comments = hashComments
	}
	return comments.ReplaceAllFunc(content, func(m []byte) []byte {
		if m[0] == '"' || m[0] == '\'' {
			return m
		}
		return append([]byte(" "), bytes.Repeat([]byte("\n"), bytes.Count(m, []byte("\n")))...)
	})
}

func ParseIDLStatements(content []byte, statement *regexp.Regexp, hash bool) []string {
	set := make(map[string]bool)
	for _, m := range statement.FindAllSubmatch(StripIDLComments(content, hash), -1) {
		for _, group := range m[1:] {
			if len(group) > 0 {
				set[string(group)] = true
			}
		}
	}
	return slices.Sorted(maps.Keys(set))
}

func NewIDLLanguage(spec IDLSpec, parse func([]byte) []string, hint string) language.Language {
	isSource := func(name string) bool { return HasExt(name, spec.Exts) }
	return idlLang{spec: spec, SingleLang: NewSingleLang(SingleLangSpec{
		LanguageName:   spec.Name,
		LibraryKind:    spec.Kind,
		Kinds:          idlBindingKinds(spec),
		ExtraKinds:     bindingKindNames(spec),
		DefsPackage:    spec.Defs,
		KindDefs:       bindingKindDefs(spec),
		ImportAttr:     "srcs",
		Identity:       func(name string) string { return name },
		PathIdentity:   true,
		IsImportSource: isSource,
		QualifiedIDs:   spec.TypeNames,
		Groups: func(ix *resolve.RuleIndex, dep label.Label) []label.Label {
			var groups []label.Label
			for _, group := range usersOf(ix, spec.Name, groupUser, []resolve.FindResult{{Label: dep}}) {
				groups = append(groups, group.Label)
			}
			return groups
		},
		IsStdLib: func(name string) bool {
			return spec.StdPrefix != "" && strings.HasPrefix(name, spec.StdPrefix)
		},
		Lookups:        spec.lookups,
		UnresolvedHint: hint,
		Generate: func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
			for _, name := range args.RegularFiles {
				if spec.TypeNames == nil || !isSource(name) {
					continue
				}
				if _, err := spec.TypeNames(filepath.Join(args.Dir, name)); err != nil {
					FailRead(rep.Fail, spec.Name, args.Rel, name, err)
				}
			}
			if rep.Failed() {
				return language.GenerateResult{}
			}
			result := GenerateSingleDir(args, map[string]rule.KindInfo{spec.Kind: kinds[spec.Kind]}, SingleDirSpec{
				LanguageName: spec.Name,
				LibraryKind:  spec.Kind,
				IsSource:     isSource,
				IsMainFile:   func(string) bool { return false },
				DirName:      DirTargetName,
				NameSuffix:   spec.NameSuffix,
				ParseImports: parse,
				MakeRule: func(name string, srcs []string, _ []string) *rule.Rule {
					r := rule.NewRule(spec.Kind, name)
					r.SetAttr("srcs", srcs)
					if root := spec.importRoot(args, parse, rep); root != "" {
						r.SetAttr(StripImportPrefixAttr, "/"+root)
					}
					return r
				},
				Wrap: WrapImportSet,
			}, rep)
			return addIDLBindings(spec, parse, args, result)
		},
	})}
}

func bindingKindNames(spec IDLSpec) []string {
	var kinds []string
	for _, b := range spec.Bindings {
		kinds = append(kinds, b.Kind)
	}
	return kinds
}

func bindingKindDefs(spec IDLSpec) map[string]string {
	defs := make(map[string]string)
	for _, b := range spec.Bindings {
		defs[b.Kind] = spec.Defs
		switch {
		case b.Attr == "library":
			defs[b.Kind] = spec.Name + ":rust.bzl"
		case b.Infix == "_java" && spec.Name != "avro":
			defs[b.Kind] = spec.Name + ":java.bzl"
		}
	}
	return defs
}

const StripImportPrefixAttr = "strip_import_prefix"

func StripRoot(strip, pkg string) string {
	root, absolute := strings.CutPrefix(strip, "/")
	if !absolute {
		root = path.Join(pkg, strip)
	}
	return path.Clean(root)
}

func ImportPath(r *rule.Rule, pkg, file string) string {
	strip := r.AttrString(StripImportPrefixAttr)
	if strip == "" {
		return file
	}
	root := StripRoot(strip, pkg)
	if root == "." {
		return file
	}
	return strings.TrimPrefix(file, root+"/")
}

type absoluteImports struct {
	names []string
	err   error
}

func (s IDLSpec) importRoot(args language.GenerateArgs, parse func([]byte) []string, rep Reporter) string {
	if !s.AbsoluteDep || args.Rel == "" {
		return ""
	}
	c := args.Config
	imports := Cached(c, s.Name+" absolute imports", "", func() absoluteImports { return s.absoluteImports(c, parse) })
	if imports.err != nil {
		FailRead(rep.Fail, s.Name, "", ".", imports.err)
		return ""
	}
	for dir := range Ancestors(args.Rel) {
		if dir == "" || dir == "." {
			continue
		}
		under := func(name string) bool { return strings.HasPrefix(name, dir+"/") }
		below := func(name string) bool { return !IsFile(c, name) && IsFile(c, path.Join(dir, name)) }
		if slices.ContainsFunc(imports.names, below) && !slices.ContainsFunc(imports.names, under) {
			return dir
		}
	}
	return ""
}

func (s IDLSpec) absoluteImports(c *config.Config, parse func([]byte) []string) absoluteImports {
	var found absoluteImports
	found.err = WalkFollow(os.DirFS(c.RepoRoot), ".", func(name string, dir bool) error {
		if Excluded(c, name) {
			if dir {
				return fs.SkipDir
			}
			return nil
		}
		if dir || !HasExt(name, s.Exts) {
			return nil
		}
		content, err := ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(name)))
		if err != nil {
			return err
		}
		for _, imp := range parse(content) {
			if strings.HasPrefix(imp, "/") && !strings.HasPrefix(imp, s.StdPrefix) {
				found.names = append(found.names, path.Clean(strings.TrimPrefix(imp, "/")))
			}
		}
		return nil
	})
	return found
}
